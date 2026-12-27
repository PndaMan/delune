//! The wishlist: searches that keep running until something good turns up.
//!
//! Soulseek gives every client a wishlist allowance separate from normal searches:
//! one saved search per interval (the server says how long, usually twelve
//! minutes). delune works through the list oldest-first, one item per interval,
//! keeps the best copy each search finds, and, when the item asks for it, starts a
//! download of that copy for review. Nothing skips review, and albums already
//! complete in the library aren't downloaded again.
//!
//! Items live in `<data dir>/wishlist.json`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, Candidate, DownloadJob, DownloadJobRequest, JobStatus, LibraryState, QualityTier, RequestedFile,
    WishlistItem, WishlistRequest, WishlistUpdate,
};
use delune_soulseek::SessionState;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

pub(crate) const MAX_ITEMS: usize = 500;
const FIRST_RUN_AFTER: Duration = Duration::from_secs(45);

#[derive(Debug, Default)]
pub struct Wishlist {
    store: Option<Arc<Database>>,
    items: Mutex<Vec<WishlistItem>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Wishlist {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let items = db.load("wishlist").unwrap_or_default();
        Self { store: Some(db.clone()), items: Mutex::new(items) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<WishlistItem>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, items: &[WishlistItem]) {
        if let Some(db) = &self.store {
            db.save("wishlist", items);
        }
    }

    /// The item to search for next: active, not yet downloaded, searched longest ago.
    fn next(&self) -> Option<WishlistItem> {
        self.lock()
            .iter()
            .filter(|i| !i.paused && i.download_id.is_none())
            .min_by_key(|i| i.last_searched.unwrap_or(0))
            .cloned()
    }

    /// Everything on the list right now.
    pub(crate) fn snapshot(&self) -> Vec<WishlistItem> {
        self.lock().clone()
    }

    /// Change the list directly, saving afterwards.
    pub(crate) fn with_items<R>(&self, change: impl FnOnce(&mut Vec<WishlistItem>) -> R) -> R {
        let mut items = self.lock();
        let result = change(&mut items);
        self.save(&items);
        result
    }

    /// Ids of the items that started download `job_id`.
    pub(crate) fn started(&self, job_id: &str) -> Vec<String> {
        self.lock().iter().filter(|i| i.download_id.as_deref() == Some(job_id)).map(|i| i.id.clone()).collect()
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut WishlistItem)) {
        let mut items = self.lock();
        if let Some(item) = items.iter_mut().find(|i| i.id == id) {
            change(item);
        }
        self.save(&items);
    }
}

/// The shared file that is this song, if the folder has it. An exact title wins; a
/// remix or live take of it doesn't count.
fn track_file<'a>(candidate: &'a Candidate, title: &str) -> Option<&'a delune_core::api::CandidateFile> {
    use delune_library::merge::{file_title, same_song, title_key};
    let wanted = title_key(title);
    if wanted.len() < 2 {
        return None;
    }
    let audio: Vec<(&delune_core::api::CandidateFile, String)> =
        candidate.files.iter().filter(|f| f.audio).map(|f| (f, title_key(&file_title(&f.name)))).collect();
    audio
        .iter()
        .find(|(_, key)| *key == wanted)
        .or_else(|| audio.iter().find(|(_, key)| same_song(key, &wanted)))
        .map(|(f, _)| *f)
}

/// How many tracks the release has, from its tracklist on Deezer, when it can be found.
pub(crate) async fn release_tracks(app: &AppState, artist: Option<&str>, album: &str) -> Option<u32> {
    let artist = artist.map(str::trim).filter(|a| !a.is_empty());
    let album = album.trim();
    if album.is_empty() {
        return None;
    }
    let (_, _, tracks) = crate::music::find_album(app, artist, album).await?;
    u32::try_from(tracks.len()).ok().filter(|&n| n > 0)
}

/// The release an album item is for, when it was added as one (artist and album kept
/// apart from the query): its track count, so completeness is judged by the tracklist
/// instead of the search's median. Songs and plain searches have none.
async fn item_release_tracks(app: &AppState, item: &WishlistItem) -> Option<u32> {
    if item.track.is_some() {
        return None;
    }
    release_tracks(app, item.artist.as_deref(), item.album.as_deref()?).await
}

