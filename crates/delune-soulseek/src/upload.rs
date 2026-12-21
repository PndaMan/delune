//! Uploads: sending what we share to the people who ask.
//!
//! ```text
//!  peer                                  us
//!  ── P ─ QueueUpload(file) ─────────────▶      queued if we share it
//!  ◀───── PlaceInQueueResponse(place) ───      when they ask where they are
//!  ◀───── TransferRequest(token, size) ──      when an upload slot frees up
//!  ── P ─ TransferResponse(token, ok) ───▶
//!  ◀══ F ═ PeerInit or PierceFirewall ═══      we open a file connection
//!  ◀══ F ═ token (u32, unframed) ════════
//!  ══ F ═ offset (u64, unframed) ════════▶
//!  ◀══ F ═ file bytes ═══════════════════      until they close the connection
//! ```
//!
//! Only files in the [`ShareIndex`] can be sent, looked up by their virtual path, so
//! a request can never reach anything else on disk. Uploads run a few at a time
//! (one per person), and everything waiting is visible to the app, which can cancel
//! uploads or refuse people outright.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::BytesMut;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Notify, oneshot, watch};
use tokio::time::{Instant, sleep, timeout};

use crate::connection::{self, PeerSender, Shared};
use crate::peer::{PeerInit, PeerMessage, SearchResponse, direction};
use crate::server::{ConnectionType, ServerRequest};
use crate::sharing::ShareIndex;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);
const FILE_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const OFFSET_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
const KEEP_FINISHED: usize = 200;
/// An upload whose downloader couldn't be reached goes back in the queue and is
/// tried again after this long, as Nicotine+ does with its timed-out uploads.
const RETRY_AFTER: Duration = Duration::from_secs(3 * 60);
/// Tries before an unreachable downloader's upload is given up on.
const MAX_ATTEMPTS: u32 = 5;

/// How generous to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadLimits {
    /// Uploads running at once (never more than one per person).
    pub slots: usize,
    /// Files one person may have waiting.
    pub queue_per_user: usize,
    /// Overall upload speed cap in bytes per second, shared by all uploads.
    pub bytes_per_second: Option<u64>,
    /// Refuse people who share nothing themselves.
    pub refuse_leechers: bool,
}

impl Default for UploadLimits {
    fn default() -> Self {
        Self { slots: 3, queue_per_user: 200, bytes_per_second: None, refuse_leechers: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadState {
    Queued,
    Connecting,
    Transferring { bytes: u64 },
    Completed { bytes: u64 },
    Failed { reason: String },
    Cancelled,
}

impl UploadState {
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        matches!(self, Self::Completed { .. } | Self::Failed { .. } | Self::Cancelled)
    }
}

/// An upload that hasn't finished, as saved across restarts. Running ones are saved
/// too: a restart cuts them off, and the downloader still wants the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingUpload {
    pub username: String,
    /// Virtual path, as they asked for it.
    pub filename: String,
    /// Unix seconds.
    pub queued_at: u64,
}

/// One upload, as the app sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadInfo {
    pub id: u64,
    pub username: String,
    /// Virtual path, as they asked for it.
    pub filename: String,
    pub size: u64,
    pub state: UploadState,
    /// Unix seconds.
    pub queued_at: u64,
    /// Average speed so far, bytes per second.
    pub speed: u64,
}

#[derive(Debug)]
struct Entry {
    info: UploadInfo,
    disk_path: PathBuf,
    cancel: watch::Sender<bool>,
    /// Times we tried to reach the downloader and couldn't.
    attempts: u32,
    /// Queued, but not to be tried again before this.
    retry_at: Option<Instant>,
}

impl Entry {
    /// Queued and due: the next free slot could go to it.
    fn ready(&self, now: Instant) -> bool {
        self.info.state == UploadState::Queued && self.retry_at.is_none_or(|at| at <= now)
    }
}

/// How one upload attempt went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// We couldn't reach them, or they didn't answer: worth trying again later.
    Unreachable(String),
    /// They said no (they cancelled it, or already have it).
    Declined(String),
    /// It broke once under way: they're told, so their client asks again.
    Broken(String),
    /// They share nothing, and we refuse people who don't.
    Leecher,
}

#[derive(Debug, Default)]
struct Inner {
    index: Arc<ShareIndex>,
    limits: UploadLimits,
    entries: VecDeque<Entry>,
    next_id: u64,
    banned: HashSet<String>,
    /// Answers to our `TransferRequest`s, by token.
    responses: HashMap<u32, oneshot::Sender<(bool, Option<String>)>>,
    /// Incoming `PierceFirewall` file connections for uploads, by token.
    file_connections: HashMap<u32, oneshot::Sender<(TcpStream, BytesMut)>>,
    /// Saved uploads waiting for the share index, which they're checked against.
    restore: Vec<WaitingUpload>,
    /// Our upload speed in bytes per second, as the server measured it and as our
    /// own uploads since went. Search results carry it: people pick fast sources.
    avg_speed: u32,
}

