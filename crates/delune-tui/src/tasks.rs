//! Work done in the background. Results come back to the event loop as messages;
//! nothing here touches the terminal.

use std::sync::Arc;
use std::time::Duration;

use delune_core::api::{
    AlbumInfo, ArtistInfo, Candidate, DownloadJob, Health, Hunt, HuntBatch, ImportResult, LibraryMatch, LibraryState,
    Me, MusicRequest, MusicSearch, NavidromePlaylist, PlaylistAlbums, ReviewReport, SearchEvent, SoulseekStatus,
    WishlistItem,
};
use futures_util::StreamExt;
use reqwest::{Client, Method};
use tokio::sync::{Notify, Semaphore, mpsc};

use crate::api::{self, Failure, Outcome};
use crate::app::{Action, Message};
use crate::sse;

pub type Sender = mpsc::UnboundedSender<Message>;

/// What a check says: its error whenever it left one, even on a connected service;
/// otherwise the state line, an error unless it's connected.
pub fn checked_notice(checked: &delune_core::api::Integration) -> Result<String, String> {
    if let Some(error) = &checked.last_error {
        return Err(format!("{}: {error}", checked.name));
    }
    let line = crate::app::integration_line(checked);
    if checked.state == delune_core::api::IntegrationState::Connected {
        Ok(format!("{}: {line}", checked.name))
    } else {
        Err(format!("{}: {line}", checked.name))
    }
}

/// Shared by every background task.
#[derive(Clone)]
pub struct Context {
    pub http: Client,
    pub base: String,
    pub tx: Sender,
    /// Wakes the download-list refresher.
    pub jobs_changed: Arc<Notify>,
    /// Keeps library lookups from swamping Navidrome.
    lookups: Arc<Semaphore>,
    /// Covers get their own turns, so they don't wait behind library lookups.
    pictures: Arc<Semaphore>,
}