/// The best copy among `candidates` that `item` would accept. Albums are judged
/// complete against `release_tracks` when the release is known, else the median.
fn best_match(
    item: &WishlistItem,
    mut candidates: Vec<Candidate>,
    release_tracks: Option<u32>,
) -> (u32, Option<Candidate>) {
    candidates.retain(|c| c.audio_files > 0 && item.min_quality.accepts(QualityTier::of(c.quality)));
    if let Some(title) = &item.track {
        // Only the one song is downloaded, so how complete its folder is doesn't matter.
        candidates.retain(|c| track_file(c, title).is_some());
        candidates.sort_by(Candidate::compare);
    } else {
        // Full albums first, then the highest quality.
        Candidate::rank_for(&mut candidates, release_tracks);
    }
    (u32::try_from(candidates.len()).unwrap_or(u32::MAX), candidates.into_iter().next())
}

/// Whether the library already has what `item` wants, so `best` would be a second
/// copy: the whole album; the one song; or, for an upgrade (which is by definition in
/// the library already), a copy at the quality it asked for, got another way meanwhile.
fn already_have(item: &WishlistItem, owned: &delune_core::api::LibraryMatch, best: &Candidate) -> bool {
    use delune_library::merge::{same_song, title_key};
    if owned.state != LibraryState::InLibrary {
        return false;
    }
    let upgrade = item.playlist.as_deref() == Some(crate::automation::UPGRADE_SOURCE);
    let good_enough = item.min_quality.accepts(QualityTier::of(owned.quality));
    match &item.track {
        Some(title) => {
            let wanted = title_key(title);
            good_enough
                && wanted.len() >= 2
                && owned.tracks.iter().map(|t| title_key(&t.title)).any(|key| key == wanted || same_song(&key, &wanted))
        }
        None => {
            (!upgrade || good_enough) && owned.tracks.len() >= usize::try_from(best.audio_files).unwrap_or(usize::MAX)
        }
    }
}

/// Work through the wishlist for as long as the server runs. Call once at startup.
pub fn start(app: &AppState) {
    let Some(client) = app.soulseek.clone() else { return };
    // Newly imported playlist items get a first, normal search soon, paced by the
    // search limiter, instead of waiting a wishlist interval each.
    {
        let (app, client) = (app.clone(), client.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(15)).await;
                let online = matches!(*client.state().borrow(), SessionState::Online { .. });
                let fresh = app
                    .wishlist
                    .lock()
                    .iter()
                    .find(|i| i.playlist.is_some() && i.last_searched.is_none() && !i.paused)
                    .cloned();
                if online && let Some(item) = fresh {
                    match client.search(&item.query).await {
                        Ok(search) => finish_run(&app, item, search).await,
                        Err(error) => tracing::debug!(%error, "playlist search didn't start"),
                    }
                }
            }
        });
    }
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_RUN_AFTER).await;
        loop {
            let online = matches!(*client.state().borrow(), SessionState::Online { .. });
            // Album hunts waiting for a copy share the wishlist's one search per
            // interval with wishlist items: whichever was searched longest ago goes.
            let item = app.wishlist.next();
            let hunt = app.hunts.next_watch();
            let hunt_first = match (&item, &hunt) {
                (Some(item), Some((_, searched))) => *searched < item.last_searched.unwrap_or(0),
                (None, Some(_)) => true,
                _ => false,
            };
            if online {
                if hunt_first && let Some((id, _)) = hunt {
                    crate::hunts::watch_once(&app, &id).await;
                } else if let Some(item) = item {
                    run_one(&app, &client, item).await;
                }
            }
            tokio::time::sleep(client.wishlist_interval()).await;
        }
    });
}

async fn run_one(app: &AppState, client: &delune_soulseek::Client, item: WishlistItem) {
    match client.wishlist_search(&item.query) {
        Ok(search) => finish_run(app, item, search).await,
        Err(error) => tracing::debug!(%error, query = %item.query, "wishlist search didn't start"),
    }
}