/// Every upload, queued, running or recently finished.
#[derive(Debug)]
pub(crate) struct Uploads {
    inner: Mutex<Inner>,
    wake: Notify,
    /// Bumped whenever anything changes, for the app to refresh.
    pub changed: watch::Sender<u64>,
}

impl Default for Uploads {
    fn default() -> Self {
        Self { inner: Mutex::default(), wake: Notify::new(), changed: watch::channel(0).0 }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Uploads {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn touch(&self) {
        self.changed.send_modify(|v| *v += 1);
    }

    pub fn index(&self) -> Arc<ShareIndex> {
        self.lock().index.clone()
    }

    /// Share `index` from now on. Queued uploads of files it no longer has are
    /// cancelled (turning sharing off empties it); running ones finish.
    pub fn set_index(&self, index: Arc<ShareIndex>) {
        let dropped = {
            let mut inner = self.lock();
            let mut dropped = 0usize;
            for entry in &mut inner.entries {
                if entry.info.state == UploadState::Queued && index.lookup(&entry.info.filename).is_none() {
                    entry.info.state = UploadState::Cancelled;
                    dropped += 1;
                }
            }
            inner.index = index;
            dropped
        };
        if dropped > 0 {
            tracing::info!(dropped, "cancelled queued uploads of files no longer shared");
            self.touch();
        }
        self.apply_restore();
    }

    /// Upload slots, as told to people who look at our profile.
    pub fn slots(&self) -> usize {
        self.lock().limits.slots
    }

    /// Uploads that haven't finished, oldest first.
    pub fn waiting(&self) -> Vec<WaitingUpload> {
        let inner = self.lock();
        // Saved ones still waiting for the index count too, or saving now would drop them.
        let mut waiting: Vec<WaitingUpload> = inner.restore.clone();
        waiting.extend(inner.entries.iter().filter(|e| !e.info.state.is_finished()).map(|e| WaitingUpload {
            username: e.info.username.clone(),
            filename: e.info.filename.clone(),
            queued_at: e.info.queued_at,
        }));
        waiting
    }

    /// Queue saved uploads again: now if the share index is ready, else once it is.
    pub fn restore(&self, mut saved: Vec<WaitingUpload>) {
        saved.sort_by_key(|w| w.queued_at);
        self.lock().restore.extend(saved);
        self.apply_restore();
    }

    fn apply_restore(&self) {
        let saved = {
            let mut inner = self.lock();
            if inner.index.file_count() == 0 || inner.restore.is_empty() {
                return;
            }
            std::mem::take(&mut inner.restore)
        };
        let mut queued = 0usize;
        for w in &saved {
            // Files no longer shared, banned people and full queues are skipped quietly:
            // the downloader hears why when it next asks.
            if self.enqueue_at(&w.username, &w.filename, w.queued_at).is_none() {
                queued += 1;
            }
        }
        tracing::info!(queued, saved = saved.len(), "restored the upload queue");
    }

    pub fn limits(&self) -> UploadLimits {
        self.lock().limits
    }

    /// Our average upload speed, bytes per second; 0 until we know.
    pub fn avg_speed(&self) -> u32 {
        self.lock().avg_speed
    }

    /// The server's figure for our upload speed.
    pub fn set_avg_speed(&self, speed: u32) {
        if speed > 0 {
            self.lock().avg_speed = speed;
        }
    }

    /// An upload finished at `speed`: fold it into the average.
    fn record_speed(&self, speed: u32) {
        let mut inner = self.lock();
        inner.avg_speed = match inner.avg_speed {
            0 => speed,
            avg => u32::try_from((u64::from(avg) * 3 + u64::from(speed)) / 4).unwrap_or(u32::MAX),
        };
    }

    pub fn set_limits(&self, limits: UploadLimits) {
        self.lock().limits = limits;
        self.wake.notify_one();
    }

    pub fn set_banned(&self, banned: HashSet<String>) {
        self.lock().banned = banned;
    }

    pub fn snapshot(&self) -> Vec<UploadInfo> {
        self.lock().entries.iter().map(|e| e.info.clone()).collect()
    }

    /// Whether a new person's request would start straight away, and how many files
    /// are waiting.
    ///
    /// Uploads run one per person, so someone queueing a whole album takes one slot,
    /// not all of them: the slot is free while the people uploading and the people
    /// due next leave one over. Counting every queued file instead showed "no free
    /// slot" for as long as anyone had an album waiting, and searchers rank, and
    /// often filter out, people without a free slot.
    pub fn availability(&self) -> (bool, u32) {
        let inner = self.lock();
        let now = Instant::now();
        let running: HashSet<&str> =
            inner.entries.iter().filter(|e| is_running(&e.info.state)).map(|e| e.info.username.as_str()).collect();
        let next: HashSet<&str> = inner
            .entries
            .iter()
            .filter(|e| e.ready(now) && !running.contains(e.info.username.as_str()))
            .map(|e| e.info.username.as_str())
            .collect();
        let waiting = inner.entries.iter().filter(|e| e.info.state == UploadState::Queued).count();
        (running.len() + next.len() < inner.limits.slots, u32::try_from(waiting).unwrap_or(u32::MAX))
    }

    pub fn cancel(&self, id: u64) -> bool {
        let mut inner = self.lock();
        let Some(entry) = inner.entries.iter_mut().find(|e| e.info.id == id) else { return false };
        if entry.info.state.is_finished() {
            return false;
        }
        if entry.info.state == UploadState::Queued {
            entry.info.state = UploadState::Cancelled;
        }
        let _ = entry.cancel.send(true);
        drop(inner);
        self.touch();
        true
    }

    /// Forget finished uploads.
    pub fn clear_finished(&self) {
        self.lock().entries.retain(|e| !e.info.state.is_finished());
        self.touch();
    }

    fn set_state(&self, id: u64, state: UploadState, speed: Option<u64>) {
        let mut inner = self.lock();
        if let Some(entry) = inner.entries.iter_mut().find(|e| e.info.id == id) {
            entry.info.state = state;
            if let Some(speed) = speed {
                entry.info.speed = speed;
            }
        }
        // Keep a short history of finished uploads.
        let finished = inner.entries.iter().filter(|e| e.info.state.is_finished()).count();
        if finished > KEEP_FINISHED
            && let Some(oldest) = inner.entries.iter().position(|e| e.info.state.is_finished())
        {
            inner.entries.remove(oldest);
        }
        drop(inner);
        self.touch();
    }

    fn place(&self, username: &str, filename: &str) -> Option<u32> {
        let inner = self.lock();
        let queued = inner.entries.iter().filter(|e| e.info.state == UploadState::Queued);
        queued
            .enumerate()
            .find(|(_, e)| e.info.username == username && e.info.filename == filename)
            .map(|(i, _)| u32::try_from(i + 1).unwrap_or(u32::MAX))
    }

    /// Someone asked for a file. Returns the denial to send, if any.
    fn enqueue(&self, username: &str, filename: &str) -> Option<&'static str> {
        self.enqueue_at(username, filename, now())
    }

    fn enqueue_at(&self, username: &str, filename: &str, queued_at: u64) -> Option<&'static str> {
        let mut inner = self.lock();
        if inner.banned.contains(username) {
            return Some("Banned");
        }
        let Some(file) = inner.index.lookup(filename) else { return Some("File not shared.") };
        let (size, disk_path) = (file.file.size, file.disk_path.clone());
        let already = inner
            .entries
            .iter()
            .any(|e| e.info.username == username && e.info.filename == filename && !e.info.state.is_finished());
        if already {
            return None;
        }
        let waiting =
            inner.entries.iter().filter(|e| e.info.username == username && !e.info.state.is_finished()).count();
        if waiting >= inner.limits.queue_per_user {
            return Some("Too many files");
        }
        inner.next_id += 1;
        let info = UploadInfo {
            id: inner.next_id,
            username: username.to_owned(),
            filename: filename.to_owned(),
            size,
            state: UploadState::Queued,
            queued_at,
            speed: 0,
        };
        inner.entries.push_back(Entry {
            info,
            disk_path,
            cancel: watch::channel(false).0,
            attempts: 0,
            retry_at: None,
        });
        drop(inner);
        self.touch();
        self.wake.notify_one();
        None
    }

