//! The Soulseek client: one long-lived session with the server, a listener for
//! incoming peer connections, and searches whose results stream in as peers answer.
//!
//! # Shape
//!
//! [`Client::start`] spawns a *supervisor* task and returns a cheap, cloneable
//! handle. The supervisor owns the server connection and reconnects with
//! exponential backoff when it drops. Callers never see sockets; they see:
//!
//! - [`Client::state`] — a watch channel of [`SessionState`] for status displays.
//! - [`Client::search`] — returns a [`Search`] that yields [`SearchResponse`]s until
//!   its timeout.
//!
//! ```text
//!   Client handle ──commands──▶ supervisor ──▶ server session (TCP :2242)
//!         ▲                        │  ConnectToPeer
//!         │                        ▼
//!   Search ◀──responses── registry ◀── peer connections (ours or theirs)
//! ```
//!
//! # Behaving well
//!
//! - Searches pass through a [`SearchLimiter`] before reaching the server.
//! - Reconnects back off from 5 s up to 5 minutes, so an outage doesn't turn into a
//!   login storm.
//! - A rejected login or being logged in elsewhere stops the client instead of
//!   retrying: fighting another client for the same account gets it banned.
//! - Concurrent peer connections are capped.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::codec::Framed;

use crate::connection::{self, PeerError, Shared};
use crate::frame::{FrameCodec, MAX_SERVER_FRAME, split_code};
use crate::limiter::{DEFAULT_MAX_SEARCHES, DEFAULT_WINDOW, SearchLimiter};
use crate::peer::{PeerMessage, SearchResponse};
use crate::server::{
    ConnectionType, LoginRejection, RoomMember, RoomSummary, ServerEvent, ServerRequest, Status, UserPresence,
};
use crate::shares::{FolderContents, SharedFileList, UserInfo};
use crate::sharing::ShareIndex;
use crate::transfer::{self, Download, DownloadRequest};
use crate::upload::{self, UploadInfo, UploadLimits, WaitingUpload};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const PING_INTERVAL: Duration = Duration::from_secs(300);
const BROWSE_TIMEOUT: Duration = Duration::from_secs(90);
const USER_INFO_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct Config {
    /// `host:port` of the Soulseek server.
    pub server: String,
    pub username: String,
    pub password: String,
    /// Port for incoming peer connections. `Some(0)` picks a free port; `None`
    /// doesn't listen, so only peers we can reach ourselves will deliver results.
    pub listen_port: Option<u16>,
    /// How long a search keeps collecting responses.
    pub search_timeout: Duration,
    pub max_searches: usize,
    pub search_window: Duration,
    pub max_peer_connections: usize,
    /// First reconnect delay; doubles on each failure up to five minutes.
    pub reconnect_base: Duration,
    /// How long to wait before signing back in after another client took the account.
    pub relogin_after: Duration,
}

impl Config {
    #[must_use]
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            server: crate::DEFAULT_SERVER.to_owned(),
            username: username.into(),
            password: password.into(),
            listen_port: Some(2234),
            search_timeout: Duration::from_secs(20),
            max_searches: DEFAULT_MAX_SEARCHES,
            search_window: DEFAULT_WINDOW,
            max_peer_connections: 200,
            reconnect_base: Duration::from_secs(5),
            relogin_after: Duration::from_secs(600),
        }
    }
}

/// Where the session is, for display and for deciding whether to search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    Connecting {
        attempt: u32,
    },
    Online {
        public_ip: Ipv4Addr,
        listen_port: Option<u16>,
        supporter: bool,
    },
    Reconnecting {
        reason: String,
        retry_in: Duration,
    },
    /// Terminal: the client won't try again on its own.
    Stopped(StopReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    LoginRejected(LoginRejection),
    /// This account logged in from another client.
    LoggedInElsewhere,
    /// Every [`Client`] handle was dropped.
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("not connected to Soulseek")]
    NotOnline(SessionState),
    #[error("search text is empty")]
    EmptyQuery,
    #[error("the Soulseek client has stopped")]
    Closed,
}

/// Chat activity on the account: private messages and the rooms it's in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatEvent {
    PrivateMessage { timestamp: u32, username: String, message: String },
    JoinedRoom { room: String, members: Vec<RoomMember> },
    LeftRoom { room: String },
    RoomMessage { room: String, username: String, message: String },
    UserJoinedRoom { room: String, member: RoomMember },
    UserLeftRoom { room: String, username: String },
    RoomList(Vec<RoomSummary>),
    UserStatus { username: String, status: Status },
}

/// The settings a running client has now, from [`Client::applied`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub upload_limits: UploadLimits,
    /// Bytes per second.
    pub download_limit: Option<u64>,
    pub away: bool,
    pub auto_reconnect: bool,
    pub description: String,
    /// Distributed children we take at most.
    pub max_children: usize,
}