impl Context {
    #[must_use]
    pub fn new(http: Client, base: String, tx: Sender) -> Self {
        Self {
            http,
            base,
            tx,
            jobs_changed: Arc::new(Notify::new()),
            lookups: Arc::new(Semaphore::new(4)),
            pictures: Arc::new(Semaphore::new(3)),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Pass a result on, noticing when the session has ended.
    fn settle<T>(&self, result: Outcome<T>) -> Result<T, String> {
        result.map_err(|Failure { message, signed_out }| {
            if signed_out {
                let _ = self.tx.send(Message::SignedOut);
            }
            message
        })
    }
}

fn download_body(candidate: &Candidate) -> serde_json::Value {
    serde_json::json!({
        "username": candidate.username,
        "folder": candidate.folder,
        "title": candidate.title,
        "parent": candidate.parent,
        "files": candidate.files.iter().map(|f| serde_json::json!({ "path": f.path, "size": f.size })).collect::<Vec<_>>(),
    })
}

/// Carry out an action; the result arrives as a message.
#[allow(clippy::too_many_lines, reason = "one arm per action, each a single request")]
pub fn perform(action: Action, cx: &Context) {
    if matches!(action, Action::Cover { .. } | Action::Picture { .. }) {
        tokio::spawn(fetch_picture(action, cx.clone()));
        return;
    }
    let cx = cx.clone();
    tokio::spawn(async move {
        let downloads = cx.url("/api/v1/downloads");
        let notice = match action {
            Action::Download(candidate) => {
                let body = download_body(&candidate);
                api::send(&cx.http, Method::POST, &downloads, Some(&body))
                    .await
                    .map(|()| format!("Downloading “{}”. Press 2 to watch it.", candidate.title))
            }
            Action::Request(candidate) => {
                let artist = crate::matching::artist_from_folder(candidate.parent.as_deref());
                let query =
                    artist.as_deref().map_or_else(|| candidate.title.clone(), |a| format!("{a} {}", candidate.title));
                let body = serde_json::json!({
                    "title": candidate.title,
                    "artist": artist,
                    "query": query,
                    "download": download_body(&candidate),
                    "quality_label": candidate.quality_label,
                });
                api::send(&cx.http, Method::POST, &cx.url("/api/v1/requests"), Some(&body))
                    .await
                    .map(|()| format!("Asked for “{}”. You'll hear when an admin decides.", candidate.title))
            }
            Action::Stop(id) => api::send(&cx.http, Method::POST, &format!("{downloads}/{id}/stop"), None)
                .await
                .map(|()| "Stopped.".into()),
            Action::Resume(id) => api::send(&cx.http, Method::POST, &format!("{downloads}/{id}/resume"), None)
                .await
                .map(|()| "Resuming.".into()),
            Action::Prioritise(id) => api::send(&cx.http, Method::POST, &format!("{downloads}/{id}/prioritise"), None)
                .await
                .map(|()| "Moved to the front of the line.".into()),
            Action::Remove(id) => api::send(&cx.http, Method::DELETE, &format!("{downloads}/{id}"), None)
                .await
                .map(|()| "Removed.".into()),
            Action::Import(id) => {
                api::call::<ImportResult>(&cx.http, Method::POST, &format!("{downloads}/{id}/import"), None).await.map(
                    |r| {
                        let scan = if r.scan_started { " Navidrome is picking it up." } else { "" };
                        format!("Imported {} files into {}.{scan}", r.imported, r.folder)
                    },
                )
            }
            Action::LoadReport(id) => {
                let report = api::get::<ReviewReport>(&cx.http, &format!("{downloads}/{id}/review")).await;
                let report = cx.settle(report);
                let _ = cx.tx.send(Message::Report(id, report));
                return;
            }
            Action::Catalog(query) => {
                let url = api::url_with(&cx.base, "/api/v1/music/search", &[("q", &query)]);
                let found = cx.settle(api::get::<MusicSearch>(&cx.http, &url).await);
                let _ = cx.tx.send(Message::Catalog(query, found));
                return;
            }
            Action::Library { key, artist, album, context } => {
                let Ok(_permit) = cx.lookups.acquire().await else { return };
                let mut params = vec![("album", album.as_str()), ("context", context.as_str())];
                if let Some(artist) = &artist {
                    params.push(("artist", artist.as_str()));
                }
                let url = api::url_with(&cx.base, "/api/v1/library/album", &params);
                let found = cx.settle(api::get::<LibraryMatch>(&cx.http, &url).await).unwrap_or(LibraryMatch {
                    state: LibraryState::Unknown,
                    album: None,
                    artist: None,
                    year: None,
                    tracks: Vec::new(),
                    quality_label: None,
                    quality: None,
                    navidrome_link: None,
                });
                let _ = cx.tx.send(Message::Library(key, found));
                return;
            }
            Action::Artist(name) => {
                let url = api::url_with(&cx.base, "/api/v1/music/artist", &[("name", &name)]);
                let found = cx.settle(api::get::<ArtistInfo>(&cx.http, &url).await);
                let _ = cx.tx.send(Message::Artist(name, found));
                return;
            }
            Action::Album { key, artist, title } => {
                let mut params = vec![("album", title.as_str())];
                if let Some(artist) = &artist {
                    params.push(("artist", artist.as_str()));
                }
                let url = api::url_with(&cx.base, "/api/v1/music/album", &params);
                let found = cx.settle(api::get::<AlbumInfo>(&cx.http, &url).await);
                let _ = cx.tx.send(Message::Album(key, found));
                return;
            }
            Action::Hunt(request) => {
                let body = serde_json::to_value(&*request).unwrap_or_default();
                api::call::<Hunt>(&cx.http, Method::POST, &cx.url("/api/v1/hunts"), Some(&body))
                    .await
                    .map(|h| format!("Getting the best copy of “{}”. Press 2 to watch it.", h.album))
            }
            Action::Hunts(requests) => {
                // The server takes up to 200 at a time.
                let mut total = HuntBatch { started: 0, already: 0, in_library: 0 };
                let mut result = Ok(());
                for chunk in requests.chunks(200) {
                    let body = serde_json::to_value(chunk).unwrap_or_default();
                    match api::call::<HuntBatch>(&cx.http, Method::POST, &cx.url("/api/v1/hunts/batch"), Some(&body))
                        .await
                    {
                        Ok(batch) => {
                            total.started += batch.started;
                            total.already += batch.already;
                            total.in_library += batch.in_library;
                        }
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    }
                }
                result.map(|()| batch_notice(&total))
            }
            Action::PickCopy { hunt, candidate } => {
                let body = serde_json::json!({ "candidate_id": candidate });
                api::call::<Hunt>(&cx.http, Method::POST, &cx.url(&format!("/api/v1/hunts/{hunt}/pick")), Some(&body))
                    .await
                    .map(|_| "Downloading that copy.".into())
            }
            Action::RetryHunt(id) => {
                api::call::<Hunt>(&cx.http, Method::POST, &cx.url(&format!("/api/v1/hunts/{id}/retry")), None)
                    .await
                    .map(|_| "Searching again.".into())
            }
            Action::StopHunt(id) => api::send(&cx.http, Method::DELETE, &cx.url(&format!("/api/v1/hunts/{id}")), None)
                .await
                .map(|()| "Stopped.".into()),
            Action::NavidromePlaylist(url) => {
                let body = serde_json::json!({ "url": url });
                api::call::<NavidromePlaylist>(
                    &cx.http,
                    Method::POST,
                    &cx.url("/api/v1/playlists/navidrome"),
                    Some(&body),
                )
                .await
                .map(|made| playlist_notice(&made))
            }
            Action::PlaylistAlbums(url) => {
                let address = api::url_with(&cx.base, "/api/v1/playlists/albums", &[("url", &url)]);
                let found = cx.settle(api::get::<PlaylistAlbums>(&cx.http, &address).await);
                let _ = cx.tx.send(Message::Playlist(url, found));
                return;
            }
            Action::RemoveWish(id) => {
                api::send(&cx.http, Method::DELETE, &cx.url(&format!("/api/v1/wishlist/{id}")), None)
                    .await
                    .map(|()| "Taken off the wishlist.".into())
            }
            Action::Decide { id, approve } => {
                let body = serde_json::json!({ "approve": approve, "reason": null });
                api::send(&cx.http, Method::POST, &cx.url(&format!("/api/v1/requests/{id}/decision")), Some(&body))
                    .await
                    .map(|()| if approve { "Approved.".into() } else { "Declined.".into() })
            }
            Action::CheckIntegration(provider) => {
                let path = format!("/api/v1/integrations/{}/check", provider_slug(provider));
                let checked =
                    api::call::<delune_core::api::Integration>(&cx.http, Method::POST, &cx.url(&path), None).await;
                if let Ok(checked) = &checked
                    && let Ok(all) =
                        api::get::<Vec<delune_core::api::Integration>>(&cx.http, &cx.url("/api/v1/integrations")).await
                {
                    let _ = cx.tx.send(Message::Integrations(all));
                    let _ = cx.tx.send(Message::Notice(checked_notice(checked)));
                    return;
                }
                checked.map(|c| format!("{} checked.", c.name))
            }
            Action::SwitchIntegration(provider, enabled) => {
                let path = format!("/api/v1/integrations/{}", provider_slug(provider));
                let body = serde_json::json!({ "enabled": enabled });
                let changed =
                    api::call::<delune_core::api::Integration>(&cx.http, Method::PUT, &cx.url(&path), Some(&body))
                        .await;
                if changed.is_ok()
                    && let Ok(all) =
                        api::get::<Vec<delune_core::api::Integration>>(&cx.http, &cx.url("/api/v1/integrations")).await
                {
                    let _ = cx.tx.send(Message::Integrations(all));
                }
                changed.map(|c| switched_notice(&c))
            }
            Action::RemoveRequest(id) => {
                api::send(&cx.http, Method::DELETE, &cx.url(&format!("/api/v1/requests/{id}")), None)
                    .await
                    .map(|()| "Withdrawn.".into())
            }
            Action::Cover { .. } | Action::Picture { .. } | Action::None | Action::StartSearch(_) => return,
        };
        let notice = cx.settle(notice);
        let _ = cx.tx.send(Message::Notice(notice));
        // Show the change straight away.
        cx.jobs_changed.notify_one();
    });
}

/// A cover (looked up by album) or a picture (by address), sent back decoded.
async fn fetch_picture(action: Action, cx: Context) {
    let Ok(_permit) = cx.pictures.acquire().await else { return };
    let (key, image) = match action {
        Action::Cover { key, artist, album } => {
            let mut params = vec![("album", album.as_str())];
            if let Some(artist) = &artist {
                params.push(("artist", artist.as_str()));
            }
            let url = api::url_with(&cx.base, "/api/v1/artwork", &params);
            let found = api::get::<serde_json::Value>(&cx.http, &url).await.ok();
            let thumb = found
                .as_ref()
                .and_then(|a| a.get("thumb").or_else(|| a.get("cover")))
                .and_then(|t| t.as_str())
                .map(str::to_owned);
            let image = match thumb {
                Some(path) => picture(&cx, &path).await,
                None => None,
            };
            (key, image)
        }
        Action::Picture { key, url } => {
            let image = picture(&cx, &url).await;
            (key, image)
        }
        _ => return,
    };
    let _ = cx.tx.send(Message::Picture(key, image));
}

/// Fetch and decode a picture; `path` may be relative to the server.
async fn picture(cx: &Context, path: &str) -> Option<image::DynamicImage> {
    // Only from delune itself: the client sends the session token with every request,
    // and that must never reach another host.
    let url = if path.starts_with('/') && !path.starts_with("//") {
        cx.url(path)
    } else if path.starts_with(&format!("{}/", cx.base)) {
        path.to_owned()
    } else {
        return None;
    };
    let bytes = api::bytes(&cx.http, &url, 4 << 20).await.ok()?;
    tokio::task::spawn_blocking(move || {
        let image = image::load_from_memory(&bytes).ok()?;
        // Plenty for a few terminal rows, and much less to scale and send each time.
        Some(if image.width().max(image.height()) > 480 { image.thumbnail(480, 480) } else { image })
    })
    .await
    .ok()
    .flatten()
}

/// Start everything that keeps the screens current.
pub fn start(cx: &Context) {
    tokio::spawn(poll_status(cx.clone()));
    tokio::spawn(refresh_jobs(cx.clone()));
    tokio::spawn(listen(cx.clone()));
    tokio::spawn(fetch_me(cx.clone()));
}

async fn fetch_me(cx: Context) {
    if let Ok(me) = cx.settle(api::get::<Option<Me>>(&cx.http, &cx.url("/api/v1/session")).await) {
        let _ = cx.tx.send(Message::Me(me));
    }
}

/// Refetch the download list and best copies when told to, and every few seconds regardless.
async fn refresh_jobs(cx: Context) {
    let url = cx.url("/api/v1/downloads");
    let hunts = cx.url("/api/v1/hunts");
    let wishlist = cx.url("/api/v1/wishlist");
    let requests = cx.url("/api/v1/requests");
    let integrations = cx.url("/api/v1/integrations");
    loop {
        if let Ok(jobs) = cx.settle(api::get::<Vec<DownloadJob>>(&cx.http, &url).await)
            && cx.tx.send(Message::Jobs(jobs)).is_err()
        {
            return;
        }
        if let Ok(found) = cx.settle(api::get::<Vec<Hunt>>(&cx.http, &hunts).await)
            && cx.tx.send(Message::Hunts(found)).is_err()
        {
            return;
        }
        // Not everyone may see these; a refusal just leaves the screen empty.
        if let Ok(found) = api::get::<Vec<WishlistItem>>(&cx.http, &wishlist).await
            && cx.tx.send(Message::Wishlist(found)).is_err()
        {
            return;
        }
        if let Ok(found) = api::get::<Vec<MusicRequest>>(&cx.http, &requests).await
            && cx.tx.send(Message::Requests(found)).is_err()
        {
            return;
        }
        if let Ok(found) = api::get::<Vec<delune_core::api::Integration>>(&cx.http, &integrations).await
            && cx.tx.send(Message::Integrations(found)).is_err()
        {
            return;
        }
        if cx.tx.is_closed() {
            return;
        }
        // Progress events can come many times a second; one refresh per half second is plenty.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), cx.jobs_changed.notified()).await;
    }
}

/// Follow the server's change feed, refreshing whatever changed.
async fn listen(cx: Context) {
    let url = cx.url("/api/v1/events");
    loop {
        if cx.tx.is_closed() {
            return;
        }
        if let Ok(response) = cx.http.get(&url).header("accept", "text/event-stream").send().await
            && response.status().is_success()
        {
            let mut parser = sse::SseParser::default();
            let mut body = response.bytes_stream();
            while let Some(Ok(chunk)) = body.next().await {
                for topic in parser.push(&chunk) {
                    match topic.as_str() {
                        "downloads" | "progress" | "hunts" | "wishlist" | "requests" => cx.jobs_changed.notify_one(),
                        "session" | "people" => {
                            tokio::spawn(fetch_me(cx.clone()));
                        }
                        "all" => {
                            cx.jobs_changed.notify_one();
                            tokio::spawn(fetch_me(cx.clone()));
                        }
                        _ => {}
                    }
                }
            }
            // Reconnected: catch up on anything missed.
            cx.jobs_changed.notify_one();
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn poll_status(cx: Context) {
    loop {
        let result = async {
            let health: Health = cx.http.get(cx.url("/api/v1/health")).send().await?.error_for_status()?.json().await?;
            let soulseek: Option<SoulseekStatus> =
                cx.http.get(cx.url("/api/v1/soulseek")).send().await?.json().await.ok();
            Ok::<_, reqwest::Error>((health, soulseek))
        }
        .await
        .map_err(|e| if e.is_connect() { "can't reach the server".to_owned() } else { e.to_string() });
        if cx.tx.send(Message::Status(result)).is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
}

/// Stream a Soulseek search into the app.
pub async fn stream_search(cx: Context, query: String) {
    let url = api::url_with(&cx.base, "/api/v1/search", &[("q", &query)]);
    let response = match cx.http.get(url).header("accept", "text/event-stream").send().await {
        Ok(r) => r,
        Err(e) => {
            let _ = cx.tx.send(Message::SearchError(format!("Can't reach the server: {e}")));
            return;
        }
    };
    if !response.status().is_success() {
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            let _ = cx.tx.send(Message::SignedOut);
        }
        let message = response
            .json::<delune_core::api::ApiError>()
            .await
            .map_or_else(|_| format!("Search failed ({status})."), |e| e.message);
        let _ = cx.tx.send(Message::SearchError(message));
        return;
    }

    let mut parser = sse::SseParser::default();
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        let Ok(chunk) = chunk else {
            let _ = cx.tx.send(Message::SearchError("The connection to the server dropped.".into()));
            return;
        };
        for data in parser.push(&chunk) {
            if let Ok(event) = serde_json::from_str::<SearchEvent>(&data)
                && cx.tx.send(Message::Search(event)).is_err()
            {
                return;
            }
        }
    }
}

/// What a playlist's "get all" did, as short as it goes.
#[must_use]
pub fn batch_notice(batch: &HuntBatch) -> String {
    let going = batch.started + batch.already;
    match (going, batch.in_library) {
        (0, _) => "All in library.".to_owned(),
        (n, 0) => format!("Getting {n}. Press 2 to watch."),
        (n, had) => format!("Getting {n}, {had} in library. Press 2 to watch."),
    }
}

/// What making a Navidrome playlist did: only what's missing needs saying.
#[must_use]
pub fn playlist_notice(made: &NavidromePlaylist) -> String {
    match made.missing {
        0 => "Playlist made.".to_owned(),
        n => format!("Playlist made, {n} missing."),
    }
}

/// The service's name in addresses: `deezer`, `youtube-music`.
fn provider_slug(provider: delune_core::Provider) -> String {
    serde_json::to_value(provider).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

/// What switching an integration on or off says.
#[must_use]
pub fn switched_notice(i: &delune_core::api::Integration) -> String {
    match (i.enabled, i.in_use) {
        (false, _) => format!("{} is off. Hunts won't use it.", i.name),
        (true, true) => format!("{} is on. Hunts try it after Soulseek.", i.name),
        (true, false) => format!("{} is on, but hunts won't use it until it's connected.", i.name),
    }
}
