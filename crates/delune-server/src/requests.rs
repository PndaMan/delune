//! Requests: people ask for an album, and someone who manages delune approves or
//! declines it.
//!
//! Approving a request with a particular copy downloads it straight away;
//! otherwise it starts an album hunt for the best complete lossless copy, the same
//! as Get best copy ([`crate::hunts`]). A request a hunt can't be made for (no
//! artist, or the hunt is refused) goes on the wishlist instead, never below
//! lossless. Either way the download belongs to the requester, so it shows up in
//! their Downloads and Review. The request's status follows that download until the
//! album is in the library. Kept in `<data dir>/requests.json`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, DownloadJob, DownloadJobRequest, Hunt, HuntRequest, HuntStatus, JobStatus, MinQuality, MusicRequest,
    NewRequest, NotificationKind, RequestDecision, RequestStatus, WishlistRequest,
};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::notifications::About;
use crate::store::Database;

/// Requests kept, pending or not.
const MAX_REQUESTS: usize = 2000;

#[derive(Debug, Default)]
pub struct Requests {
    store: Option<Arc<Database>>,
    items: Mutex<Vec<MusicRequest>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Requests {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let items = db.load("requests").unwrap_or_default();
        Self { store: Some(db.clone()), items: Mutex::new(items) }
    }

    fn with<R>(&self, change: impl FnOnce(&mut Vec<MusicRequest>) -> R) -> R {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        let result = change(&mut items);
        if let Some(db) = &self.store {
            db.save("requests", &*items);
        }
        result
    }