/// Handle to a running client. Cloning is cheap; the client stops when the last
/// handle is dropped.
#[derive(Debug, Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    commands: mpsc::Sender<Command>,
    state: watch::Receiver<SessionState>,
    state_tx: Arc<watch::Sender<SessionState>>,
    limiter: tokio::sync::Mutex<SearchLimiter>,
    shared: Arc<Shared>,
    search_timeout: Duration,
}

#[derive(Debug)]
enum Command {
    Search {
        token: u32,
        query: String,
    },
    /// Drop the session and sign in again now, skipping any wait.
    Reconnect,
}

impl Client {
    /// Start the client. Must be called inside a Tokio runtime.
    #[must_use]
    pub fn start(config: Config) -> Self {
        let (commands, command_rx) = mpsc::channel(64);
        let (state_tx, state) = watch::channel(SessionState::Connecting { attempt: 1 });
        let state_tx = Arc::new(state_tx);
        let shared = Arc::new(Shared::new(config.username.clone(), config.max_peer_connections, initial_token()));
        let inner = Arc::new(Inner {
            commands,
            state,
            state_tx: state_tx.clone(),
            limiter: tokio::sync::Mutex::new(SearchLimiter::new(config.max_searches, config.search_window)),
            shared: shared.clone(),
            search_timeout: config.search_timeout,
        });
        tokio::spawn(upload::schedule(shared.clone()));
        tokio::spawn(crate::distributed::keep_parent(shared.clone()));
        tokio::spawn(supervise(config, command_rx, state_tx, shared));
        Self { inner }
    }

    /// Subscribe to session state changes.
    #[must_use]
    pub fn state(&self) -> watch::Receiver<SessionState> {
        self.inner.state.clone()
    }

    /// Search the network. Waits for the rate limiter if needed, then returns a
    /// [`Search`] that yields responses as peers send them.
    pub async fn search(&self, query: &str) -> Result<Search, Error> {
        let query = query.trim();
        if query.is_empty() {
            return Err(Error::EmptyQuery);
        }
        self.ensure_online()?;

        loop {
            let wait = self.inner.limiter.lock().await.try_acquire(Instant::now());
            match wait {
                Ok(()) => break,
                Err(delay) => {
                    tracing::info!(?delay, "search rate limit reached; waiting");
                    sleep(delay).await;
                }
            }
        }
        self.ensure_online()?;

        let token = self.inner.shared.next_token();
        let (tx, rx) = mpsc::channel(256);
        self.inner.shared.registry.insert(token, tx);
        let guard = SearchGuard { token, shared: self.inner.shared.clone() };

        self.inner
            .commands
            .send(Command::Search { token, query: query.to_owned() })
            .await
            .map_err(|_| Error::Closed)?;

        Ok(Search { token, rx, deadline: Instant::now() + self.inner.search_timeout, _guard: guard })
    }

    /// Run a saved search. Wishlist searches don't use the normal search allowance;
    /// send at most one per [`Client::wishlist_interval`].
    ///
    /// # Errors
    ///
    /// When offline or the query is empty.
    pub fn wishlist_search(&self, query: &str) -> Result<Search, Error> {
        let query = query.trim();
        if query.is_empty() {
            return Err(Error::EmptyQuery);
        }
        self.ensure_online()?;
        let shared = &self.inner.shared;
        let token = shared.next_token();
        let (tx, rx) = mpsc::channel(256);
        shared.registry.insert(token, tx);
        let guard = SearchGuard { token, shared: shared.clone() };
        let server = shared.server().ok_or(Error::Closed)?;
        server.try_send(ServerRequest::WishlistSearch { token, query: query.to_owned() }).map_err(|_| Error::Closed)?;
        Ok(Search { token, rx, deadline: Instant::now() + self.inner.search_timeout, _guard: guard })
    }

    /// The phrase in `query` that the Soulseek server excludes from search, if any.
    /// Peers don't answer searches containing one, so such a search finds nothing.
    #[must_use]
    pub fn excluded_phrase(&self, query: &str) -> Option<String> {
        self.inner.shared.excluded_in(query)
    }

    /// How often the server lets us run a wishlist search (usually 12 minutes).
    #[must_use]
    pub fn wishlist_interval(&self) -> Duration {
        Duration::from_secs(u64::from(
            self.inner.shared.wishlist_interval.load(std::sync::atomic::Ordering::Relaxed).max(60),
        ))
    }

    /// Download one file from a peer. Progress is reported through the returned
    /// [`Download`]; connection problems and dropped transfers are retried.
    #[must_use]
    pub fn download(&self, request: DownloadRequest) -> Download {
        transfer::start(self.inner.shared.clone(), request)
    }