    /// Queued uploads that can start now, marked as connecting.
    fn startable(&self) -> Vec<(UploadInfo, PathBuf, watch::Receiver<bool>)> {
        let mut inner = self.lock();
        let slots = inner.limits.slots;
        let mut busy: HashSet<String> =
            inner.entries.iter().filter(|e| is_running(&e.info.state)).map(|e| e.info.username.clone()).collect();
        let mut free = slots.saturating_sub(busy.len());
        let mut ready = Vec::new();
        let now = Instant::now();
        for entry in &mut inner.entries {
            if free == 0 {
                break;
            }
            if !entry.ready(now) || busy.contains(&entry.info.username) {
                continue;
            }
            entry.retry_at = None;
            entry.info.state = UploadState::Connecting;
            let (cancel, rx) = watch::channel(false);
            entry.cancel = cancel;
            busy.insert(entry.info.username.clone());
            free -= 1;
            ready.push((entry.info.clone(), entry.disk_path.clone(), rx));
        }
        ready
    }
}

impl Uploads {
    /// Record how an upload attempt ended. Returns the message the downloader should
    /// get, if any, and whether the upload has finished for good.
    ///
    /// A downloader we couldn't reach goes back in the queue to be tried again, a
    /// few times, instead of failing at once: people go offline for a moment, or are
    /// behind a firewall the first time, and some clients (slskd among them) never
    /// ask again for a download they think is still queued. A decline needs no
    /// answer, and a transfer that broke under way gets `UploadFailed`, which makes
    /// Nicotine+ and slskd queue it again.
    pub(crate) fn finish(&self, id: u64, outcome: Result<u64, Failure>) -> (Option<PeerMessage>, bool) {
        let mut inner = self.lock();
        let Some(entry) = inner.entries.iter_mut().find(|e| e.info.id == id) else { return (None, true) };
        let filename = entry.info.filename.clone();
        let (state, message) = match outcome {
            Ok(bytes) => (UploadState::Completed { bytes }, None),
            Err(Failure::Unreachable(reason)) => {
                entry.attempts += 1;
                if entry.attempts < MAX_ATTEMPTS && entry.info.state != UploadState::Cancelled {
                    tracing::debug!(username = %entry.info.username, %reason, attempts = entry.attempts, "upload waits to try again");
                    entry.info.state = UploadState::Queued;
                    entry.retry_at = Some(Instant::now() + RETRY_AFTER);
                    drop(inner);
                    self.touch();
                    return (None, false);
                }
                (UploadState::Failed { reason }, Some(PeerMessage::UploadFailed { filename }))
            }
            Err(Failure::Declined(reason)) => (UploadState::Failed { reason }, None),
            Err(Failure::Broken(reason)) => {
                (UploadState::Failed { reason }, Some(PeerMessage::UploadFailed { filename }))
            }
            Err(Failure::Leecher) => (
                UploadState::Failed { reason: LEECHER_REASON.to_owned() },
                Some(PeerMessage::UploadDenied { filename, reason: "Banned".into() }),
            ),
        };
        drop(inner);
        self.set_state(id, state, None);
        (message, true)
    }
}