async fn finish_run(app: &AppState, item: WishlistItem, mut search: delune_soulseek::Search) {
    let mut candidates = Vec::new();
    while let Some(response) = search.next().await {
        candidates.extend(crate::search::candidates(&response));
    }
    let release = if candidates.is_empty() { None } else { item_release_tracks(app, &item).await };
    let (matches, best) = best_match(&item, candidates, release);
    tracing::info!(query = %item.query, matches, "wishlist searched");

    let mut download_id = None;
    if item.auto_download
        && let Some(best) = &best
    {
        let owned = crate::library::lookup(app, best.parent.as_deref(), &best.title, Some(&item.query)).await;
        if already_have(&item, &owned, best) {
            tracing::info!(query = %item.query, "already in the library; not downloading again");
        } else {
            let request = DownloadJobRequest {
                username: best.username.clone(),
                folder: best.folder.clone(),
                title: best.title.clone(),
                parent: best.parent.clone(),
                // A single song downloads just that file, with any artwork beside it.
                files: best
                    .files
                    .iter()
                    .filter(|f| match &item.track {
                        Some(title) => track_file(best, title).is_some_and(|t| t.path == f.path) || is_image(&f.name),
                        None => true,
                    })
                    .map(|f| RequestedFile { path: f.path.clone(), size: f.size })
                    .collect(),
                target_album: None,
            };
            // Over their quota: leave it on the wishlist and try again next time round.
            if let Some(message) = crate::quotas::refusal(app, &item.added_by, true) {
                tracing::info!(query = %item.query, owner = %item.added_by, %message, "wishlist download waits for quota");
            } else {
                match crate::downloads::begin(app, request, &item.added_by) {
                    Ok(job) => download_id = Some(job.id),
                    Err((_, _, message)) => {
                        tracing::warn!(query = %item.query, %message, "wishlist download didn't start");
                    }
                }
            }
        }
    }

    app.wishlist.update(&item.id, |i| {
        i.last_searched = Some(now());
        i.last_matches = matches;
        if best.is_some() {
            i.best = best;
        }
        if download_id.is_some() {
            i.download_id = download_id;
        }
    });
    crate::events::changed(app, crate::events::Topic::Wishlist);
}

/// A download changed. One that failed or was removed frees its wishlist items to be
/// searched for again at their next turn, rather than waiting on it forever.
pub fn job_changed(app: &AppState, job: &DownloadJob) {
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
        return;
    }
    let mut freed = false;
    app.wishlist.with_items(|items| {
        for item in items.iter_mut().filter(|i| i.download_id.as_deref() == Some(&job.id)) {
            item.download_id = None;
            item.last_searched = Some(now());
            freed = true;
        }
    });
    if freed {
        crate::events::changed(app, crate::events::Topic::Wishlist);
    }
}

fn is_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp"].iter().any(|ext| lower.ends_with(ext))
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// `GET /api/v1/wishlist`: yours, or everyone's if you may approve.
#[utoipa::path(
    get,
    operation_id = "wishlist_list",
    path = "/api/v1/wishlist",
    tag = "wishlist",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::WishlistItem>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<WishlistItem>> {
    let mut items: Vec<WishlistItem> =
        app.wishlist.lock().iter().filter(|i| user.can_see(Some(&i.added_by))).cloned().map(shown).collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.added_at));
    Json(items)
}

/// An item as clients see it: always with a cover address. Items added without one
/// (typed searches, older items) get the server's lookup from their query.
pub(crate) fn shown(mut item: WishlistItem) -> WishlistItem {
    if item.cover.is_none() {
        item.cover = Some(crate::artwork::query_address(&item.query));
    }
    if item.album.is_none()
        && let Some((artist, album)) = split_query(&item)
    {
        item.artist = Some(artist);
        item.album = Some(album);
    }
    item
}

/// The artist and album in an item's query, when it says where one ends: "Artist - Album",
/// or a query that starts with its known artist (or the best copy's artist folder).
fn split_query(item: &WishlistItem) -> Option<(String, String)> {
    let query = item.query.trim();
    let known = item.artist.iter().chain(item.best.as_ref().and_then(|b| b.parent.as_ref()));
    for artist in known {
        let artist = artist.trim();
        let head = query.get(..artist.len()).filter(|head| !artist.is_empty() && head.eq_ignore_ascii_case(artist));
        if let Some((head, rest)) = head.and_then(|head| Some((head, query[artist.len()..].strip_prefix(' ')?))) {
            let rest = rest.trim_start_matches(['-', '–', '—', ' ']).trim();
            if !rest.is_empty() {
                return Some((head.to_owned(), rest.to_owned()));
            }
        }
    }
    [" - ", " – ", " — "].iter().find_map(|dash| {
        let (artist, album) = query.split_once(dash)?;
        let (artist, album) = (artist.trim(), album.trim());
        (!artist.is_empty() && !album.is_empty()).then(|| (artist.to_owned(), album.to_owned()))
    })
}