    /// Whether `username` is the account this client is signed in as. Asking the network
    /// about ourselves goes out through our own public address and can be answered by
    /// whatever sits behind it (a VPN's other customers, a hairpinning router), so those
    /// questions are answered here instead.
    fn is_us(&self, username: &str) -> bool {
        username.eq_ignore_ascii_case(&self.inner.shared.own_username)
    }

    /// Everything `username` shares. Large libraries can take a minute to arrive.
    ///
    /// # Errors
    ///
    /// When we're offline, the user can't be reached, or they don't answer in time.
    pub async fn browse(&self, username: &str) -> Result<Arc<SharedFileList>, PeerError> {
        let shared = &self.inner.shared;
        if self.is_us(username) {
            return Ok(shared.uploads.index().list());
        }
        let answer = shared.share_lists.register(username.to_owned());
        let peer = connection::connect_peer(shared, username).await?;
        peer.send(PeerMessage::SharedFileListRequest.encode())
            .await
            .map_err(|_| PeerError::Unreachable(username.into()))?;
        timeout(BROWSE_TIMEOUT, answer)
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| PeerError::TimedOut(username.into()))
    }

    /// One folder of `username`'s shares, with its subfolders.
    ///
    /// # Errors
    ///
    /// As for [`Client::browse`].
    pub async fn folder_contents(&self, username: &str, folder: &str) -> Result<Arc<FolderContents>, PeerError> {
        let shared = &self.inner.shared;
        if self.is_us(username) {
            let ours = shared.uploads.index().list();
            let prefix = format!("{folder}\\");
            let directories =
                ours.directories.iter().filter(|d| d.path == folder || d.path.starts_with(&prefix)).cloned().collect();
            return Ok(Arc::new(FolderContents { token: 0, folder: folder.to_owned(), directories }));
        }
        let token = shared.next_token();
        let answer = shared.folders.register(token);
        let peer = connection::connect_peer(shared, username).await?;
        let request = PeerMessage::FolderContentsRequest { token, folder: folder.to_owned() };
        peer.send(request.encode()).await.map_err(|_| PeerError::Unreachable(username.into()))?;
        timeout(BROWSE_TIMEOUT, answer)
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| PeerError::TimedOut(username.into()))
    }

    /// `username`'s profile: description, picture and upload slots.
    ///
    /// # Errors
    ///
    /// As for [`Client::browse`].
    pub async fn user_info(&self, username: &str) -> Result<UserInfo, PeerError> {
        let shared = &self.inner.shared;
        if self.is_us(username) {
            return Ok(shared.profile());
        }
        let answer = shared.user_infos.register(username.to_owned());
        let peer = connection::connect_peer(shared, username).await?;
        peer.send(PeerMessage::UserInfoRequest.encode()).await.map_err(|_| PeerError::Unreachable(username.into()))?;
        timeout(USER_INFO_TIMEOUT, answer)
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| PeerError::TimedOut(username.into()))
    }

    /// Whether `username` exists and is online, with the server's stats for them.
    ///
    /// # Errors
    ///
    /// When we're offline or the server doesn't answer.
    pub async fn user_presence(&self, username: &str) -> Result<UserPresence, PeerError> {
        connection::presence(&self.inner.shared, username).await
    }

    /// Wait up to `within` for `username` to be online, watching their status: `true`
    /// once they are (at once if they already are), `false` when the time ran out.
    ///
    /// # Errors
    ///
    /// When we're offline, the server doesn't answer, or there's no such user.
    pub async fn until_online(&self, username: &str, within: Duration) -> Result<bool, PeerError> {
        connection::until_online(&self.inner.shared, username, within).await
    }

    /// Cap download speed across all downloads, in bytes per second.
    pub fn set_download_limit(&self, bytes_per_second: Option<u64>) {
        self.inner.shared.download_cap.set(bytes_per_second);
    }

    /// Relay distributed searches to up to `max` other clients below us in the search
    /// tree, while we have a parent. 0 (the default) keeps delune a leaf.
    pub fn set_distributed_children(&self, max: usize) {
        crate::distributed::set_max_children(&self.inner.shared, max);
    }

    /// Whether we're part of the distributed search network, receiving other people's
    /// searches (and so able to answer them from our shares).
    #[must_use]
    pub fn has_search_parent(&self) -> bool {
        self.inner.shared.distributed_parent.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Clients below us in the distributed search tree right now.
    #[must_use]
    pub fn distributed_children(&self) -> usize {
        self.inner.shared.branch().children.len()
    }

    /// How many peers have connected to our listening port from the internet since the
    /// client started. Any at all means the port is reachable.
    #[must_use]
    pub fn incoming_connections(&self) -> u64 {
        self.inner.shared.incoming_from_internet.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Bytes downloaded and uploaded since the client started.
    #[must_use]
    pub fn transferred(&self) -> (u64, u64) {
        (self.inner.shared.download_cap.total(), self.inner.shared.upload_cap.total())
    }

    /// Chat activity from now on. Slow listeners miss old events rather than stall the client.
    #[must_use]
    pub fn chat_events(&self) -> broadcast::Receiver<ChatEvent> {
        self.inner.shared.chat.subscribe()
    }

    fn to_server(&self, request: ServerRequest) -> Result<(), Error> {
        self.ensure_online()?;
        let server = self.inner.shared.server().ok_or(Error::Closed)?;
        server.try_send(request).map_err(|_| Error::Closed)
    }

    /// Send a private message.
    ///
    /// # Errors
    ///
    /// When offline, or the message is empty.
    pub fn send_message(&self, username: &str, message: &str) -> Result<(), Error> {
        if message.trim().is_empty() {
            return Err(Error::EmptyQuery);
        }
        self.to_server(ServerRequest::MessageUser { username: username.to_owned(), message: message.to_owned() })
    }

    /// Join a chat room, now and after every reconnect.
    ///
    /// # Errors
    ///
    /// When offline.
    pub fn join_room(&self, room: &str) -> Result<(), Error> {
        self.inner.shared.rooms.lock().unwrap_or_else(PoisonError::into_inner).insert(room.to_owned());
        self.to_server(ServerRequest::JoinRoom { room: room.to_owned() })
    }

    /// Leave a chat room.
    ///
    /// # Errors
    ///
    /// When offline (the room is still forgotten).
    pub fn leave_room(&self, room: &str) -> Result<(), Error> {
        self.inner.shared.rooms.lock().unwrap_or_else(PoisonError::into_inner).remove(room);
        self.to_server(ServerRequest::LeaveRoom { room: room.to_owned() })
    }

    /// Say something in a room we're in.
    ///
    /// # Errors
    ///
    /// When offline, or the message is empty.
    pub fn say(&self, room: &str, message: &str) -> Result<(), Error> {
        if message.trim().is_empty() {
            return Err(Error::EmptyQuery);
        }
        self.to_server(ServerRequest::SayChatroom { room: room.to_owned(), message: message.to_owned() })
    }

    /// Ask for the public room list; it arrives as [`ChatEvent::RoomList`].
    ///
    /// # Errors
    ///
    /// When offline.
    pub fn request_room_list(&self) -> Result<(), Error> {
        self.to_server(ServerRequest::RoomList)
    }

    /// Share these files: answer browsing and searches from them, and upload them to
    /// whoever asks. An empty index shares nothing.
    pub fn set_share_index(&self, index: ShareIndex) {
        let counts = share_counts(&index);
        self.inner.shared.uploads.set_index(Arc::new(index));
        // Tell the server, so other people see our share counts.
        if let Some(server) = self.inner.shared.server() {
            let _ = server.try_send(counts);
        }
    }

    /// The description other people see on our profile.
    pub fn set_description(&self, description: &str) {
        description
            .clone_into(&mut self.inner.shared.description.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    }

    /// Change upload slots, per-person queue size and speed cap.
    pub fn set_upload_limits(&self, limits: UploadLimits) {
        self.inner.shared.upload_cap.set(limits.bytes_per_second);
        self.inner.shared.uploads.set_limits(limits);
    }

    /// People whose requests are refused.
    pub fn set_banned(&self, usernames: std::collections::HashSet<String>) {
        self.inner.shared.uploads.set_banned(usernames);
    }

    /// Every upload: queued, running and recently finished.
    #[must_use]
    pub fn uploads(&self) -> Vec<UploadInfo> {
        self.inner.shared.uploads.snapshot()
    }

    /// Each upload that ran, once it has finished (sent, failed or stopped).
    #[must_use]
    pub fn finished_uploads(&self) -> broadcast::Receiver<UploadInfo> {
        self.inner.shared.finished_uploads.subscribe()
    }

    /// Changes whenever an upload does.
    #[must_use]
    pub fn uploads_changed(&self) -> watch::Receiver<u64> {
        self.inner.shared.uploads.changed.subscribe()
    }

    /// Uploads that haven't finished, oldest first, to save across a restart.
    #[must_use]
    pub fn waiting_uploads(&self) -> Vec<WaitingUpload> {
        self.inner.shared.uploads.waiting()
    }

    /// Queue uploads saved before a restart. They're checked against the share index
    /// (now, or when it's next set), so files no longer shared are dropped.
    pub fn restore_uploads(&self, saved: Vec<WaitingUpload>) {
        self.inner.shared.uploads.restore(saved);
    }

    /// Stop an upload, or take it out of the queue. False if it had already finished.
    #[must_use]
    pub fn cancel_upload(&self, id: u64) -> bool {
        self.inner.shared.uploads.cancel(id)
    }

    pub fn clear_finished_uploads(&self) {
        self.inner.shared.uploads.clear_finished();
    }

    /// Start the server session afresh: sign out and back in now, or stop waiting to
    /// retry and try at once. For a session that's stuck; does nothing once the
    /// client has stopped for good (a rejected password).
    pub fn reconnect(&self) {
        let _ = self.inner.commands.try_send(Command::Reconnect);
    }

    /// Listen for peers on `port` from now on, without signing out. The new port is
    /// bound before the old one closes, so a port that's taken leaves things as they
    /// were. `Some(0)` picks a free port; `None` stops listening.
    ///
    /// # Errors
    ///
    /// When `port` can't be listened on.
    pub async fn set_listen_port(&self, port: Option<u16>) -> std::io::Result<Option<u16>> {
        let shared = &self.inner.shared;
        if port.is_some_and(|p| p != 0) && port == shared.listen_port() {
            return Ok(port);
        }
        let listener = match port {
            Some(port) => Some(TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await?),
            None => None,
        };
        let bound = shared.listen_on(listener);
        tracing::info!(port = ?bound, "listening for peers on a new port");
        if let Some(port) = bound
            && let Some(server) = shared.server()
        {
            let _ = server.try_send(ServerRequest::SetWaitPort { port: u32::from(port) });
        }
        self.inner.state_tx.send_modify(|state| {
            if let SessionState::Online { listen_port, .. } = state {
                *listen_port = bound;
            }
        });
        Ok(bound)
    }

    /// The settings in force right now, as last set.
    #[must_use]
    pub fn applied(&self) -> Applied {
        let shared = &self.inner.shared;
        Applied {
            upload_limits: shared.uploads.limits(),
            download_limit: shared.download_cap.limit(),
            away: shared.away.load(std::sync::atomic::Ordering::Relaxed),
            auto_reconnect: shared.auto_reconnect.load(std::sync::atomic::Ordering::Relaxed),
            description: shared.description.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            max_children: shared.max_children.load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    /// The port peers reach us on now, if we listen.
    #[must_use]
    pub fn listen_port(&self) -> Option<u16> {
        self.inner.shared.listen_port()
    }

    /// Show as away (or online) to other people, now and after every reconnect.
    pub fn set_away(&self, away: bool) {
        let shared = &self.inner.shared;
        if shared.away.swap(away, std::sync::atomic::Ordering::Relaxed) == away {
            return;
        }
        if let Some(server) = shared.server() {
            let _ = server.try_send(ServerRequest::SetStatus(status(away)));
        }
    }

    /// Whether to sign back in on our own when the connection drops. Turning it back
    /// on while waiting signs in straight away.
    pub fn set_auto_reconnect(&self, on: bool) {
        let shared = &self.inner.shared;
        if shared.auto_reconnect.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
            shared.auto_reconnect_changed.notify_waiters();
        }
    }

    fn ensure_online(&self) -> Result<(), Error> {
        match &*self.inner.state.borrow() {
            SessionState::Online { .. } => Ok(()),
            other => Err(Error::NotOnline(other.clone())),
        }
    }
}

/// An in-flight search. Dropping it stops collecting responses.
#[derive(Debug)]
pub struct Search {
    token: u32,
    rx: mpsc::Receiver<SearchResponse>,
    deadline: Instant,
    _guard: SearchGuard,
}

impl Search {
    #[must_use]
    pub const fn token(&self) -> u32 {
        self.token
    }

    /// The next response, or `None` once the search has timed out.
    pub async fn next(&mut self) -> Option<SearchResponse> {
        tokio::time::timeout_at(self.deadline, self.rx.recv()).await.ok().flatten()
    }
}

#[derive(Debug)]
struct SearchGuard {
    token: u32,
    shared: Arc<Shared>,
}

impl Drop for SearchGuard {
    fn drop(&mut self) {
        self.shared.registry.remove(self.token);
    }
}

/// Routes search responses from peer connections to the search that asked.
#[derive(Debug, Clone, Default)]
pub(crate) struct Registry(Arc<Mutex<HashMap<u32, mpsc::Sender<SearchResponse>>>>);

impl Registry {
    pub(crate) fn insert(&self, token: u32, tx: mpsc::Sender<SearchResponse>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(token, tx);
    }

    pub(crate) fn remove(&self, token: u32) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&token);
    }

    pub(crate) fn deliver(&self, response: SearchResponse) {
        if response.files.is_empty() {
            return;
        }
        let tx = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&response.token).cloned();
        if let Some(tx) = tx {
            // A full channel means the consumer is far behind; dropping is kinder than
            // stalling every peer connection.
            let _ = tx.try_send(response);
        } else {
            tracing::trace!(token = response.token, "response for unknown or finished search");
        }
    }
}

