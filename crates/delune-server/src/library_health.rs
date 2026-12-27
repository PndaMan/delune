//! Checking and tidying the library: albums split over several folders, tracks in an
//! album twice, and the trash that fixes (and replaced tracks) go to.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, FixAllRequest, HealthFinding, HealthFixRequest, HealthIgnoreRequest, HealthKind, LibraryHealth,
    LibraryJob, LibraryJobKind, TrashBatch,
};
use delune_library::health;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Background};
use crate::library_jobs::{self, Done, Failed, Item, Need, Plan};

/// How long replaced and removed files wait in the trash, from `days` in the server
/// settings.
#[must_use]
pub fn trash_age(days: u32) -> Duration {
    Duration::from_secs(u64::from(days) * 24 * 60 * 60)
}

/// The last checks, so a fix acts on exactly what someone was shown. Each runs in the
/// background: see [`crate::background`].
#[derive(Debug, Default)]
pub struct LastScan {
    pub(crate) health: Background<health::Scan>,
    /// Each album folder's facts from the last library check, so the next reads again
    /// only the folders that changed.
    pub(crate) health_cache: std::sync::Arc<health::Cache>,
    /// Fixes running in the background, and the last hour's.
    pub(crate) jobs: std::sync::Arc<crate::library_jobs::Jobs>,
    /// The last tags and covers check: each album and the fix it was shown.
    pub(crate) tags: Background<crate::tag_fixer::TagsCheck>,
    pub(crate) splits: Background<delune_library::splits::Scan>,
    /// The last storage measure, kept a while: it reads the size of every file.
    pub(crate) storage: std::sync::Mutex<Option<crate::storage::Measured>>,
    #[cfg(test)]
    pub(crate) test_counter: Background<u32>,
    /// Held while the library is measured, so one measure serves everyone waiting.
    pub(crate) measuring: tokio::sync::Mutex<()>,
    /// The last look for albums nobody plays.
    pub(crate) unplayed: std::sync::Mutex<Option<crate::unplayed::Found>>,
    /// Held while that look runs.
    pub(crate) finding: tokio::sync::Mutex<()>,
    /// What Fix all couldn't fix, by finding id: not offered again until the checks are run again by hand.
    left: std::sync::Mutex<std::collections::HashSet<String>>,
    /// Counts changes to the library, so a measure or look that started before one
    /// isn't kept as current.
    pub(crate) changes: std::sync::atomic::AtomicU64,
}

impl LastScan {
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn left_alone(&self) -> std::sync::MutexGuard<'_, std::collections::HashSet<String>> {
        self.left.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Fix all couldn't fix finding `id`.
    pub(crate) fn leave(&self, id: &str) {
        self.left_alone().insert(id.to_owned());
    }

    /// The findings Fix all couldn't fix.
    pub(crate) fn left(&self) -> std::collections::HashSet<String> {
        self.left_alone().clone()
    }

    /// Offer them again.
    pub(crate) fn forget_left(&self) {
        self.left_alone().clear();
    }

    /// The library changed: each check runs again when next asked for.
    pub(crate) fn changed(&self) {
        crate::storage::changed(self);
        crate::unplayed::changed(self);
        self.health.changed();
        self.tags.changed();
        self.splits.changed();
    }
}

pub(crate) fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

pub(crate) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Where ignored findings are kept.
const IGNORED: &str = "library-ignored";

pub(crate) fn ignored(app: &AppState) -> std::collections::BTreeSet<String> {
    app.db.load(IGNORED).unwrap_or_default()
}

fn finding(f: &health::Finding) -> HealthFinding {
    HealthFinding {
        id: f.id.clone(),
        key: f.key.clone(),
        kind: match f.kind {
            health::Kind::SplitAlbum => HealthKind::SplitAlbum,
            health::Kind::DuplicateTracks => HealthKind::DuplicateTracks,
            health::Kind::MixedAlbum => HealthKind::MixedAlbum,
            health::Kind::DuplicateAlbum => HealthKind::DuplicateAlbum,
            health::Kind::MixedQuality => HealthKind::MixedQuality,
        },
        folders: f.folders.clone(),
        duplicates: f.duplicates.clone(),
        files: count(f.files),
        album: f.album.as_ref().map(|a| a.album.clone()),
        album_artist: f.album.as_ref().and_then(|a| a.album_artist.clone()),
        retag: f.album.as_ref().map_or(0, |a| count(a.retag.len())),
        strays: f.album.as_ref().map(|a| a.strays.clone()).unwrap_or_default(),
        copies: f
            .copies
            .iter()
            .map(|c| delune_core::api::HealthCopy {
                folder: c.folder.clone(),
                quality: c.quality,
                quality_label: c.quality.map(|q| q.to_string()),
                tracks: count(c.tracks),
                bytes: c.bytes,
            })
            .collect(),
    }
}