/// Names items saved as one "Artist Album" string before artist and album were kept
/// apart: asks Deezer for each and keeps the album whose artist and title make up the
/// query exactly. Runs once at startup; anything it can't tell stays as typed.
pub fn name_old_items(app: &AppState) {
    let unnamed: Vec<(String, String)> = app
        .wishlist
        .lock()
        .iter()
        .filter(|i| i.album.is_none() && i.track.is_none() && split_query(i).is_none())
        .map(|i| (i.id.clone(), i.query.clone()))
        .collect();
    if unnamed.is_empty() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        for (id, query) in unnamed {
            let Some(found) = crate::music::deezer(&app, "/search/album", &[("q", &query), ("limit", "10")]).await
            else {
                continue;
            };
            let Some((artist, album)) = exact_album(&found, &query) else { continue };
            app.wishlist.update(&id, |item| {
                if item.album.is_none() {
                    item.artist = Some(artist);
                    item.album = Some(album);
                }
            });
        }
        crate::events::changed(&app, crate::events::Topic::Wishlist);
    });
}

/// The album in a Deezer search whose "artist title" is the query.
fn exact_album(found: &serde_json::Value, query: &str) -> Option<(String, String)> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    found.get("data")?.as_array()?.iter().find_map(|album| {
        let title = album.pointer("/title")?.as_str()?.trim();
        let artist = album.pointer("/artist/name")?.as_str()?.trim();
        let joined = format!("{artist} {title}").split_whitespace().collect::<Vec<_>>().join(" ");
        joined.eq_ignore_ascii_case(&query).then(|| (artist.to_owned(), title.to_owned()))
    })
}

/// A name a client sent, trimmed, or nothing.
fn name(value: Option<String>) -> Option<String> {
    value.map(|v| v.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|v| !v.is_empty() && v.len() <= 500)
}

/// `POST /api/v1/wishlist`
#[utoipa::path(
    post,
    operation_id = "wishlist_add",
    path = "/api/v1/wishlist",
    tag = "wishlist",
    request_body = delune_core::api::WishlistRequest,
    responses(
        (status = 201, description = "Added", body = delune_core::api::WishlistItem),
        (status = 200, description = "Already there", body = delune_core::api::WishlistItem),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn add(State(app): State<AppState>, user: CurrentUser, Json(request): Json<WishlistRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "use the wishlist") {
        return denied;
    }
    let mut items = app.wishlist.lock();
    let result = insert(&mut items, &user.username, request);
    app.wishlist.save(&items);
    crate::events::changed(&app, crate::events::Topic::Wishlist);
    match result {
        Ok((true, item)) => (StatusCode::CREATED, Json(shown(item))).into_response(),
        Ok((false, item)) => Json(shown(item)).into_response(),
        Err((status, code, message)) => error(status, code, message),
    }
}

/// `POST /api/v1/wishlist/batch`: many items at once, such as a playlist.
#[utoipa::path(
    post,
    operation_id = "wishlist_add_many",
    path = "/api/v1/wishlist/batch",
    tag = "wishlist",
    request_body = Vec<delune_core::api::WishlistRequest>,
    responses(
        (status = 200, description = "How many were added"),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn add_many(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(requests): Json<Vec<WishlistRequest>>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "use the wishlist") {
        return denied;
    }
    let mut items = app.wishlist.lock();
    let mut added = 0u32;
    for request in requests {
        match insert(&mut items, &user.username, request) {
            Ok((true, _)) => added += 1,
            Ok((false, _)) | Err((_, "query-too-short", _)) => {}
            Err((status, code, message)) => {
                app.wishlist.save(&items);
                return error(status, code, message);
            }
        }
    }
    app.wishlist.save(&items);
    crate::events::changed(&app, crate::events::Topic::Wishlist);
    Json(serde_json::json!({ "added": added })).into_response()
}

/// Add an item on someone's behalf, or return theirs that's already there.
///
/// # Errors
///
/// The status, code and message when it can't be added.
pub(crate) fn insert_for(
    app: &AppState,
    username: &str,
    request: WishlistRequest,
) -> Result<WishlistItem, (StatusCode, &'static str, &'static str)> {
    let mut items = app.wishlist.lock();
    let result = insert(&mut items, username, request);
    app.wishlist.save(&items);
    result.map(|(_, item)| item)
}

