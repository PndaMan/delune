//! Split albums: albums Navidrome shows as several, because their tracks disagree on
//! album-level tags. Anyone who may tidy the library sees them and each fix as a dry
//! run; only an admin may apply one, and only by confirming it. The one exception: a
//! split that delune's own imports made since self-healing started joins by itself,
//! with the same fix and the same trash batch (see [`crate::self_heal`]).
//!
//! A fix rewrites exactly the tags its dry run lists, on exactly those tracks. The old
//! tags are saved in a trash batch first, so restoring the batch undoes it. Nothing is
//! moved or deleted.

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    AlbumTag, ApiError, FixAllRequest, LibraryJob, LibraryJobKind, LibrarySplits, SplitBlocked, SplitFileChange,
    SplitFinding, SplitFixRequest, SplitKind, SplitOrder, SplitPlan, SplitTagChange,
};
use delune_library::album_tags::Field;
use delune_library::{health, splits};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Background};
use crate::library_health::{count, error};
use crate::library_jobs::{self, Item, Need};

pub(crate) fn pick(app: &AppState) -> &Background<splits::Scan> {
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
        Field::Disc => AlbumTag::Disc,
        Field::Track => AlbumTag::Track,
        Field::TrackTotal => AlbumTag::TrackTotal,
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
            splits::Blocked::NoAlbumArtist => SplitBlocked::NoAlbumArtist,
            splits::Blocked::Crowded => SplitBlocked::Crowded,
        }),
        changes: changes(&f.changes),
        kind: SplitKind::Tags,
        into: f.into.clone(),
        extra: f.extra.clone(),
        asks: f.asks,
        spellings: f.spellings.clone(),
        plans: f
            .plans
            .iter()
            .map(|p| SplitPlan { spelling: p.spelling.clone(), into: p.into.clone(), changes: changes(&p.changes) })
            .collect(),
        orders: f
            .orders
            .iter()
            .map(|o| SplitOrder {
                after: o.after.clone(),
                first: o.first.clone(),
                keep: o.keep.clone(),
                into: o.into.clone(),
                changes: changes(&o.changes),
            })
            .collect(),
    }
}

fn changes(changes: &[splits::FileChange]) -> Vec<SplitFileChange> {
    changes
        .iter()
        .map(|c| SplitFileChange {
            file: c.file.clone(),
            changes: c
                .changes
                .iter()
                .map(|t| SplitTagChange { tag: tag(t.field), from: t.from.clone(), to: t.to.clone() })
                .collect(),
        })
        .collect()
}

/// A folder split or mixed album from the library check, as a split album: the same
/// problem to the person looking (one album shown as several), fixed by moving or
/// retagging its tracks.
fn from_health(root: &std::path::Path, f: &health::Finding) -> SplitFinding {
    let first = f.folders.first().map(String::as_str).unwrap_or_default();
    let (folder_artist, folder_album) = first.split_once('/').unwrap_or((first, first));
    let kind = if f.kind == health::Kind::SplitAlbum { SplitKind::Folders } else { SplitKind::Mixed };
    SplitFinding {
        id: f.id.clone(),
        artist: f.album.as_ref().and_then(|a| a.album_artist.clone()).unwrap_or_else(|| folder_artist.to_owned()),
        album: f.album.as_ref().map_or_else(|| folder_album.to_owned(), |a| a.album.clone()),
        folders: f.folders.clone(),
        tracks: count(f.files),
        pieces: count(f.folders.len().max(2)),
        differs: Vec::new(),
        blocked: if f.files > health::MAX_FIX_FILES {
            Some(SplitBlocked::TooBig)
        } else if stuck(root, f) {
            Some(SplitBlocked::OtherAlbum)
        } else if health::is_crowded(root, f) {
            Some(SplitBlocked::Crowded)
        } else {
            None
        },
        changes: Vec::new(),
        kind,
        into: None,
        extra: Vec::new(),
        asks: false,
        spellings: Vec::new(),
        plans: Vec::new(),
        orders: Vec::new(),
    }
}

/// A mixed album whose only fix is tracks of another album with no folder to go to: shown with why, not a fix that
/// would refuse.
fn stuck(root: &std::path::Path, f: &health::Finding) -> bool {
    let (Some(album), Some(folder)) = (&f.album, f.folders.first()) else { return false };
    f.kind == health::Kind::MixedAlbum
        && album.retag.is_empty()
        && !album.strays.is_empty()
        && delune_library::tidy::homeless(root, &root.join(folder)).len() == album.strays.len()
}