const fn is_running(state: &UploadState) -> bool {
    matches!(state, UploadState::Connecting | UploadState::Transferring { .. })
}

/// Handle upload-related messages from a peer. Returns whether the message was one.
pub(crate) fn on_peer_message(shared: &Shared, username: &str, message: &PeerMessage, reply: &PeerSender) -> bool {
    let uploads = &shared.uploads;
    match message {
        PeerMessage::QueueUpload { filename } => {
            if let Some(reason) = uploads.enqueue(username, filename) {
                let denial = PeerMessage::UploadDenied { filename: filename.clone(), reason: reason.to_owned() };
                let _ = reply.try_send(denial.encode());
            }
        }
        PeerMessage::PlaceInQueueRequest { filename } => {
            // Not in the queue: we restarted (or never saw their request), so queue it
            // now. Saying nothing would leave it waiting on their side for good.
            let place = match uploads.place(username, filename) {
                Some(place) => Some(place),
                None => match uploads.enqueue(username, filename) {
                    None => uploads.place(username, filename),
                    Some(reason) => {
                        let denial =
                            PeerMessage::UploadDenied { filename: filename.clone(), reason: reason.to_owned() };
                        let _ = reply.try_send(denial.encode());
                        None
                    }
                },
            };
            if let Some(place) = place {
                let response = PeerMessage::PlaceInQueueResponse { filename: filename.clone(), place };
                let _ = reply.try_send(response.encode());
            }
        }
        // Old clients ask to download with a TransferRequest; queue it like QueueUpload.
        PeerMessage::TransferRequest { direction: direction::DOWNLOAD, token, filename, .. } => {
            let reason = uploads.enqueue(username, filename).unwrap_or("Queued");
            let response =
                PeerMessage::TransferResponse { token: *token, allowed: false, reason: Some(reason.to_owned()) };
            let _ = reply.try_send(response.encode());
        }
        PeerMessage::TransferResponse { token, allowed, reason } => {
            let Some(waiter) = uploads.lock().responses.remove(token) else { return false };
            let _ = waiter.send((*allowed, reason.clone()));
        }
        _ => return false,
    }
    true
}