/// Items still being looked for; found ones don't count against the limit.
pub(crate) fn active(items: &[WishlistItem]) -> usize {
    items.iter().filter(|i| i.download_id.is_none()).count()
}

/// Add one item, or return the matching one already there (`false`).
fn insert(
    items: &mut Vec<WishlistItem>,
    username: &str,
    request: WishlistRequest,
) -> Result<(bool, WishlistItem), (StatusCode, &'static str, &'static str)> {
    let query = request.query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.chars().count() < 3 {
        return Err((StatusCode::BAD_REQUEST, "query-too-short", "Wishlist searches need a few more letters."));
    }
    if let Some(existing) = items.iter().find(|i| i.query.eq_ignore_ascii_case(&query) && i.added_by == username) {
        return Ok((false, existing.clone()));
    }
    if active(items) >= MAX_ITEMS {
        return Err((StatusCode::CONFLICT, "wishlist-full", "The wishlist is full. Remove something first."));
    }
    let item = WishlistItem {
        id: crate::store::new_id("w"),
        query,
        track: request.track.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()),
        playlist: request.playlist,
        added_by: username.to_owned(),
        added_at: now(),
        auto_download: request.auto_download,
        min_quality: request.min_quality,
        paused: false,
        last_searched: None,
        last_matches: 0,
        best: None,
        download_id: None,
        cover: crate::artwork::safe_cover(request.cover.as_deref()),
        artist: name(request.artist),
        album: name(request.album),
    };
    items.push(item.clone());
    Ok((true, item))
}

/// `PATCH /api/v1/wishlist/{id}`
#[utoipa::path(
    patch,
    operation_id = "wishlist_update",
    path = "/api/v1/wishlist/{id}",
    tag = "wishlist",
    params(
        ("id" = String, Path),
    ),
    request_body = delune_core::api::WishlistUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::WishlistItem),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(update): Json<WishlistUpdate>,
) -> Response {
    let mut items = app.wishlist.lock();
    let Some(item) = items.iter_mut().find(|i| i.id == id && user.can_see(Some(&i.added_by))) else {
        return error(StatusCode::NOT_FOUND, "no-such-item", "That isn't on the wishlist.");
    };
    if let Some(auto_download) = update.auto_download {
        item.auto_download = auto_download;
    }
    if let Some(min_quality) = update.min_quality {
        item.min_quality = min_quality;
    }
    if let Some(paused) = update.paused {
        item.paused = paused;
    }
    let item = item.clone();
    app.wishlist.save(&items);
    drop(items);
    crate::events::changed(&app, crate::events::Topic::Wishlist);
    Json(shown(item)).into_response()
}