fn initial_token() -> u32 {
    // Tokens only need to be unique within this client; start somewhere arbitrary so
    // restarts don't reuse recent tokens.
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() | 1)
}

enum SessionEnd {
    Shutdown,
    Stopped(StopReason),
    Lost { reason: String, was_online: bool },
}

/// How we show to others.
const fn status(away: bool) -> Status {
    if away { Status::Away } else { Status::Online }
}

async fn supervise(
    config: Config,
    mut commands: mpsc::Receiver<Command>,
    state: Arc<watch::Sender<SessionState>>,
    shared: Arc<Shared>,
) {
    if let Some(port) = config.listen_port {
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(listener) => {
                shared.listen_on(Some(listener));
            }
            Err(error) => tracing::warn!(port, %error, "can't listen for peers; results will be slower and fewer"),
        }
    }

    let mut attempt = 1;
    loop {
        state.send_replace(SessionState::Connecting { attempt });
        let end = run_session(&config, &mut commands, &state, &shared).await;
        shared.set_server(None);
        match end {
            SessionEnd::Shutdown => {
                state.send_replace(SessionState::Stopped(StopReason::Shutdown));
                break;
            }
            SessionEnd::Stopped(reason) if !recoverable(&reason) => {
                tracing::warn!(?reason, "Soulseek session stopped");
                state.send_replace(SessionState::Stopped(reason));
                // Keep draining so callers get `Closed`-style errors instead of hanging.
                while commands.recv().await.is_some() {}
                break;
            }
            end @ (SessionEnd::Stopped(_) | SessionEnd::Lost { .. }) => {
                let (reason, retry_in) = match end {
                    // Another client took the account. Take it back later rather than
                    // staying offline until someone restarts delune, but not so soon that
                    // two clients fight over it.
                    SessionEnd::Stopped(StopReason::LoggedInElsewhere) => {
                        attempt = 1;
                        ("This Soulseek account signed in from another client".to_owned(), config.relogin_after)
                    }
                    SessionEnd::Stopped(StopReason::LoginRejected(LoginRejection::Other(why))) => (
                        format!("Soulseek refused the login ({why})"),
                        backoff(config.reconnect_base, attempt).max(Duration::from_secs(60)),
                    ),
                    SessionEnd::Lost { reason, was_online } => {
                        if was_online {
                            attempt = 1;
                        }
                        (reason, backoff(config.reconnect_base, attempt))
                    }
                    SessionEnd::Stopped(_) | SessionEnd::Shutdown => unreachable!("handled above"),
                };
                tracing::warn!(%reason, ?retry_in, "lost Soulseek connection");
                state.send_replace(SessionState::Reconnecting { reason, retry_in });
                attempt += 1;

                let wake = sleep(retry_in);
                tokio::pin!(wake);
                loop {
                    let auto = shared.auto_reconnect.load(std::sync::atomic::Ordering::Relaxed);
                    let toggled = shared.auto_reconnect_changed.notified();
                    tokio::select! {
                        () = &mut wake, if auto => break,
                        // Turned back on while waiting: sign in now.
                        () = toggled => if shared.auto_reconnect.load(std::sync::atomic::Ordering::Relaxed) { break },
                        cmd = commands.recv() => match cmd {
                            None => {
                                state.send_replace(SessionState::Stopped(StopReason::Shutdown));
                                shared.stop_listening();
                                return;
                            }
                            // Searches are refused while offline, so this can only be a
                            // race with the connection dropping; the search simply times out.
                            Some(Command::Search { .. }) => {}
                            Some(Command::Reconnect) => break,
                        },
                    }
                }
            }
        }
    }
    shared.stop_listening();
}