/// Folder splits and mixed albums from the library check that Split albums' own check
/// doesn't already list.
fn health_splits(app: &AppState, tags: &[splits::Finding]) -> Vec<health::Finding> {
    unlisted(crate::library_health::shown(app), tags)
}

/// The folder splits and mixed albums among `found` that aren't in `tags` already. A mixed album stays even so when
/// the one listed can't be fixed because another album's tracks are mixed in: it's the one that says which, and why.
pub(crate) fn unlisted(found: Vec<health::Finding>, tags: &[splits::Finding]) -> Vec<health::Finding> {
    let listed: std::collections::HashSet<&String> = tags.iter().flat_map(|f| &f.folders).collect();
    let mixed_in: std::collections::HashSet<&String> =
        tags.iter().filter(|f| f.blocked == Some(splits::Blocked::OtherAlbum)).flat_map(|f| &f.folders).collect();
    found
        .into_iter()
        .filter(|f| matches!(f.kind, health::Kind::SplitAlbum | health::Kind::MixedAlbum))
        .filter(|f| {
            (f.kind == health::Kind::MixedAlbum && f.folders.iter().all(|d| mixed_in.contains(d)))
                || !f.folders.iter().any(|d| listed.contains(d))
        })
        .collect()
}

/// Every split album listed, as fix jobs take them: the named ones (none named: all).
fn items(app: &AppState, ids: &[String]) -> Vec<Item> {
    let tags = pick(app).snapshot().value.map(|s| s.findings).unwrap_or_default();
    let wanted = |id: &String| ids.is_empty() || ids.contains(id);
    let folders = health_splits(app, &tags).into_iter().filter(|f| wanted(&f.id)).map(Item::Health);
    tags.into_iter()
        .filter(|f| f.blocked.is_none() && !f.asks && f.spellings.is_empty() && wanted(&f.id))
        .map(Item::Split)
        .chain(folders)
        .collect()
}

/// Albums whose tags disagree, named (none named: all), for Tidy all.
pub(crate) fn tag_items(app: &AppState, ids: &[String]) -> Vec<Item> {
    items(app, ids).into_iter().filter(|i| matches!(i, Item::Split(_))).collect()
}

/// When delune first imported into each library folder: the diary's never-pruned
/// record and the download jobs still kept, whichever is earlier. Split albums goes by
/// this, never a file's modified time, to tell which of two spellings came first.
pub(crate) fn imports(app: &AppState) -> splits::Imports {
    let mut out = app.diaries.import_times();
    for job in app.downloads.list() {
        if let (Some(folder), Some(at)) = (job.imported_to, job.imported_at) {
            let when = out.entry(folder).or_insert(at);
            *when = (*when).min(at);
        }
    }
    out
}

async fn job(app: AppState, root: std::path::PathBuf) -> Result<splits::Scan, String> {
    let imports = imports(&app);
    tokio::task::spawn_blocking(move || {
        background::readable(&root)?;
        Ok(splits::scan_known(&root, &imports, &|done, total| pick(&app).progress(done, total)))
    })
    .await
    .unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_owned()))
}