/// Whether `user` may undo trash batch `id`: what it needs is what its fix needed, admin when it doesn't say.
pub(crate) fn may_undo(root: &std::path::Path, id: &str, user: &CurrentUser) -> bool {
    // RED: as before, anyone who may tidy may undo anything.
    let _ = (root, id);
    user.permissions.delete
}

fn trash(root: &std::path::Path, user: &CurrentUser) -> Vec<TrashBatch> {
    delune_library::trash::batches(root)
        .into_iter()
        .map(|b| TrashBatch {
            may_undo: may_undo(root, &b.id, user),
            id: b.id,
            created_at: b.created_at,
            label: b.label,
            changes: b
                .changes
                .into_iter()
                .map(|c| delune_core::api::TrashChange { kind: c.kind, path: c.path, to: c.to })
                .collect(),
        })
        .collect()
}

pub(crate) fn pick(app: &AppState) -> &Background<health::Scan> {
    &app.library_health.health
}

/// Start the library check when it's due (or `force`), in the background: folders read
/// four at a time, unchanged ones from the cache, albums held twice told first.
pub(crate) fn start_check(app: &AppState, root: std::path::PathBuf, force: bool) {
    background::start(app, pick, force, move |app| job(app, root.clone()));
}

async fn job(app: AppState, root: std::path::PathBuf) -> Result<health::Scan, String> {
    tokio::task::spawn_blocking(move || {
        background::readable(&root)?;
        let cache = app.library_health.health_cache.clone();
        Ok(health::scan_cached(&root, &cache, &|done, total| pick(&app).progress(done, total), &|found| {
            pick(&app).partial(health::Scan { findings: found, ..health::Scan::default() });
            crate::events::changed(&app, crate::events::Topic::Library);
        }))
    })
    .await
    .unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_owned()))
}

/// The last library check, starting a new one when it's due.
pub(crate) fn latest(app: &AppState) -> Option<health::Scan> {
    if let Some(root) = app.library.library_dir.clone() {
        start_check(app, root, false);
    }
    pick(app).snapshot().value
}

/// Findings the library check shows (none ignored), from its last result.
pub(crate) fn shown(app: &AppState) -> Vec<health::Finding> {
    latest(app).map(|scan| unignored(app, scan)).unwrap_or_default()
}

/// What `scan` found, without what someone chose to ignore.
pub(crate) fn unignored(app: &AppState, scan: health::Scan) -> Vec<health::Finding> {
    let skip = ignored(app);
    scan.findings.into_iter().filter(|f| !skip.contains(&f.key)).collect()
}

async fn report(app: &AppState, user: &CurrentUser, force: bool) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "check the library") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let scanned = {
        let root = root.clone();
        background::answer(app, pick, force, move |app| job(app, root.clone())).await
    };
    let asking = user.clone();
    let trash = tokio::task::spawn_blocking(move || trash(&root, &asking)).await.unwrap_or_default();
    let scan = scanned.value.unwrap_or_default();
    let skip = ignored(app);
    let shown: Vec<HealthFinding> = scan.findings.iter().filter(|f| !skip.contains(&f.key)).map(finding).collect();
    let partial: Vec<HealthFinding> = scanned
        .partial
        .map(|p| p.findings.iter().filter(|f| !skip.contains(&f.key)).map(finding).collect())
        .unwrap_or_default();
    Json(LibraryHealth {
        albums: count(scan.albums),
        tracks: count(scan.tracks),
        ignored: count(scan.findings.len() - shown.len()),
        findings: shown,
        trash,
        trash_days: app.server_settings.trash_days(),
        checking: scanned.checking,
        checked_at: scanned.at,
        progress: background::shown(scanned.progress),
        error: scanned.error,
        partial,
    })
    .into_response()
}

/// `GET /api/v1/library/health`: the last look over the library, checking again in the
/// background when it's old.
#[utoipa::path(
    get,
    operation_id = "library_health",
    path = "/api/v1/library/health",
    tag = "library",
    responses(
        (status = 200, description = "What was found", body = LibraryHealth),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn check(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, false).await
}