/// Whether a stopped session is worth trying again: not when the credentials are wrong.
const fn recoverable(reason: &StopReason) -> bool {
    matches!(reason, StopReason::LoggedInElsewhere | StopReason::LoginRejected(LoginRejection::Other(_)))
}

fn backoff(base: Duration, attempt: u32) -> Duration {
    let factor = 1u32 << attempt.saturating_sub(1).min(16);
    base.saturating_mul(factor).min(Duration::from_secs(300))
}

async fn run_session(
    config: &Config,
    commands: &mut mpsc::Receiver<Command>,
    state: &watch::Sender<SessionState>,
    shared: &Arc<Shared>,
) -> SessionEnd {
    let lost = |reason: String| SessionEnd::Lost { reason, was_online: false };

    let stream = match timeout(CONNECT_TIMEOUT, TcpStream::connect(&config.server)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(e)) => return lost(format!("can't connect to {}: {e}", config.server)),
        Err(_) => return lost(format!("timed out connecting to {}", config.server)),
    };
    let mut server = Framed::new(stream, FrameCodec::new(MAX_SERVER_FRAME));

    let login = ServerRequest::Login { username: config.username.clone(), password: config.password.clone() };
    if let Err(e) = server.send(login.encode()).await {
        return lost(format!("login failed to send: {e}"));
    }

    let (public_ip, supporter) = loop {
        let frame = match timeout(CONNECT_TIMEOUT, server.next()).await {
            Ok(Some(Ok(frame))) => frame,
            Ok(Some(Err(e))) => return lost(format!("login failed: {e}")),
            Ok(None) => return lost("server closed the connection during login".into()),
            Err(_) => return lost("server didn't answer the login".into()),
        };
        match decode_server(&frame) {
            Some(ServerEvent::LoginOk { public_ip, supporter, greeting }) => {
                tracing::info!(%public_ip, supporter, greeting = %greeting.trim(), "logged in to Soulseek");
                break (public_ip, supporter);
            }
            Some(ServerEvent::LoginRejected(reason)) => {
                return SessionEnd::Stopped(StopReason::LoginRejected(reason));
            }
            // Nothing else should arrive before the login reply; ignore it if it does.
            _ => {}
        }
    };

    let sharing = share_counts(&shared.uploads.index());
    let mut greeting = vec![
        sharing.clone(),
        ServerRequest::SetStatus(status(shared.away.load(std::sync::atomic::Ordering::Relaxed))),
        ServerRequest::RoomList,
        // Our own stats: the server's measure of our upload speed goes in search results.
        ServerRequest::GetUserStats { username: shared.own_username.clone() },
    ];
    // A new session starts the distributed network afresh.
    crate::distributed::reset(shared);
    greeting.extend(crate::distributed::greeting(shared));
    let rooms: Vec<String> = shared.rooms.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect();
    greeting.extend(rooms.into_iter().map(|room| ServerRequest::JoinRoom { room }));
    let listen_port = shared.listen_port();
    if let Some(port) = listen_port {
        greeting.insert(0, ServerRequest::SetWaitPort { port: u32::from(port) });
    }
    for request in greeting {
        if let Err(e) = server.send(request.encode()).await {
            return lost(format!("connection dropped after login: {e}"));
        }
    }

    state.send_replace(SessionState::Online { public_ip, listen_port, supporter });
    let lost = |reason: String| SessionEnd::Lost { reason, was_online: true };

    // Connection and transfer tasks talk to the server through this outbox.
    let (server_out, mut server_out_rx) = mpsc::channel::<ServerRequest>(256);
    shared.set_server(Some(server_out.clone()));
    // The share index may have been set while we were signing in, when there was no
    // outbox to tell the server through: the server would show the old counts until
    // the next rescan, hours later.
    let now_sharing = share_counts(&shared.uploads.index());
    if now_sharing != sharing {
        let _ = server_out.try_send(now_sharing);
    }
    drop(server_out);
    let mut ping = tokio::time::interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);

    loop {
        let outgoing = tokio::select! {
            frame = server.next() => match frame {
                Some(Ok(frame)) => {
                    if let Some(event) = decode_server(&frame)
                        && let Some(end) = on_server_event(event, shared)
                    {
                        return end;
                    }
                    continue;
                }
                Some(Err(e)) => return lost(format!("server connection error: {e}")),
                None => return lost("server closed the connection".into()),
            },
            cmd = commands.recv() => match cmd {
                None => return SessionEnd::Shutdown,
                Some(Command::Search { token, query }) => {
                    tracing::debug!(token, %query, "searching");
                    ServerRequest::FileSearch { token, query }
                }
                Some(Command::Reconnect) => return lost("restarting the session".into()),
            },
            Some(request) = server_out_rx.recv() => request,
            _ = ping.tick() => ServerRequest::Ping,
        };
        if let Err(e) = server.send(outgoing.encode()).await {
            return lost(format!("server connection error: {e}"));
        }
    }
}