/// Start the check when it's due (or `force`), in the background.
pub(crate) fn start_check(app: &AppState, root: std::path::PathBuf, force: bool) {
    background::start(app, pick, force, move |app| job(app, root.clone()));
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
    let scan = scanned.value.unwrap_or_default();
    let folders = health_splits(app, &scan.findings);
    Json(LibrarySplits {
        albums: count(scan.albums),
        tracks: count(scan.tracks),
        findings: scan.findings.iter().map(shown).chain(folders.iter().map(|f| from_health(&root, f))).collect(),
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

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct RecheckQuery {
    /// Check only this album again, by itself.
    id: Option<String>,
}

/// `POST /api/v1/library/splits/check`: check again now; with `?id=`, just that album,
/// which leaves the list when it's one album now.
#[utoipa::path(
    post,
    operation_id = "library_splits_recheck",
    path = "/api/v1/library/splits/check",
    tag = "library",
    params(RecheckQuery),
    responses(
        (status = 200, description = "The last result, with a new check running", body = LibrarySplits),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn recheck(State(app): State<AppState>, user: CurrentUser, Query(query): Query<RecheckQuery>) -> Response {
    let Some(id) = query.id else { return report(&app, &user, true).await };
    if let Some(denied) = user.refuse_unless(|p| p.delete, "check the library") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let tagged = pick(&app).snapshot().value.and_then(|s| s.findings.into_iter().find(|f| f.id == id));
    let folder = crate::library_health::shown(&app).into_iter().find(|f| f.id == id);
    let fresh = tokio::task::spawn_blocking(move || {
        let tagged = tagged.map(|f| (f.id.clone(), splits::recheck(&root, &f), f.folders));
        (tagged, folder.map(|f| (health::still(&root, &f), f)))
    })
    .await
    .unwrap_or_default();
    match fresh {
        (Some((old, None, folders)), _) => {
            pick(&app).update(|scan| scan.findings.retain(|f| f.id != old));
            // One album now: what the library check said about its folder is checked again too.
            app.library_health
                .health
                .update(|scan| scan.findings.retain(|f| !f.folders.iter().any(|d| folders.contains(d))));
            crate::library_health::after_change_in(&app, &folders);
        }
        (Some((old, Some(now), _)), _) => pick(&app).update(|scan| {
            scan.findings.retain(|f| f.id != old);
            scan.findings.push(now);
        }),
        (None, Some((false, gone))) => {
            app.library_health.health.update(|scan| scan.findings.retain(|f| f.id != gone.id));
            // Checked again in full in the background: it comes back if it's still split.
            crate::library_health::after_change_in(&app, &gone.folders);
        }
        _ => {}
    }
    report(&app, &user, false).await
}

/// `POST /api/v1/library/splits/fix`: make one split album one album again, exactly as
/// its dry run said, in the background. Admins only, and only with `confirm: true`.
#[utoipa::path(
    post,
    operation_id = "library_splits_fix",
    path = "/api/v1/library/splits/fix",
    tag = "library",
    request_body = SplitFixRequest,
    responses(
        (status = 202, description = "Fixing", body = LibraryJob),
        (status = 400, description = "Not confirmed, or no name picked of its spellings", body = ApiError),
        (status = 409, description = "Not in the latest check, or can't be fixed here", body = ApiError),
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
    let mut tags = pick(&app).snapshot().value.and_then(|scan| scan.findings.into_iter().find(|f| f.id == request.id));
    if let Some(finding) = tags.as_mut().filter(|f| !f.spellings.is_empty()) {
        // Spelt two ways with nothing to tell which is right: the person picks.
        match request.keep.clone().filter(|k| finding.spellings.contains(k)) {
            Some(keep) => finding.keep = Some(keep),
            None => return error(StatusCode::BAD_REQUEST, "choose", "Pick which name it keeps."),
        }
    }
    if let Some(after) = request.after {
        // Crowded: the person says which piece goes after the other, and where the
        // pieces' names differ, which name it keeps.
        let keep = request.keep.clone();
        match tags.as_mut().filter(|f| f.orders.iter().any(|o| o.after == after && o.keep == keep)) {
            Some(finding) => {
                finding.after = Some(after);
                finding.keep = keep;
            }
            None => return error(StatusCode::CONFLICT, "changed", "That's not in the latest check."),
        }
    }
    let item = tags.map(Item::Split).or_else(|| {
        let listed = pick(&app).snapshot().value.map(|s| s.findings).unwrap_or_default();
        health_splits(&app, &listed).into_iter().find(|f| f.id == request.id).map(Item::Health)
    });
    let Some(item) = item else {
        return error(StatusCode::CONFLICT, "changed", "That's not in the latest check.");
    };
    if let Some(refused) = item.refusal() {
        return refused;
    }
    library_jobs::fix(&app, &user, LibraryJobKind::SplitFix, Need::Admin, vec![item])
}

/// `POST /api/v1/library/splits/fix-all`: make every split album listed (or the ones
/// named) one album again, as one job with one trash batch. Admins only, confirmed.
#[utoipa::path(
    post,
    operation_id = "library_splits_fix_all",
    path = "/api/v1/library/splits/fix-all",
    tag = "library",
    request_body = FixAllRequest,
    responses(
        (status = 202, description = "Fixing", body = LibraryJob),
        (status = 400, description = "Not confirmed", body = ApiError),
        (status = 409, description = "Nothing to fix", body = ApiError),
        (status = 403, description = "Not an admin", body = ApiError),
    ),
)]
pub async fn fix_all(State(app): State<AppState>, user: CurrentUser, Json(request): Json<FixAllRequest>) -> Response {
    if !user.admin {
        return error(StatusCode::FORBIDDEN, "not-allowed", "Only an admin can fix split albums.");
    }
    if !request.confirm {
        return error(StatusCode::BAD_REQUEST, "confirm", "Confirm the fix: it rewrites these albums' tags.");
    }
    let items = items(&app, &request.ids);
    library_jobs::fix(&app, &user, LibraryJobKind::SplitFixAll, Need::Admin, items)
}