/// `POST /api/v1/library/health/check`: look the library over again now.
#[utoipa::path(
    post,
    operation_id = "library_health_recheck",
    path = "/api/v1/library/health/check",
    tag = "library",
    responses(
        (status = 200, description = "The last result, with a new check running", body = LibraryHealth),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn recheck(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, true).await
}

/// `POST /api/v1/library/health/fix`: fix one finding from the last check, in the
/// background. Files that go away move to the library's trash; the finished job names
/// the batch that undoes it.
#[utoipa::path(
    post,
    operation_id = "library_health_fix",
    path = "/api/v1/library/health/fix",
    tag = "library",
    request_body = HealthFixRequest,
    responses(
        (status = 202, description = "Fixing", body = LibraryJob),
        (status = 409, description = "Not in the latest check, or only flagged", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn fix(State(app): State<AppState>, user: CurrentUser, Json(request): Json<HealthFixRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    if app.library.library_dir.is_none() {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    }
    let found = pick(&app).snapshot().value.and_then(|scan| scan.findings.into_iter().find(|f| f.id == request.id));
    let Some(found) = found else {
        return error(StatusCode::CONFLICT, "changed", "That's not in the latest check.");
    };
    let item = Item::Health(found);
    if let Some(refused) = item.refusal() {
        return refused;
    }
    library_jobs::fix(&app, &user, LibraryJobKind::HealthFix, Need::Delete, vec![item])
}

/// Health findings a fix-all covers: the ones named (or every one shown), that a fix
/// changes (not mixed quality).
fn fixable(app: &AppState, ids: &[String]) -> Vec<Item> {
    shown(app)
        .into_iter()
        .filter(|f| f.kind != health::Kind::MixedQuality)
        .filter(|f| ids.is_empty() || ids.contains(&f.id))
        .map(Item::Health)
        .collect()
}

/// `POST /api/v1/library/health/fix-all`: fix these findings (none named: every one
/// shown) as one job with one trash batch.
#[utoipa::path(
    post,
    operation_id = "library_health_fix_all",
    path = "/api/v1/library/health/fix-all",
    tag = "library",
    request_body = FixAllRequest,
    responses(
        (status = 202, description = "Fixing", body = LibraryJob),
        (status = 400, description = "Not confirmed", body = ApiError),
        (status = 409, description = "Nothing to fix", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn fix_all(State(app): State<AppState>, user: CurrentUser, Json(request): Json<FixAllRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    if !request.confirm {
        return error(StatusCode::BAD_REQUEST, "confirm", "Confirm the fix: it changes these albums.");
    }
    let items = fixable(&app, &request.ids);
    library_jobs::fix(&app, &user, LibraryJobKind::HealthFixAll, Need::Delete, items)
}

/// `POST /api/v1/library/tidy`: Tidy all. Every album held twice, track held twice and
/// split album named (none named: every one listed) as one job with one trash batch.
/// Albums whose tags disagree are only for admins.
#[utoipa::path(
    post,
    operation_id = "library_tidy",
    path = "/api/v1/library/tidy",
    tag = "library",
    request_body = FixAllRequest,
    responses(
        (status = 202, description = "Tidying", body = LibraryJob),
        (status = 400, description = "Not confirmed", body = ApiError),
        (status = 409, description = "Nothing to tidy", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn tidy(State(app): State<AppState>, user: CurrentUser, Json(request): Json<FixAllRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    if !request.confirm {
        return error(StatusCode::BAD_REQUEST, "confirm", "Confirm Tidy all: it changes these albums.");
    }
    let mut items = fixable(&app, &request.ids);
    let tags = crate::split_albums::tag_items(&app, &request.ids);
    let mut need = Need::Delete;
    if !tags.is_empty() {
        if !user.admin && !request.ids.is_empty() {
            return error(StatusCode::FORBIDDEN, "not-allowed", "Only an admin can fix split albums.");
        }
        if user.admin {
            // Retag first: a merge after would change the tracks a retag was checked on.
            items.splice(0..0, tags);
            // Undoing it is for admins too.
            need = Need::Admin;
        }
    }
    library_jobs::fix(&app, &user, LibraryJobKind::Tidy, need, items)
}

/// `POST /api/v1/library/health/ignore`: stop showing a finding, for good.
#[utoipa::path(
    post,
    operation_id = "library_health_ignore",
    path = "/api/v1/library/health/ignore",
    tag = "library",
    request_body = HealthIgnoreRequest,
    responses(
        (status = 204, description = "Ignored"),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn ignore(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(request): Json<HealthIgnoreRequest>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    let mut keys = ignored(&app);
    if !request.key.is_empty() && keys.len() < 10_000 {
        keys.insert(request.key);
    }
    app.db.save(IGNORED, &keys);
    crate::events::changed(&app, crate::events::Topic::Library);
    StatusCode::NO_CONTENT.into_response()
}

/// `DELETE /api/v1/library/health/ignore`: show every ignored finding again.
#[utoipa::path(
    delete,
    operation_id = "library_health_unignore",
    path = "/api/v1/library/health/ignore",
    tag = "library",
    responses(
        (status = 204, description = "Nothing is ignored now"),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn unignore(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    app.db.save(IGNORED, &std::collections::BTreeSet::<String>::new());
    crate::events::changed(&app, crate::events::Topic::Library);
    StatusCode::NO_CONTENT.into_response()
}

/// `POST /api/v1/library/trash/{id}/restore`: put a batch back, in the background.
/// Putting back a batch that's already back changes nothing and ends done.
#[utoipa::path(
    post,
    operation_id = "library_trash_restore",
    path = "/api/v1/library/trash/{id}/restore",
    tag = "library",
    params(("id" = String, Path)),
    responses(
        (status = 202, description = "Putting back", body = LibraryJob),
        (status = 400, description = "Not a batch name", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn restore(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "restore from the trash") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
        return error(StatusCode::BAD_REQUEST, "restore-failed", "That's not a batch in the trash.");
    }
    // Undo needs what the fix needed; a batch that doesn't say (from before this was noted) is for admins. One that's
    // gone has nothing left to undo.
    let present = root.join(delune_library::trash::DIR).join(&id).is_dir();
    if present && !may_undo(&root, &id, &user) {
        return error(StatusCode::FORBIDDEN, "not-allowed", "Only an admin can undo that.");
    }
    let label = delune_library::trash::batches(&root)
        .into_iter()
        .find(|b| b.id == id)
        .and_then(|b| b.label)
        .map_or_else(|| "Put back changes".to_owned(), |l| format!("Undid: {l}"));
    let plan = Plan { kind: LibraryJobKind::TrashRestore, need: Need::Delete, label, items: vec![id.clone()] };
    library_jobs::start(&app, &user, plan, move |progress| async move {
        let app = progress.app_state();
        let (batch, holding) = (id.clone(), progress.clone());
        let restored = tokio::task::spawn_blocking(move || {
            // The library stays this job's until the files are back, even past its limit.
            let _holding = holding;
            library_jobs::writing(&root);
            let touched = touched_by(&root, &batch);
            delune_library::tidy::undo(&root, &batch).map(|left| (left, touched))
        })
        .await;
        match restored {
            Ok(Ok((left, touched))) => {
                pick(&app).forget();
                after_change_in(&app, &touched);
                Ok(Done { fixed: 1, batch: Some(id), left, ..Done::default() })
            }
            Ok(Err(e)) => Err(Failed::new("restore-failed", e.to_string())),
            Err(_) => Err(Failed::new("restore-failed", "Restoring stopped unexpectedly.")),
        }
    })
}

/// The album folders a trash batch changed, library-relative.
fn touched_by(root: &std::path::Path, batch: &str) -> Vec<String> {
    let mut folders: Vec<String> = delune_library::trash::batches(root)
        .into_iter()
        .filter(|b| b.id == batch)
        .flat_map(|b| b.changes)
        .flat_map(|c| [Some(c.path), c.to])
        .flatten()
        .filter_map(|p| std::path::Path::new(&p).parent().map(|d| d.to_string_lossy().into_owned()))
        .collect();
    folders.sort();
    folders.dedup();
    folders
}

/// The library changed in these folders (library-relative): they're read again on the
/// next check, whatever their files say, and every check runs again when next asked for.
pub(crate) fn after_change_in(app: &AppState, folders: &[String]) {
    if let Some(root) = &app.library.library_dir {
        app.library_health.health_cache.forget(root, folders.iter().map(String::as_str));
    }
    after_change(app);
}

pub(crate) fn after_change(app: &AppState) {
    app.library_cache.clear();
    app.library_health.changed();
    crate::sharing::refresh(app);
    let app = app.clone();
    tokio::spawn(async move { crate::finishing::rescan(&app).await });
}
