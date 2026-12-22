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
    ApiError, HealthFinding, HealthFixRequest, HealthFixed, HealthIgnoreRequest, HealthKind, LibraryHealth, TrashBatch,
    TrashRestored,
};
use delune_library::health;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Background};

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
    /// Counts changes to the library, so a measure or look that started before one
    /// isn't kept as current.
    pub(crate) changes: std::sync::atomic::AtomicU64,
}

impl LastScan {
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(std::sync::atomic::Ordering::SeqCst)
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

fn ignored(app: &AppState) -> std::collections::BTreeSet<String> {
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

fn trash(root: &std::path::Path) -> Vec<TrashBatch> {
    delune_library::trash::batches(root)
        .into_iter()
        .map(|b| TrashBatch {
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

fn pick(app: &AppState) -> &Background<health::Scan> {
    &app.library_health.health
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
        background::answer(app, pick, force, move |app| {
            let root = root.clone();
            async move {
                tokio::task::spawn_blocking(move || {
                    background::readable(&root)?;
                    Ok(health::scan_with(&root, &|done, total| pick(&app).progress(done, total)))
                })
                .await
                .unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_owned()))
            }
        })
        .await
    };
    let trash = tokio::task::spawn_blocking(move || trash(&root)).await.unwrap_or_default();
    let scan = scanned.value.unwrap_or_default();
    let skip = ignored(app);
    let shown: Vec<HealthFinding> = scan.findings.iter().filter(|f| !skip.contains(&f.key)).map(finding).collect();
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

/// `POST /api/v1/library/health/fix`: fix one finding from the last check. Files that
/// go away move to the library's trash; the answer names the batch that undoes it.
#[utoipa::path(
    post,
    operation_id = "library_health_fix",
    path = "/api/v1/library/health/fix",
    tag = "library",
    request_body = HealthFixRequest,
    responses(
        (status = 200, description = "Fixed", body = HealthFixed),
        (status = 409, description = "The library changed since the check", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn fix(State(app): State<AppState>, user: CurrentUser, Json(request): Json<HealthFixRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let found = pick(&app).snapshot().value.and_then(|scan| scan.findings.into_iter().find(|f| f.id == request.id));
    let Some(found) = found else {
        return error(StatusCode::CONFLICT, "changed", "That's not in the latest check. Check again first.");
    };
    let kept = root.join(&found.folders[0]);
    let result = tokio::task::spawn_blocking(move || health::fix(&root, &found)).await;
    let fixed = match result {
        Ok(Ok(fixed)) => fixed,
        Ok(Err(health::FixError::Io(e))) => {
            tracing::warn!(error = %e, "a library fix failed and was undone");
            return error(StatusCode::CONFLICT, "fix-failed", &format!("That didn't work, and nothing changed: {e}."));
        }
        Ok(Err(e @ health::FixError::FlagOnly)) => return error(StatusCode::CONFLICT, "flag-only", &e.to_string()),
        Ok(Err(e)) => return error(StatusCode::CONFLICT, "changed", &e.to_string()),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "fix-failed", "The fix stopped unexpectedly."),
    };
    pick(&app).update(|scan| scan.findings.retain(|f| f.id != request.id));
    tracing::info!(by = %user.username, moved = fixed.moved, trashed = fixed.trashed, batch = %fixed.batch, "tidied the library");
    // The album that's left gets artwork, whichever copy had it.
    let app2 = app.clone();
    tokio::spawn(async move {
        crate::finishing::cover_folder(&app2, &kept).await;
        after_change(&app2);
    });
    Json(HealthFixed {
        moved: count(fixed.moved),
        trashed: count(fixed.trashed),
        retagged: count(fixed.retagged),
        batch: fixed.batch,
    })
    .into_response()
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
    StatusCode::NO_CONTENT.into_response()
}

/// `POST /api/v1/library/trash/{id}/restore`: put a batch back.
#[utoipa::path(
    post,
    operation_id = "library_trash_restore",
    path = "/api/v1/library/trash/{id}/restore",
    tag = "library",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "Put back", body = TrashRestored),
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
    let result = tokio::task::spawn_blocking(move || delune_library::tidy::undo(&root, &id)).await;
    match result {
        Ok(Ok(left)) => {
            pick(&app).forget();
            after_change(&app);
            Json(TrashRestored { left }).into_response()
        }
        Ok(Err(e)) => error(StatusCode::BAD_REQUEST, "restore-failed", &e.to_string()),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "restore-failed", "Restoring stopped unexpectedly."),
    }
}

pub(crate) fn after_change(app: &AppState) {
    app.library_cache.clear();
    app.library_health.changed();
    crate::sharing::refresh(app);
    let app = app.clone();
    tokio::spawn(async move { crate::finishing::rescan(&app).await });
}