/// A `PierceFirewall` whose token might belong to one of our uploads.
pub(crate) fn on_pierced_file_connection(shared: &Shared, token: u32, stream: TcpStream, buffered: BytesMut) -> bool {
    let Some(waiter) = shared.uploads.lock().file_connections.remove(&token) else { return false };
    let _ = waiter.send((stream, buffered));
    true
}

/// Answer someone's search from our shares, if anything matches.
pub(crate) fn answer_search(shared: &Arc<Shared>, username: String, token: u32, query: &str) {
    if username == shared.own_username {
        return;
    }
    // The server asks clients not to answer searches for these, nor share files named so.
    if shared.excluded_in(query).is_some() {
        return;
    }
    let mut files = shared.uploads.index().search(query);
    files.retain(|f| shared.excluded_in(&f.path).is_none());
    if files.is_empty() {
        return;
    }
    // Answering takes a peer connection, held until it goes quiet. Busy searches
    // match often, and would otherwise take every connection, leaving none for the
    // people who then ask to download.
    if !shared.has_peer(&username) && !shared.can_spare_peer_connection() {
        tracing::trace!(%username, "too busy to answer a search");
        return;
    }
    let (free_slot, queue_length) = shared.uploads.availability();
    let response = SearchResponse {
        username: shared.own_username.clone(),
        token,
        files,
        free_slot,
        avg_speed: shared.uploads.avg_speed(),
        queue_length,
        private_files: vec![],
    };
    let shared = shared.clone();
    tokio::spawn(async move {
        match connection::connect_peer(&shared, &username).await {
            Ok(peer) => {
                tracing::debug!(%username, files = response.files.len(), "answering search");
                let _ = peer.send(response.encode()).await;
            }
            Err(error) => tracing::trace!(%username, %error, "couldn't deliver search results"),
        }
    });
}

/// Start queued uploads as slots free up. Runs for the life of the client.
pub(crate) async fn schedule(shared: Arc<Shared>) {
    loop {
        for (info, disk_path, cancel) in shared.uploads.startable() {
            let shared = shared.clone();
            tokio::spawn(async move {
                let id = info.id;
                let outcome = run(&shared, &info, &disk_path, cancel).await;
                tracing::info!(username = %info.username, file = %info.filename, ?outcome, "upload attempt ended");
                let (message, finished) = match outcome {
                    Some(outcome) => shared.uploads.finish(id, outcome),
                    None => {
                        shared.uploads.set_state(id, UploadState::Cancelled, None);
                        (None, true)
                    }
                };
                if let Some(message) = message
                    && let Ok(Ok(peer)) =
                        timeout(Duration::from_secs(10), connection::connect_peer(&shared, &info.username)).await
                {
                    let _ = peer.send(message.encode()).await;
                }
                if finished && let Some(done) = shared.uploads.snapshot().into_iter().find(|u| u.id == id) {
                    let _ = shared.finished_uploads.send(done);
                }
                shared.uploads.wake.notify_one();
            });
        }
        tokio::select! {
            () = shared.uploads.wake.notified() => {}
            () = sleep(Duration::from_secs(10)) => {}
        }
    }
}

/// Why an upload was refused to someone who shares nothing.
const LEECHER_REASON: &str = "They don't share anything";

/// One attempt at an upload. `None` when it was cancelled.
async fn run(
    shared: &Arc<Shared>,
    info: &UploadInfo,
    disk_path: &Path,
    mut cancel: watch::Receiver<bool>,
) -> Option<Result<u64, Failure>> {
    let work = async {
        if shared.uploads.lock().limits.refuse_leechers
            && let Ok(presence) = connection::presence(shared, &info.username).await
            && presence.exists
            && presence.files == 0
        {
            return Err(Failure::Leecher);
        }
        let peer =
            connection::connect_peer(shared, &info.username).await.map_err(|e| Failure::Unreachable(e.to_string()))?;
        let token = shared.next_token();
        let (answer_tx, answer_rx) = oneshot::channel();
        shared.uploads.lock().responses.insert(token, answer_tx);
        let request = PeerMessage::TransferRequest {
            direction: direction::UPLOAD,
            token,
            filename: info.filename.clone(),
            size: Some(info.size),
        };
        peer.send(request.encode()).await.map_err(|_| Failure::Unreachable("they disconnected".into()))?;
        let answer = timeout(RESPONSE_TIMEOUT, answer_rx).await;
        shared.uploads.lock().responses.remove(&token);
        match answer {
            Ok(Ok((true, _))) => {}
            Ok(Ok((false, reason))) => return Err(Failure::Declined(reason.unwrap_or_else(|| "they declined".into()))),
            _ => return Err(Failure::Unreachable("they didn't answer".into())),
        }

        let (mut stream, buffered) =
            open_file_connection(shared, &info.username).await.map_err(Failure::Unreachable)?;
        stream.write_all(&token.to_le_bytes()).await.map_err(|e| Failure::Broken(e.to_string()))?;
        let offset = read_offset(&mut stream, buffered).await.map_err(Failure::Broken)?;
        send_file(shared, info, disk_path, &mut stream, offset).await.map_err(Failure::Broken)
    };

    tokio::select! {
        result = work => Some(result),
        _ = cancel.wait_for(|c| *c) => None,
    }
}