    pub(crate) fn snapshot(&self) -> Vec<MusicRequest> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Where a download leaves the request that asked for it.
const fn status_for(job: JobStatus) -> RequestStatus {
    match job {
        JobStatus::Queued | JobStatus::Downloading => RequestStatus::Downloading,
        JobStatus::Ready => RequestStatus::Review,
        JobStatus::Imported => RequestStatus::Available,
        JobStatus::Failed | JobStatus::Cancelled => RequestStatus::Failed,
    }
}

/// The album hunt an approved request started: the requester's hunt for the same
/// album, which is the one [`crate::hunts::create_hunt`] would give back.
fn hunted_by(request: &MusicRequest, hunt: &Hunt) -> bool {
    request.download.is_none()
        && request.wishlist_id.is_none()
        && hunt.requested_by == request.requested_by
        && hunt.album.eq_ignore_ascii_case(request.title.trim())
        && request.artist.as_deref().is_some_and(|a| hunt.artist.eq_ignore_ascii_case(a.trim()))
}

/// Whether an approved request still waiting on a copy started hunt `hunt`: that
/// approval stands in for its owner's right to download.
pub(crate) fn approves(app: &AppState, hunt: &Hunt) -> bool {
    app.requests.snapshot().iter().any(|r| {
        r.decided_by.is_some()
            && matches!(r.status, RequestStatus::Searching | RequestStatus::Downloading | RequestStatus::Review)
            && hunted_by(r, hunt)
    })
}

/// Look up and start hunt `hunt_id`, which an approved request made for `requester`,
/// in the background. A library that has the album already makes the request available.
pub(crate) fn follow(app: &AppState, requester: &str, hunt_id: &str, wanted: HuntRequest) {
    let (app, requester, hunt_id) = (app.clone(), requester.to_owned(), hunt_id.to_owned());
    tokio::spawn(async move {
        if !crate::hunts::prep::approved(&app, &requester, &hunt_id, wanted).await {
            return;
        }
        let Some(hunt) = app.hunts.get(&hunt_id) else { return };
        // Nothing to get.
        app.requests.with(|items| {
            for r in items.iter_mut().filter(|r| r.status == RequestStatus::Searching && hunted_by(r, &hunt)) {
                r.status = RequestStatus::Available;
            }
        });
        crate::events::changed(&app, crate::events::Topic::Requests);
    });
}

/// Where an approved request stands while its hunt is at `status`.
const fn status_for_hunt(status: HuntStatus) -> RequestStatus {
    match status {
        HuntStatus::Downloading | HuntStatus::Checking => RequestStatus::Downloading,
        HuntStatus::Review => RequestStatus::Review,
        HuntStatus::Done => RequestStatus::Available,
        HuntStatus::Cancelled => RequestStatus::Failed,
        HuntStatus::Searching | HuntStatus::NeedsPick | HuntStatus::Watching => RequestStatus::Searching,
    }
}

/// The hunt for an approved request with no copy picked, when one can be made.
fn hunt_for(request: &MusicRequest) -> Option<HuntRequest> {
    let artist = request.artist.as_deref().map(str::trim).filter(|a| !a.is_empty())?;
    Some(HuntRequest {
        artist: artist.to_owned(),
        album: request.title.trim().to_owned(),
        year: None,
        cover: request.cover.clone(),
        deezer_id: None,
        tracks: Vec::new(),
        min_quality: MinQuality::Lossless,
        playlist: None,
        again: false,
        via: delune_core::api::HuntVia::Soulseek,
        // Asked for, not started by someone who may download: it never aims at an album.
        target_album: None,
    })
}

/// The wishlist item for an approved request no hunt could be made for. It only
/// ever takes a lossless copy, like a hunt.
fn wish_for(request: &MusicRequest) -> WishlistRequest {
    WishlistRequest {
        query: request.query.clone(),
        track: None,
        playlist: None,
        auto_download: true,
        min_quality: MinQuality::Lossless,
        cover: request.cover.clone(),
        artist: request.artist.clone(),
        album: None,
    }
}

/// A download changed: move along any request it belongs to.
pub fn job_changed(app: &AppState, job: &DownloadJob) {
    // A wishlist item started this download for an approved request.
    let from_wishlist = app.wishlist.started(&job.id);
    // Or an album hunt did.
    let hunt = job.hunt_id.as_deref().and_then(|id| app.hunts.get(id));
    let now_available = app.requests.with(|items| {
        let mut available = Vec::new();
        for request in items.iter_mut() {
            let hunted = hunt.as_ref().filter(|h| hunted_by(request, h));
            let linked = request.download_id.as_deref() == Some(&job.id)
                || request.wishlist_id.as_ref().is_some_and(|w| from_wishlist.contains(w))
                || hunted.is_some();
            if !linked || matches!(request.status, RequestStatus::Pending | RequestStatus::Declined) {
                continue;
            }
            let mut next = status_for(job.status);
            if let Some(hunt) = hunted {
                // A hunt's copies come and go: once it's in, a leftover being cleared
                // doesn't undo that, and a copy that failed means the next one is
                // being looked for, unless the hunt itself ended.
                if request.status == RequestStatus::Available {
                    continue;
                }
                if next == RequestStatus::Failed && !matches!(hunt.status, HuntStatus::Review | HuntStatus::Cancelled) {
                    next = RequestStatus::Searching;
                }
            }
            request.download_id = Some(job.id.clone());
            if next == RequestStatus::Available && request.status != RequestStatus::Available {
                available.push(request.clone());
            }
            request.status = next;
        }
        available
    });
    for request in now_available {
        // Their own download: the import already told them, or they did it themselves.
        if job.requested_by.as_deref() == Some(request.requested_by.as_str()) {
            continue;
        }
        app.notifications.notify_about(
            &request.requested_by,
            NotificationKind::Imported,
            request.title.clone(),
            Some("Added".to_owned()),
            // The album's page, which leads with Play: it's in the library already.
            &album_link(request.artist.as_deref(), &request.title),
            About::album(request.artist.as_deref(), &request.title).cover(request.cover.as_deref()),
        );
    }
}

/// Where a new request's notification opens: Downloads' requests (the iPhone pushes Requests).
pub(crate) const REQUESTS_LINK: &str = "/downloads?requests=true";

/// The web's album page, `/album/<artist>/<title>` ("-" for no artist), each part percent-encoded.
pub(crate) fn album_link(artist: Option<&str>, title: &str) -> String {
    // Percent-encoded, not form-encoded: a path decodes "+" as itself, not a space.
    let part = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20");
    let artist = artist.map(str::trim).filter(|a| !a.is_empty()).map_or_else(|| "-".to_owned(), part);
    format!("/album/{artist}/{}", part(title))
}

/// `GET /api/v1/requests`: your requests, or everyone's if you may approve.
#[utoipa::path(
    get,
    operation_id = "requests_list",
    path = "/api/v1/requests",
    tag = "requests",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::MusicRequest>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<MusicRequest>> {
    let mut items: Vec<MusicRequest> =
        app.requests.snapshot().into_iter().filter(|r| user.can_see(Some(&r.requested_by))).map(shown).collect();
    // Pending first, then newest.
    items.sort_by(|a, b| {
        (b.status == RequestStatus::Pending)
            .cmp(&(a.status == RequestStatus::Pending))
            .then(b.requested_at.cmp(&a.requested_at))
    });
    Json(items)
}

/// A request as clients see it: always with a cover address. Requests made without
/// one get the server's lookup from the artist and title (or the search text).
pub(crate) fn shown(mut request: MusicRequest) -> MusicRequest {
    if request.cover.is_none() {
        request.cover = Some(match &request.artist {
            Some(artist) => crate::artwork::album_address(Some(artist), &request.title),
            None => crate::artwork::query_address(&request.query),
        });
    }
    request
}

/// `POST /api/v1/requests`
#[utoipa::path(
    post,
    operation_id = "requests_create",
    path = "/api/v1/requests",
    tag = "requests",
    request_body = delune_core::api::NewRequest,
    responses(
        (status = 201, description = "Requested", body = delune_core::api::MusicRequest),
        (status = 200, description = "Already requested", body = delune_core::api::MusicRequest),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn create(State(app): State<AppState>, user: CurrentUser, Json(new): Json<NewRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.request, "request albums") {
        return denied;
    }
    match file(&app, &user, new) {
        Ok((true, request)) => (StatusCode::CREATED, Json(shown(request))).into_response(),
        Ok((false, request)) => Json(shown(request)).into_response(),
        Err(response) => *response,
    }
}

/// File a request for `user`, who may request, and tell the people who may approve
/// it. `false` with the open request already asking for the same thing.
pub(crate) fn file(app: &AppState, user: &CurrentUser, new: NewRequest) -> Result<(bool, MusicRequest), Box<Response>> {
    let title = new.title.trim().to_owned();
    let query = new.query.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() || query.chars().count() < 3 {
        return Err(Box::new(error(StatusCode::BAD_REQUEST, "request-too-vague", "Say which album you'd like.")));
    }
    if let Some(download) = &new.download
        && (download.files.is_empty() || download.username.trim().is_empty())
    {
        return Err(Box::new(error(StatusCode::BAD_REQUEST, "no-files", "Choose at least one file to request.")));
    }
    let note = new.note.map(|n| n.trim().chars().take(500).collect::<String>()).filter(|n| !n.is_empty());

    let created = app.requests.with(|items| {
        // Asking twice for the same thing, while it's still open, is one request.
        let open = |r: &&mut MusicRequest| {
            r.requested_by == user.username
                && r.query.eq_ignore_ascii_case(&query)
                && matches!(r.status, RequestStatus::Pending | RequestStatus::Searching | RequestStatus::Downloading)
        };
        if let Some(existing) = items.iter_mut().find(open) {
            return Some((false, existing.clone()));
        }
        if items.len() >= MAX_REQUESTS {
            // Forget the oldest finished requests first.
            let oldest = items
                .iter()
                .enumerate()
                .filter(|(_, r)| !matches!(r.status, RequestStatus::Pending))
                .min_by_key(|(_, r)| r.requested_at)
                .map(|(i, _)| i)?;
            items.remove(oldest);
        }
        let request = MusicRequest {
            id: crate::store::new_id("r"),
            requested_by: user.username.clone(),
            requested_at: now(),
            title,
            artist: new.artist.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()),
            query,
            link: new.link,
            // A request never aims a download at a library album: whoever approves it
            // didn't choose that, and the asker may not change the library's albums.
            download: new.download.map(|d| DownloadJobRequest { target_album: None, ..d }),
            quality_label: new.quality_label,
            note,
            status: RequestStatus::Pending,
            decided_by: None,
            decided_at: None,
            reason: None,
            download_id: None,
            wishlist_id: None,
            cover: crate::artwork::safe_cover(new.cover.as_deref()),
        };
        items.push(request.clone());
        Some((true, request))
    });
    let Some((fresh, request)) = created else {
        return Err(Box::new(error(StatusCode::CONFLICT, "too-many-requests", "There are too many open requests.")));
    };
    if !fresh {
        return Ok((false, request));
    }
    tracing::info!(by = %user.username, title = %request.title, "album requested");