/// Our share counts, as the server shows them to others.
fn share_counts(index: &ShareIndex) -> ServerRequest {
    ServerRequest::SharedFoldersFiles {
        folders: u32::try_from(index.folder_count()).unwrap_or(u32::MAX),
        files: u32::try_from(index.file_count()).unwrap_or(u32::MAX),
    }
}

/// Act on one server message during a session. Returns how the session ends, if it does.
fn on_server_event(event: ServerEvent, shared: &Arc<Shared>) -> Option<SessionEnd> {
    let chat = |event: ChatEvent| {
        let _ = shared.chat.send(event);
    };
    match event {
        ServerEvent::ConnectToPeer {
            username,
            kind: Some(kind @ (ConnectionType::Peer | ConnectionType::File | ConnectionType::Distributed)),
            ip,
            port,
            token,
        } => {
            tracing::trace!(%username, %ip, port, token, ?kind, "server asks us to connect to peer");
            if let Ok(port) = u16::try_from(port) {
                tokio::spawn(connection::pierce(SocketAddr::from((ip, port)), token, username, kind, shared.clone()));
            }
        }
        ServerEvent::PeerAddress { username, ip, port } => {
            if let Ok(port) = u16::try_from(port) {
                shared.deliver_address(&username, SocketAddr::from((ip, port)));
            }
        }
        ServerEvent::Relogged => return Some(SessionEnd::Stopped(StopReason::LoggedInElsewhere)),
        ServerEvent::FileSearch { username, token, query } => upload::answer_search(shared, username, token, &query),
        ServerEvent::WatchedUser(presence) => {
            let username = presence.username.clone();
            connection::status_seen(shared, &username, presence.status);
            shared.presences.deliver(&username, presence);
        }
        ServerEvent::UserStats { username, avg_speed, .. } if username == shared.own_username => {
            shared.uploads.set_avg_speed(avg_speed);
        }
        ServerEvent::PrivateMessage { id, timestamp, username, message, .. } => {
            // Acknowledge, or the server keeps resending it.
            if let Some(outbox) = shared.server() {
                let _ = outbox.try_send(ServerRequest::MessageAcked { id });
            }
            chat(ChatEvent::PrivateMessage { timestamp, username, message });
        }
        ServerEvent::JoinedRoom { room, members } => chat(ChatEvent::JoinedRoom { room, members }),
        ServerEvent::LeftRoom { room } => chat(ChatEvent::LeftRoom { room }),
        ServerEvent::RoomMessage { room, username, message } => {
            chat(ChatEvent::RoomMessage { room, username, message });
        }
        ServerEvent::UserJoinedRoom { room, member } => chat(ChatEvent::UserJoinedRoom { room, member }),
        ServerEvent::UserLeftRoom { room, username } => chat(ChatEvent::UserLeftRoom { room, username }),
        ServerEvent::RoomList(rooms) => chat(ChatEvent::RoomList(rooms)),
        ServerEvent::PossibleParents(candidates) => crate::distributed::on_possible_parents(shared, candidates),
        ServerEvent::EmbeddedMessage { code, message } => {
            if let Ok(crate::distributed::DistributedMessage::Search { username, token, query }) =
                crate::distributed::DistributedMessage::decode_body(code, &message)
            {
                crate::distributed::answer(shared, username, token, &query);
            }
        }
        ServerEvent::ResetDistributed => {
            crate::distributed::reset(shared);
            crate::distributed::announce(shared);
        }
        ServerEvent::WishlistInterval(seconds) => {
            shared.wishlist_interval.store(seconds, std::sync::atomic::Ordering::Relaxed);
        }
        ServerEvent::ExcludedSearchPhrases(phrases) => {
            tracing::info!(count = phrases.len(), "the server says which search phrases it excludes");
            shared.set_excluded_phrases(phrases);
        }
        ServerEvent::UserStatus { username, status, .. } => {
            connection::status_seen(shared, &username, status);
            chat(ChatEvent::UserStatus { username, status });
        }
        other => tracing::trace!(?other, "server message"),
    }
    None
}