/// Connect to the downloader for file data: directly, and through the server in case
/// they can't be reached, whichever works first.
async fn open_file_connection(shared: &Arc<Shared>, username: &str) -> Result<(TcpStream, BytesMut), String> {
    let server = shared.server().ok_or("not connected to Soulseek")?;
    let indirect_token = shared.next_token();
    let (pierced_tx, pierced_rx) = oneshot::channel();
    shared.uploads.lock().file_connections.insert(indirect_token, pierced_tx);
    let address = connection::request_address(shared, username);
    let _ = server
        .send(ServerRequest::ConnectToPeer {
            token: indirect_token,
            username: username.to_owned(),
            kind: ConnectionType::File,
        })
        .await;

    let own = shared.own_username.clone();
    let direct = async move {
        let addr: SocketAddr = address.await.map_err(|_| ())?;
        if addr.port() == 0 {
            return Err(());
        }
        let mut stream = TcpStream::connect(addr).await.map_err(|_| ())?;
        let init = PeerInit::PeerInit { username: own, kind: "F".into(), token: 0 };
        stream.write_all(&init.encode()).await.map_err(|_| ())?;
        Ok::<_, ()>((stream, BytesMut::new()))
    };
    let indirect = async move { pierced_rx.await.map_err(|_| ()) };

    let result = timeout(FILE_CONNECT_TIMEOUT, async {
        tokio::pin!(direct, indirect);
        let mut direct_done = false;
        let mut indirect_done = false;
        loop {
            tokio::select! {
                r = &mut direct, if !direct_done => match r {
                    Ok(conn) => return Some(conn),
                    Err(()) => direct_done = true,
                },
                r = &mut indirect, if !indirect_done => match r {
                    Ok(conn) => return Some(conn),
                    Err(()) => indirect_done = true,
                },
            }
            if direct_done && indirect_done {
                return None;
            }
        }
    })
    .await;
    shared.uploads.lock().file_connections.remove(&indirect_token);
    result.ok().flatten().ok_or_else(|| format!("couldn't connect to {username} to send the file"))
}

async fn read_offset(stream: &mut TcpStream, mut buffered: BytesMut) -> Result<u64, String> {
    while buffered.len() < 8 {
        let mut chunk = [0u8; 8];
        match timeout(OFFSET_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(Ok(n)) if n > 0 => buffered.extend_from_slice(&chunk[..n]),
            _ => return Err("they didn't say where to start".into()),
        }
    }
    let mut offset = [0u8; 8];
    offset.copy_from_slice(&buffered[..8]);
    Ok(u64::from_le_bytes(offset))
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "speeds and pacing are approximate"
)]
async fn send_file(
    shared: &Shared,
    info: &UploadInfo,
    disk_path: &Path,
    stream: &mut TcpStream,
    offset: u64,
) -> Result<u64, String> {
    let mut file = File::open(disk_path).await.map_err(|e| format!("couldn't read the file: {e}"))?;
    let size = file.metadata().await.map_err(|e| e.to_string())?.len();
    // An offset past the end (or Soulseek NS's -1) means start again.
    let offset = if offset > size { 0 } else { offset };
    file.seek(std::io::SeekFrom::Start(offset)).await.map_err(|e| e.to_string())?;

    let started = Instant::now();
    let mut sent = offset;
    let mut last_report = Instant::now();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut pace = shared.upload_cap.start();
    loop {
        let n = file.read(&mut buffer).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        timeout(STALL_TIMEOUT, stream.write_all(&buffer[..n]))
            .await
            .map_err(|_| "the transfer stalled".to_owned())?
            .map_err(|_| "they disconnected".to_owned())?;
        sent += n as u64;
        pace.record(n).await;
        if last_report.elapsed() >= PROGRESS_INTERVAL {
            last_report = Instant::now();
            let speed = ((sent - offset) as f64 / started.elapsed().as_secs_f64().max(0.001)) as u64;
            shared.uploads.set_state(info.id, UploadState::Transferring { bytes: sent }, Some(speed));
        }
    }
    stream.flush().await.map_err(|e| e.to_string())?;
    // Timed now: waiting below for the other side to hang up isn't sending.
    let elapsed = started.elapsed().as_secs_f64().max(0.001);

    // The downloader closes the connection once it has everything.
    let mut rest = [0u8; 64];
    let _ = timeout(Duration::from_secs(30), stream.read(&mut rest)).await;

    if let Some(speed) = upload_speed(sent - offset, elapsed) {
        shared.uploads.record_speed(speed);
        if let Some(server) = shared.server() {
            let _ = server.try_send(ServerRequest::SendUploadSpeed { speed });
        }
    }
    Ok(sent)
}