/// `DELETE /api/v1/wishlist/{id}`
#[utoipa::path(
    delete,
    operation_id = "wishlist_remove",
    path = "/api/v1/wishlist/{id}",
    tag = "wishlist",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 204, description = "Done"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let mut items = app.wishlist.lock();
    let before = items.len();
    items.retain(|i| !(i.id == id && user.can_remove(Some(&i.added_by))));
    if items.len() == before {
        return error(StatusCode::NOT_FOUND, "no-such-item", "That isn't on the wishlist.");
    }
    app.wishlist.save(&items);
    drop(items);
    crate::events::changed(&app, crate::events::Topic::Wishlist);
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use delune_core::api::MinQuality;
    use delune_core::{Codec, Quality};

    fn candidate(id: &str, quality: Quality, files: u32) -> Candidate {
        Candidate {
            id: id.into(),
            username: "u".into(),
            folder: id.into(),
            title: id.into(),
            parent: None,
            files: vec![],
            audio_files: files,
            total_bytes: 1,
            duration_secs: None,
            quality_label: None,
            quality_rank: quality.rank(),
            quality: Some(quality),
            mixed_quality: false,
            has_cover: false,
            free_slot: true,
            avg_speed: 1,
            queue_length: 0,
            peer: None,
        }
    }

    fn item(min_quality: MinQuality) -> WishlistItem {
        WishlistItem {
            id: "w".into(),
            query: "q".into(),
            track: None,
            playlist: None,
            added_by: "sam".into(),
            added_at: 0,
            auto_download: true,
            min_quality,
            paused: false,
            last_searched: None,
            last_matches: 0,
            best: None,
            download_id: None,
            cover: None,
            artist: None,
            album: None,
        }
    }

    #[test]
    fn picks_the_best_copy_that_meets_the_bar() {
        let found = vec![
            candidate("mp3", Quality::lossy(Codec::Mp3, 320), 10),
            candidate("cd", Quality::lossless(Codec::Flac, 16, 44_100), 10),
            candidate("hires", Quality::lossless(Codec::Flac, 24, 96_000), 10),
        ];
        let (matches, best) = best_match(&item(MinQuality::Lossless), found.clone(), None);
        assert_eq!((matches, best.unwrap().id.as_str()), (2, "hires"));

        let (matches, best) = best_match(&item(MinQuality::HiRes), found[..2].to_vec(), None);
        assert_eq!((matches, best), (0, None));

        let (matches, _) = best_match(&item(MinQuality::Any), found, None);
        assert_eq!(matches, 3);
    }

    #[test]
    fn albums_take_the_full_copy_over_a_hires_fragment() {
        let found = vec![
            candidate("frag-24", Quality::lossless(Codec::Flac, 24, 96_000), 3),
            candidate("full-16", Quality::lossless(Codec::Flac, 16, 44_100), 12),
            candidate("full-16b", Quality::lossless(Codec::Flac, 16, 44_100), 12),
        ];
        let (_, best) = best_match(&item(MinQuality::Lossless), found, None);
        assert_eq!(best.unwrap().id, "full-16");
    }

    #[test]
    fn albums_judge_completeness_by_the_release_tracklist() {
        // Most people share the 10-track edition; the release has 12. By the median
        // every 10-track copy is complete and the hi-res one wins; by the tracklist
        // only the full 12 is, whatever its quality.
        let found = vec![
            candidate("ten-24", Quality::lossless(Codec::Flac, 24, 96_000), 10),
            candidate("ten-16", Quality::lossless(Codec::Flac, 16, 44_100), 10),
            candidate("ten-16b", Quality::lossless(Codec::Flac, 16, 44_100), 10),
            candidate("full-16", Quality::lossless(Codec::Flac, 16, 44_100), 12),
        ];
        let (_, best) = best_match(&item(MinQuality::Lossless), found.clone(), None);
        assert_eq!(best.unwrap().id, "ten-24");
        let (matches, best) = best_match(&item(MinQuality::Lossless), found.clone(), Some(12));
        assert_eq!((matches, best.unwrap().id.as_str()), (4, "full-16"));
        // A bonus edition is complete too, and a zero count means unknown.
        let (_, best) = best_match(&item(MinQuality::Lossless), found, Some(0));
        assert_eq!(best.unwrap().id, "ten-24");
    }

    #[test]
    fn shows_the_album_over_its_artist() {
        let mut typed = item(MinQuality::Any);
        typed.query = "Burial - Untrue".into();
        let split = shown(typed);
        assert_eq!((split.artist.as_deref(), split.album.as_deref()), (Some("Burial"), Some("Untrue")));

        // Saved as one string, before the two were kept apart: the copy found says where the artist ends.
        let mut old = item(MinQuality::Any);
        old.query = "Boards of Canada Music Has the Right to Children".into();
        let mut best = candidate("c", Quality::lossless(Codec::Flac, 16, 44_100), 10);
        best.parent = Some("boards of canada".into());
        old.best = Some(best);
        let split = shown(old);
        assert_eq!(split.artist.as_deref(), Some("Boards of Canada"));
        assert_eq!(split.album.as_deref(), Some("Music Has the Right to Children"));

        // Nothing to go on: left as typed.
        let mut plain = item(MinQuality::Any);
        plain.query = "Burial Untrue".into();
        assert_eq!(shown_album(plain), None);
    }

    fn shown_album(item: WishlistItem) -> Option<String> {
        shown(item).album
    }

    #[test]
    fn names_old_items_from_an_exact_deezer_album() {
        let found = serde_json::json!({"data": [
            {"title": "Untrue (Deluxe)", "artist": {"name": "Burial"}},
            {"title": "Untrue", "artist": {"name": "Burial"}},
        ]});
        assert_eq!(exact_album(&found, "burial  untrue"), Some(("Burial".into(), "Untrue".into())));
        assert_eq!(exact_album(&found, "Burial Kindred"), None);
    }

    #[test]
    fn searches_the_longest_waiting_item_first() {
        let wishlist = Wishlist::default();
        let mut a = item(MinQuality::Any);
        a.id = "a".into();
        a.last_searched = Some(200);
        let mut b = item(MinQuality::Any);
        b.id = "b".into();
        b.last_searched = Some(100);
        let mut done = item(MinQuality::Any);
        done.id = "done".into();
        done.download_id = Some("job".into());
        *wishlist.lock() = vec![a, b, done];
        assert_eq!(wishlist.next().unwrap().id, "b");
    }
    /// A library album as the lookup gives it: these song titles, at this quality.
    fn owned(state: LibraryState, titles: &[&str], quality: Option<Quality>) -> delune_core::api::LibraryMatch {
        delune_core::api::LibraryMatch {
            state,
            album: Some("Paper Harbour".into()),
            artist: Some("Velvet Lanterns".into()),
            year: None,
            tracks: titles
                .iter()
                .zip(1..)
                .map(|(t, n)| delune_core::api::LibraryTrack {
                    title: (*t).into(),
                    track: Some(n),
                    disc: Some(1),
                    duration_secs: None,
                })
                .collect(),
            quality_label: quality.map(|q| q.to_string()),
            quality,
            navidrome_link: None,
        }
    }

    /// Something on the wishlist the library got another way meanwhile (a hunt, an
    /// import by hand, an upgrade) is never downloaded a second time; anything it
    /// still lacks is. Every kind of item against every state of the library.
    #[test]
    fn what_the_library_already_has_is_never_downloaded_twice() {
        let mp3 = Quality::lossy(Codec::Mp3, 320);
        let cd = Quality::lossless(Codec::Flac, 16, 44_100);
        let hires = Quality::lossless(Codec::Flac, 24, 96_000);
        let songs = ["Harbour Song 1", "Harbour Song 2", "Harbour Song 3", "Harbour Song 4"];
        let mut cases = 0;
        for state in [LibraryState::Unknown, LibraryState::NotInLibrary, LibraryState::InLibrary] {
            for have in 0..=songs.len() {
                for quality in [None, Some(mp3), Some(cd), Some(hires)] {
                    for min in [MinQuality::Any, MinQuality::Lossless, MinQuality::HiRes] {
                        for track in [None, Some("Harbour Song 2"), Some("harbour song 2"), Some("Harbour Song 9")] {
                            for upgrade in [false, true] {
                                let mut wish = item(min);
                                wish.track = track.map(str::to_owned);
                                wish.playlist = upgrade.then(|| crate::automation::UPGRADE_SOURCE.to_owned());
                                let library = owned(state, &songs[..have], quality);
                                let best = candidate("c", hires, 4);
                                let got = already_have(&wish, &library, &best);
                                let in_library = state == LibraryState::InLibrary;
                                let good_enough = min.accepts(QualityTier::of(quality));
                                let expected = in_library
                                    && match track {
                                        Some(title) => {
                                            good_enough && songs[..have].iter().any(|s| s.eq_ignore_ascii_case(title))
                                        }
                                        None => (!upgrade || good_enough) && have >= 4,
                                    };
                                assert_eq!(
                                    got, expected,
                                    "{state:?} has {have} at {quality:?}, wants {min:?} {track:?} upgrade={upgrade}"
                                );
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 1440);
    }

    /// A download that fails or is removed frees its item for the next turn; one that
    /// arrives keeps it, so the song or album isn't fetched again.
    #[test]
    fn only_a_download_that_ended_without_the_music_frees_its_item() {
        for status in [
            JobStatus::Queued,
            JobStatus::Downloading,
            JobStatus::Ready,
            JobStatus::Imported,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ] {
            let app = AppState::default();
            app.wishlist.with_items(|items| {
                items.push(WishlistItem { download_id: Some("j".into()), ..item(MinQuality::Any) });
            });
            let job: DownloadJob = serde_json::from_value(serde_json::json!({
                "id": "j", "username": "u", "folder": "f", "title": "t", "parent": null, "created_at": 0,
                "status": status, "files": [], "bytes": 0, "total_bytes": 0, "review": "waiting",
                "requested_by": "sam", "imported_to": null, "imported_at": null, "priority": 0,
                "waiting_for_slot": null, "error": null
            }))
            .unwrap();
            job_changed(&app, &job);
            let freed = app.wishlist.snapshot()[0].download_id.is_none();
            assert_eq!(freed, matches!(status, JobStatus::Failed | JobStatus::Cancelled), "{status:?}");
            assert_eq!(app.wishlist.next().is_some(), freed, "searched for again only when freed: {status:?}");
        }
    }
}