    // Someone who can approve it themselves doesn't need telling.
    for manager in app.accounts.managers() {
        if manager != user.username {
            app.notifications.notify_about(
                &manager,
                NotificationKind::RequestNew,
                request.title.clone(),
                Some(match request.note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    Some(note) => format!("{}: {note}", user.username),
                    None => format!("Asked by {}", user.username),
                }),
                // Requests to approve, not Downloads' top.
                REQUESTS_LINK,
                About::album(request.artist.as_deref(), &request.title)
                    .cover(request.cover.as_deref())
                    .by(&user.username),
            );
        }
    }
    crate::events::changed(app, crate::events::Topic::Requests);
    crate::events::changed(app, crate::events::Topic::Notifications);
    Ok((true, request))
}

/// `POST /api/v1/requests/{id}/decision`: approve or decline.
#[utoipa::path(
    post,
    operation_id = "requests_decide",
    path = "/api/v1/requests/{id}/decision",
    tag = "requests",
    params(
        ("id" = String, Path),
    ),
    request_body = delune_core::api::RequestDecision,
    responses(
        (status = 200, description = "OK", body = delune_core::api::MusicRequest),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn decide(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(decision): Json<RequestDecision>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.approve, "approve requests") {
        return denied;
    }
    let Some(request) = app.requests.snapshot().into_iter().find(|r| r.id == id) else {
        return error(StatusCode::NOT_FOUND, "no-such-request", "That request doesn't exist.");
    };
    if request.status != RequestStatus::Pending {
        return error(StatusCode::CONFLICT, "already-decided", "Someone has already dealt with that request.");
    }

    let reason = decision.reason.map(|r| r.trim().chars().take(500).collect::<String>()).filter(|r| !r.is_empty());
    // A new hunt, looked up and started once the request says it's approved.
    let mut hunt_started = None;
    let (status, download_id, wishlist_id) = if !decision.approve {
        (RequestStatus::Declined, None, None)
    } else if let Some(download) = request.download.clone() {
        match crate::downloads::begin(&app, download, &request.requested_by) {
            Ok(job) => (status_for(job.status), Some(job.id), None),
            Err((status, code, message)) => return error(status, code, &message),
        }
    } else {
        // No copy picked: the best complete lossless one, the way Get best copy gets it.
        let hunt = hunt_for(&request).and_then(|wanted| {
            let Ok((fresh, hunt)) = crate::hunts::prep::insert(&app, &request.requested_by, &wanted) else {
                tracing::info!(title = %request.title, "no hunt for the approved request; it goes on the wishlist");
                return None;
            };
            if fresh {
                hunt_started = Some((hunt.id.clone(), wanted));
            }
            Some(hunt)
        });
        match hunt {
            Some(hunt) => (status_for_hunt(hunt.status), hunt.download_id, None),
            None => match crate::wishlist::insert_for(&app, &request.requested_by, wish_for(&request)) {
                Ok(item) => (RequestStatus::Searching, None, Some(item.id)),
                Err((status, code, message)) => return error(status, code, message),
            },
        }
    };

    let decided = app.requests.with(|items| {
        let request = items.iter_mut().find(|r| r.id == id)?;
        request.status = status;
        request.decided_by = Some(user.username.clone());
        request.decided_at = Some(now());
        request.reason.clone_from(&reason);
        request.download_id = download_id;
        request.wishlist_id = wishlist_id;
        Some(request.clone())
    });
    let Some(request) = decided else {
        return error(StatusCode::NOT_FOUND, "no-such-request", "That request was removed.");
    };
    tracing::info!(by = %user.username, title = %request.title, approved = decision.approve, "request decided");
    // The approval is saved: a restart from here on carries the hunt on under it.
    if let Some((hunt_id, wanted)) = hunt_started {
        crate::hunts::changed(&app);
        follow(&app, &request.requested_by, &hunt_id, wanted);
    }

    if request.requested_by != user.username {
        let (kind, title, detail) = if decision.approve {
            (NotificationKind::RequestApproved, request.title.clone(), Some("Approved".to_owned()))
        } else {
            (
                NotificationKind::RequestDeclined,
                request.title.clone(),
                Some(reason.map_or_else(|| "Declined".to_owned(), |reason| format!("Declined: {reason}"))),
            )
        };
        let about =
            About::album(request.artist.as_deref(), &request.title).cover(request.cover.as_deref()).by(&user.username);
        app.notifications.notify_about(&request.requested_by, kind, title, detail, "/downloads", about);
    }
    crate::events::changed(&app, crate::events::Topic::Requests);
    crate::events::changed(&app, crate::events::Topic::Downloads);
    crate::events::changed(&app, crate::events::Topic::Wishlist);
    crate::events::changed(&app, crate::events::Topic::Notifications);
    Json(shown(request)).into_response()
}