/// The speed to report for an upload that sent `bytes` in `seconds`, if any. The
/// server averages every speed it's sent, and that average goes in our search
/// results, so an upload that resumed at the very end (nothing to send) reports
/// nothing rather than dragging the average to 0, as Nicotine+ does.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "approximate")]
fn upload_speed(bytes: u64, seconds: f64) -> Option<u32> {
    let speed = (bytes as f64 / seconds.max(0.001)) as u32;
    (speed > 0).then_some(speed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::split_code;
    use crate::peer::SharedFile;
    use crate::sharing::IndexedFile;
    use tokio::sync::mpsc;

    const TWOISM: &str = r"Music\Boards of Canada\Twoism\01 Sixtyniner.flac";
    const GEOGADDI: &str = r"Music\Boards of Canada\Geogaddi\03 Music Is Math.flac";

    fn index() -> Arc<ShareIndex> {
        let entry = |path: &str| IndexedFile {
            file: SharedFile {
                path: path.into(),
                size: 10,
                extension: "flac".into(),
                bitrate_kbps: None,
                duration_secs: None,
                vbr: false,
                sample_rate: None,
                bit_depth: None,
            },
            disk_path: PathBuf::from("/music").join(path.replace('\\', "/")),
        };
        Arc::new(ShareIndex::new(vec![entry(TWOISM), entry(GEOGADDI)]))
    }

    fn waiting(username: &str, filename: &str, queued_at: u64) -> WaitingUpload {
        WaitingUpload { username: username.into(), filename: filename.into(), queued_at }
    }

    fn replies(rx: &mut mpsc::Receiver<BytesMut>) -> Vec<PeerMessage> {
        let mut out = Vec::new();
        while let Ok(frame) = rx.try_recv() {
            let (message_code, body) = split_code(&frame[4..]).unwrap();
            out.push(PeerMessage::decode(message_code, body).unwrap().unwrap());
        }
        out
    }

    #[test]
    fn a_saved_queue_waits_for_the_index_then_comes_back_in_order() {
        let uploads = Uploads::default();
        uploads.restore(vec![
            waiting("kim", GEOGADDI, 200),
            waiting("ana", TWOISM, 100),
            waiting("ana", r"Music\gone.flac", 150),
        ]);
        // Nothing to check them against yet: kept, and still counted as waiting.
        assert!(uploads.snapshot().is_empty());
        assert_eq!(uploads.waiting().len(), 3);

        uploads.set_index(index());
        let queued: Vec<_> = uploads.snapshot().into_iter().map(|u| (u.username, u.queued_at)).collect();
        assert_eq!(
            queued,
            vec![("ana".to_owned(), 100), ("kim".to_owned(), 200)],
            "files no longer shared are dropped"
        );
        assert_eq!(uploads.place("ana", TWOISM), Some(1));
        assert_eq!(uploads.place("kim", GEOGADDI), Some(2));
    }

    #[test]
    fn running_and_queued_uploads_are_both_saved() {
        let uploads = Uploads::default();
        uploads.set_index(index());
        assert!(uploads.enqueue("ana", TWOISM).is_none());
        assert!(uploads.enqueue("kim", GEOGADDI).is_none());
        let started = uploads.startable();
        assert_eq!(started.len(), 2);
        let saved: Vec<_> = uploads.waiting().into_iter().map(|w| w.username).collect();
        assert_eq!(saved, vec!["ana", "kim"]);
        uploads.set_state(started[0].0.id, UploadState::Completed { bytes: 10 }, None);
        assert_eq!(uploads.waiting().len(), 1, "finished ones aren't saved");
    }

    #[tokio::test]
    async fn asking_for_a_place_we_forgot_queues_it_again() {
        let shared = Shared::new("me".into(), 8, 1);
        shared.uploads.set_index(index());
        let (tx, mut rx) = mpsc::channel(8);

        let ask = PeerMessage::PlaceInQueueRequest { filename: TWOISM.into() };
        assert!(on_peer_message(&shared, "ana", &ask, &tx));
        assert_eq!(replies(&mut rx), vec![PeerMessage::PlaceInQueueResponse { filename: TWOISM.into(), place: 1 }]);
        assert_eq!(shared.uploads.snapshot().len(), 1);

        // Asking again doesn't queue it twice.
        assert!(on_peer_message(&shared, "ana", &ask, &tx));
        assert_eq!(replies(&mut rx), vec![PeerMessage::PlaceInQueueResponse { filename: TWOISM.into(), place: 1 }]);
        assert_eq!(shared.uploads.snapshot().len(), 1);

        // A file we don't share is refused, so they stop waiting for it.
        let missing = PeerMessage::PlaceInQueueRequest { filename: r"Music\gone.flac".into() };
        assert!(on_peer_message(&shared, "ana", &missing, &tx));
        assert_eq!(
            replies(&mut rx),
            vec![PeerMessage::UploadDenied { filename: r"Music\gone.flac".into(), reason: "File not shared.".into() }]
        );
    }

    #[test]
    fn one_person_queueing_an_album_leaves_slots_free_for_others() {
        let uploads = Uploads::default();
        uploads.set_index(index());
        uploads.set_limits(UploadLimits { slots: 2, ..UploadLimits::default() });
        assert_eq!(uploads.availability(), (true, 0));
        uploads.enqueue("ana", TWOISM);
        uploads.enqueue("ana", GEOGADDI);
        assert_eq!(uploads.startable().len(), 1, "one upload per person");
        assert_eq!(uploads.availability(), (true, 1), "ana's second file waits for ana, not for a slot");

        // Someone else due next takes the last slot: a newcomer would wait.
        uploads.enqueue("kim", TWOISM);
        assert_eq!(uploads.availability(), (false, 2));
        assert_eq!(uploads.startable().len(), 1);
        assert_eq!(uploads.availability(), (false, 1), "both slots are busy");
    }

    #[test]
    fn an_unreachable_downloader_is_tried_again_later_then_given_up_on() {
        let uploads = Uploads::default();
        uploads.set_index(index());
        uploads.enqueue("ana", TWOISM);
        let unreachable = || Err(Failure::Unreachable("couldn't connect".into()));
        for _ in 1..MAX_ATTEMPTS {
            let id = uploads.startable()[0].0.id;
            assert_eq!(uploads.finish(id, unreachable()), (None, false));
            assert_eq!(uploads.snapshot()[0].state, UploadState::Queued);
            assert!(uploads.startable().is_empty(), "not again straight away");
            assert_eq!(uploads.availability(), (true, 1), "a retry waiting its turn doesn't block a slot");
            uploads.lock().entries[0].retry_at = Some(Instant::now());
        }
        let id = uploads.startable()[0].0.id;
        assert_eq!(
            uploads.finish(id, unreachable()),
            (Some(PeerMessage::UploadFailed { filename: TWOISM.into() }), true)
        );
        assert!(matches!(uploads.snapshot()[0].state, UploadState::Failed { .. }));
    }

    #[test]
    fn declines_get_no_reply_and_broken_transfers_are_reported() {
        let uploads = Uploads::default();
        uploads.set_index(index());
        uploads.enqueue("ana", TWOISM);
        uploads.enqueue("kim", GEOGADDI);
        let started = uploads.startable();
        let declined = uploads.finish(started[0].0.id, Err(Failure::Declined("Cancelled".into())));
        assert_eq!(declined, (None, true));
        let broken = uploads.finish(started[1].0.id, Err(Failure::Broken("they disconnected".into())));
        assert_eq!(broken, (Some(PeerMessage::UploadFailed { filename: GEOGADDI.into() }), true));
        uploads.enqueue("ana", GEOGADDI);
        let id = uploads.startable()[0].0.id;
        assert_eq!(uploads.finish(id, Ok(10)), (None, true));
        assert_eq!(uploads.snapshot()[2].state, UploadState::Completed { bytes: 10 });
    }

    #[test]
    fn uploads_with_nothing_sent_report_no_speed() {
        assert_eq!(upload_speed(0, 2.0), None);
        assert_eq!(upload_speed(4_000_000, 2.0), Some(2_000_000));
    }

    #[test]
    fn our_profile_shows_the_real_slot_count() {
        let shared = Shared::new("me".into(), 8, 1);
        shared.uploads.set_limits(UploadLimits { slots: 4, ..UploadLimits::default() });
        assert_eq!(shared.profile().total_uploads, 4);
    }
}