fn decode_server(frame: &[u8]) -> Option<ServerEvent> {
    let decoded = split_code(frame).and_then(|(code, body)| ServerEvent::decode(code, body));
    match decoded {
        Ok(event) => Some(event),
        Err(error) => {
            tracing::debug!(%error, "undecodable server message");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        let base = Duration::from_secs(5);
        assert_eq!(backoff(base, 1), Duration::from_secs(5));
        assert_eq!(backoff(base, 2), Duration::from_secs(10));
        assert_eq!(backoff(base, 4), Duration::from_secs(40));
        assert_eq!(backoff(base, 50), Duration::from_secs(300));
    }

    fn response(token: u32, files: usize) -> SearchResponse {
        SearchResponse {
            username: "peer".into(),
            token,
            files: (0..files)
                .map(|i| crate::peer::SharedFile {
                    path: format!("a\\{i}.flac"),
                    size: 1,
                    extension: "flac".into(),
                    bitrate_kbps: None,
                    duration_secs: None,
                    vbr: false,
                    sample_rate: None,
                    bit_depth: None,
                })
                .collect(),
            free_slot: true,
            avg_speed: 0,
            queue_length: 0,
            private_files: vec![],
        }
    }

    #[tokio::test]
    async fn registry_routes_by_token_and_skips_empty() {
        let registry = Registry::default();
        let (tx, mut rx) = mpsc::channel(4);
        registry.insert(7, tx);
        registry.deliver(response(7, 0));
        registry.deliver(response(8, 1));
        registry.deliver(response(7, 2));
        assert_eq!(rx.recv().await.unwrap().files.len(), 2);
        assert!(rx.try_recv().is_err());
        registry.remove(7);
        registry.deliver(response(7, 1));
        assert!(rx.try_recv().is_err());
    }
}