/// `DELETE /api/v1/requests/{id}`: withdraw your own request, or remove any if you may approve.
/// Someone else's request answers 404, as if it weren't there. An approved request that is
/// still being looked for takes its wishlist search or album hunt with it; a download it started stays in
/// Downloads, where it has its own delete.
#[utoipa::path(
    delete,
    operation_id = "requests_remove",
    path = "/api/v1/requests/{id}",
    tag = "requests",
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
    let removed = app.requests.with(|items| {
        let index = items.iter().position(|r| r.id == id && user.can_see(Some(&r.requested_by)))?;
        Some(items.remove(index))
    });
    match removed {
        Some(request) => {
            if let Some(wish) = &request.wishlist_id {
                let dropped = app.wishlist.with_items(|items| {
                    let before = items.len();
                    items.retain(|i| !(&i.id == wish && i.download_id.is_none()));
                    items.len() != before
                });
                if dropped {
                    crate::events::changed(&app, crate::events::Topic::Wishlist);
                }
            }
            if matches!(request.status, RequestStatus::Searching)
                && let Some(hunt) = app.hunts.snapshot().into_iter().find(|h| hunted_by(&request, h))
            {
                crate::hunts::prep::withdraw(&app, &hunt.id).await;
            }
            crate::events::changed(&app, crate::events::Topic::Requests);
            StatusCode::NO_CONTENT.into_response()
        }
        None => error(StatusCode::NOT_FOUND, "no-such-request", "That request doesn't exist."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_move_requests_along() {
        assert_eq!(status_for(JobStatus::Queued), RequestStatus::Downloading);
        assert_eq!(status_for(JobStatus::Ready), RequestStatus::Review);
        assert_eq!(status_for(JobStatus::Imported), RequestStatus::Available);
        assert_eq!(status_for(JobStatus::Cancelled), RequestStatus::Failed);
    }

    #[test]
    fn notifications_link_to_the_album_and_to_requests() {
        assert_eq!(album_link(Some("Burial"), "Untrue"), "/album/Burial/Untrue");
        assert_eq!(album_link(Some("AC/DC"), "Back in Black"), "/album/AC%2FDC/Back%20in%20Black");
        assert_eq!(album_link(None, "Untitled"), "/album/-/Untitled");
        assert_eq!(album_link(Some(" "), "C++"), "/album/-/C%2B%2B");
        assert!(REQUESTS_LINK.starts_with("/downloads?"), "a web route, so the web opens it too");
    }

    use std::time::Duration;

    use axum::body::Body;
    use axum::http::Request;
    use delune_core::api::{Permissions, ReviewState};
    use serde_json::{Value, json};
    use tower::ServiceExt as _;

    /// Sam may only ask (a listener); Ada manages delune.
    struct World {
        app: AppState,
        router: axum::Router,
        sam: String,
        ada: String,
    }

    fn world() -> World {
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sam, _) = accounts.signed_in("sam", false);
        let (ada, _) = accounts.signed_in("ada", true);
        accounts.set_person_permissions("sam", Permissions { request: true, ..Permissions::NONE });
        let app = AppState { accounts, ..AppState::default() };
        let router = crate::router(app.clone());
        World { app, router, sam, ada }
    }

    impl World {
        async fn call(&self, method: &str, uri: &str, token: &str, body: Value) -> (StatusCode, Value) {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap();
            let response = self.router.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
            (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
        }

        /// Sam asks for `ask`, and Ada approves it.
        async fn approved(&self, ask: Value) -> (StatusCode, Value) {
            let (status, request) = self.call("POST", "/api/v1/requests", &self.sam, ask).await;
            assert_eq!(status, StatusCode::CREATED);
            let uri = format!("/api/v1/requests/{}/decision", request["id"].as_str().unwrap());
            self.call("POST", &uri, &self.ada, json!({ "approve": true })).await
        }

        fn request(&self) -> MusicRequest {
            self.app.requests.snapshot().remove(0)
        }
    }

    fn job(id: &str, hunt: &str, status: JobStatus) -> DownloadJob {
        DownloadJob {
            id: id.into(),
            username: "peer".into(),
            folder: "Music\\Untrue".into(),
            title: "Untrue".into(),
            parent: Some("Burial".into()),
            created_at: 1,
            status,
            files: vec![],
            bytes: 0,
            total_bytes: 0,
            review: ReviewState::Ready,
            requested_by: Some("sam".into()),
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: Some(hunt.into()),
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        }
    }

    #[tokio::test]
    async fn approving_without_a_copy_hunts_for_the_best_lossless_one() {
        let w = world();
        let (status, approved) =
            w.approved(json!({ "title": "Untrue", "artist": "Burial", "query": "Burial Untrue" })).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(approved["status"], "searching");
        assert!(approved["wishlist_id"].is_null(), "not the wishlist at any quality");
        assert!(w.app.wishlist.snapshot().is_empty());

        let hunts = w.app.hunts.snapshot();
        assert_eq!(hunts.len(), 1, "a hunt, like Get best copy");
        let hunt = &hunts[0];
        assert_eq!(
            (hunt.artist.as_str(), hunt.album.as_str(), hunt.requested_by.as_str()),
            ("Burial", "Untrue", "sam")
        );
        assert_eq!(hunt.min_quality, MinQuality::Lossless, "complete lossless copies only");

        // Sam may only ask, but the approval lets the hunt go on.
        let mut looked_up = None;
        for _ in 0..250 {
            let now = w.app.hunts.get(&hunt.id).unwrap();
            if !now.looking_up {
                looked_up = Some(now);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let looked_up = looked_up.expect("the hunt was looked up");
        assert_ne!(looked_up.status, HuntStatus::Cancelled, "{:?}", looked_up.message);

        // The request follows the hunt's copies: one that fails means looking again.
        job_changed(&w.app, &job("job1", &hunt.id, JobStatus::Downloading));
        assert_eq!(w.request().status, RequestStatus::Downloading);
        job_changed(&w.app, &job("job1", &hunt.id, JobStatus::Failed));
        assert_eq!(w.request().status, RequestStatus::Searching);
        job_changed(&w.app, &job("job2", &hunt.id, JobStatus::Ready));
        assert_eq!(w.request().status, RequestStatus::Review);
        job_changed(&w.app, &job("job2", &hunt.id, JobStatus::Imported));
        assert_eq!((w.request().status, w.request().download_id.as_deref()), (RequestStatus::Available, Some("job2")));
        job_changed(&w.app, &job("job1", &hunt.id, JobStatus::Cancelled));
        assert_eq!(w.request().status, RequestStatus::Available, "a leftover cleared away doesn't undo it");
    }

    impl World {
        /// Hunt `id` once its lookup is over and its search (no Soulseek here) too.
        async fn looked_up(&self, id: &str) -> Hunt {
            for _ in 0..250 {
                let now = self.app.hunts.get(id).unwrap();
                if !now.looking_up && now.status != HuntStatus::Searching {
                    return now;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("hunt {id} was never looked up");
        }
    }

    #[tokio::test]
    async fn a_restart_during_an_approved_hunts_lookup_carries_it_on() {
        let w = world();
        let (status, _) = w.approved(json!({ "title": "Untrue", "artist": "Burial", "query": "Burial Untrue" })).await;
        assert_eq!(status, StatusCode::OK);
        let id = w.app.hunts.snapshot()[0].id.clone();
        w.looked_up(&id).await;

        // delune stopped while the lookup was going: saved looking up, then picked back up.
        let reset = |h: &mut Hunt| {
            h.status = HuntStatus::Searching;
            h.looking_up = true;
            h.message = None;
        };
        w.app.hunts.update(&id, reset);
        crate::hunts::start(&w.app);
        let resumed = w.looked_up(&id).await;
        assert_ne!(resumed.status, HuntStatus::Cancelled, "{:?}", resumed.message);

        // One a restart already cancelled before this fix gets its search after all.
        w.app.hunts.update(&id, |h| {
            h.status = HuntStatus::Cancelled;
            h.message = Some(crate::hunts::prep::NOT_ALLOWED.into());
        });
        crate::hunts::start(&w.app);
        let reopened = w.looked_up(&id).await;
        assert_ne!(reopened.status, HuntStatus::Cancelled, "{:?}", reopened.message);
        assert_eq!(w.request().status, RequestStatus::Searching);

        // Without an approval, Sam (who may only ask) still gets nothing started.
        w.app.requests.with(Vec::clear);
        w.app.hunts.update(&id, reset);
        crate::hunts::start(&w.app);
        let refused = w.looked_up(&id).await;
        assert_eq!(refused.status, HuntStatus::Cancelled);
    }

    #[tokio::test]
    async fn an_approved_request_no_hunt_fits_waits_on_the_wishlist_for_lossless() {
        let w = world();
        let (status, approved) = w.approved(json!({ "title": "Untrue", "query": "Burial Untrue" })).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(approved["status"], "searching");
        assert!(w.app.hunts.snapshot().is_empty(), "no artist to hunt by");
        let wishes = w.app.wishlist.snapshot();
        assert_eq!(wishes.len(), 1);
        assert_eq!(approved["wishlist_id"].as_str(), Some(wishes[0].id.as_str()));
        assert_eq!(wishes[0].min_quality, MinQuality::Lossless, "never any quality");
        assert_eq!(wishes[0].added_by, "sam");
    }

    #[tokio::test]
    async fn approving_a_picked_copy_still_downloads_that_copy() {
        let w = world();
        let ask = json!({
            "title": "Untrue",
            "artist": "Burial",
            "query": "Burial Untrue",
            "download": {
                "username": "peer",
                "folder": "Music\\Untrue",
                "title": "Untrue",
                "parent": "Burial",
                "files": [{ "path": "Music\\Untrue\\01 Archangel.flac", "size": 1 }],
            },
        });
        // No Soulseek here, so the copy can't start: proof it went to that copy, not a hunt.
        let (status, answer) = w.approved(ask).await;
        assert_eq!(
            (status, answer["code"].as_str()),
            (StatusCode::SERVICE_UNAVAILABLE, Some("soulseek-not-configured"))
        );
        assert!(w.app.hunts.snapshot().is_empty());
        assert!(w.app.wishlist.snapshot().is_empty());
        assert_eq!(w.request().status, RequestStatus::Pending);
    }

    /// A listener's request never aims its copy at a library album: approving it adds
    /// an album, it doesn't let the asker retag one.
    #[tokio::test]
    async fn a_request_never_aims_at_a_library_album() {
        let w = world();
        let ask = json!({
            "title": "Untrue",
            "artist": "Burial",
            "query": "Burial Untrue",
            "download": {
                "username": "peer",
                "folder": "Music\\Untrue",
                "title": "Untrue",
                "parent": "Burial",
                "files": [{ "path": "Music\\Untrue\\01 Archangel.flac", "size": 1 }],
                "target_album": { "artist": "Burial", "album": "Untrue" },
            },
        });
        let (status, _) = w.call("POST", "/api/v1/requests", &w.sam, ask).await;
        assert_eq!(status, StatusCode::CREATED);
        let kept = w.request().download.unwrap();
        assert_eq!(kept.target_album, None);
    }
}
