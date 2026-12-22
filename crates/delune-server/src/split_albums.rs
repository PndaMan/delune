//! Split albums: albums Navidrome shows as several, because their tracks disagree on
//! album-level tags. Anyone who may tidy the library sees them and each fix as a dry
//! run; only an admin may apply one, and only by confirming it.
//!
//! A fix rewrites exactly the tags its dry run lists, on exactly those tracks. The old
//! tags are saved in a trash batch first, so restoring the batch undoes it. Nothing is
//! moved or deleted.

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    AlbumTag, ApiError, LibrarySplits, SplitBlocked, SplitFileChange, SplitFinding, SplitFixRequest, SplitFixed,
    SplitTagChange,
};
use delune_library::album_tags::Field;
use delune_library::splits;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Background};
use crate::library_health::{after_change, count, error};

fn pick(app: &AppState) -> &Background<splits::Scan> {
    &app.library_health.splits
}

const fn tag(field: Field) -> AlbumTag {
    match field {
        Field::Album => AlbumTag::Album,
        Field::AlbumArtist => AlbumTag::AlbumArtist,
        Field::AlbumArtistSort => AlbumTag::AlbumArtistSort,
        Field::Date => AlbumTag::Date,
        Field::ReleaseDate => AlbumTag::ReleaseDate,
        Field::OriginalDate => AlbumTag::OriginalDate,
        Field::Year => AlbumTag::Year,
        Field::ReleaseId => AlbumTag::ReleaseId,
        Field::ReleaseGroupId => AlbumTag::ReleaseGroupId,
        Field::ReleaseArtistId => AlbumTag::ReleaseArtistId,
        Field::ReleaseType => AlbumTag::ReleaseType,
        Field::Version => AlbumTag::Version,
        Field::Label => AlbumTag::Label,
        Field::Catalog => AlbumTag::Catalog,
        Field::DiscTotal => AlbumTag::DiscTotal,
        Field::Advisory => AlbumTag::Advisory,
    }
}

fn shown(f: &splits::Finding) -> SplitFinding {
    SplitFinding {
        id: f.id.clone(),
        artist: f.artist.clone(),
        album: f.album.clone(),
        folders: f.folders.clone(),
        tracks: count(f.files.len()),
        pieces: count(f.pieces),
        differs: f.differs.iter().copied().map(tag).collect(),
        blocked: f.blocked.map(|b| match b {
            splits::Blocked::OtherAlbum => SplitBlocked::OtherAlbum,
            splits::Blocked::Copies => SplitBlocked::Copies,
            splits::Blocked::TooBig => SplitBlocked::TooBig,
        }),
        changes: f
            .changes
            .iter()
            .map(|c| SplitFileChange {
                file: c.file.clone(),
                changes: c
                    .changes
                    .iter()
                    .map(|t| SplitTagChange { tag: tag(t.field), from: t.from.clone(), to: t.to.clone() })
                    .collect(),
            })
            .collect(),
    }
}

async fn report(app: &AppState, user: &CurrentUser, force: bool) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "check the library") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let scanned = background::answer(app, pick, force, move |app| {
        let root = root.clone();
        async move {
            tokio::task::spawn_blocking(move || {
                background::readable(&root)?;
                Ok(splits::scan_with(&root, &|done, total| pick(&app).progress(done, total)))
            })
            .await
            .unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_owned()))
        }
    })
    .await;
    let scan = scanned.value.unwrap_or_default();
    Json(LibrarySplits {
        albums: count(scan.albums),
        tracks: count(scan.tracks),
        findings: scan.findings.iter().map(shown).collect(),
        checking: scanned.checking,
        checked_at: scanned.at,
        progress: background::shown(scanned.progress),
        error: scanned.error,
    })
    .into_response()
}

/// `GET /api/v1/library/splits`: albums Navidrome shows as several, each with its fix
/// as a dry run. Only reads; an old result is checked again in the background.
#[utoipa::path(
    get,
    operation_id = "library_splits",
    path = "/api/v1/library/splits",
    tag = "library",
    responses(
        (status = 200, description = "What was found, and each fix as a dry run", body = LibrarySplits),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn check(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, false).await
}

/// `POST /api/v1/library/splits/check`: check again now.
#[utoipa::path(
    post,
    operation_id = "library_splits_recheck",
    path = "/api/v1/library/splits/check",
    tag = "library",
    responses(
        (status = 200, description = "The last result, with a new check running", body = LibrarySplits),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn recheck(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, true).await
}

/// `POST /api/v1/library/splits/fix`: make one split album one album again, exactly as
/// its dry run said. Admins only, and only with `confirm: true`.
#[utoipa::path(
    post,
    operation_id = "library_splits_fix",
    path = "/api/v1/library/splits/fix",
    tag = "library",
    request_body = SplitFixRequest,
    responses(
        (status = 200, description = "Fixed", body = SplitFixed),
        (status = 400, description = "Not confirmed", body = ApiError),
        (status = 409, description = "The album changed since the check, or can't be fixed here", body = ApiError),
        (status = 403, description = "Not an admin", body = ApiError),
    ),
)]
pub async fn fix(State(app): State<AppState>, user: CurrentUser, Json(request): Json<SplitFixRequest>) -> Response {
    // Rewriting tags across the library is for admins, whatever else someone may do.
    if !user.admin {
        return error(StatusCode::FORBIDDEN, "not-allowed", "Only an admin can fix split albums.");
    }
    if !request.confirm {
        return error(StatusCode::BAD_REQUEST, "confirm", "Confirm the fix: it rewrites these tracks' tags.");
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let found = pick(&app).snapshot().value.and_then(|scan| scan.findings.into_iter().find(|f| f.id == request.id));
    let Some(found) = found else {
        return error(StatusCode::CONFLICT, "changed", "That's not in the latest check. Check again first.");
    };
    let result = tokio::task::spawn_blocking(move || splits::apply(&root, &found)).await;
    let applied = match result {
        Ok(Ok(applied)) => applied,
        Ok(Err(splits::ApplyError::Failed(e))) => {
            tracing::warn!(error = %e, "a split album fix failed and was undone");
            return error(StatusCode::CONFLICT, "fix-failed", &format!("That didn't work, and nothing changed: {e}"));
        }
        Ok(Err(e @ splits::ApplyError::Blocked)) => return error(StatusCode::CONFLICT, "blocked", &e.to_string()),
        Ok(Err(e @ splits::ApplyError::Changed)) => return error(StatusCode::CONFLICT, "changed", &e.to_string()),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "fix-failed", "The fix stopped unexpectedly."),
    };
    pick(&app).update(|scan| scan.findings.retain(|f| f.id != request.id));
    tracing::info!(by = %user.username, retagged = applied.retagged, batch = %applied.batch, "made a split album one album");
    after_change(&app);
    Json(SplitFixed { retagged: count(applied.retagged), batch: applied.batch, backup: applied.backup }).into_response()
}
