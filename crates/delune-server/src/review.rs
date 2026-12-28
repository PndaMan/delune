//! Review and import.
//!
//! When a download job finishes, [`check`] inspects and verifies every staged file
//! and plans where each will land in the library. The review screen shows that
//! report; approving it calls [`import()`], which moves the files and asks Navidrome
//! to rescan. Nothing reaches the library any other way (ADR 0005).

use std::path::{Path, PathBuf};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, ImportResult, JobStatus, PutAfter, ReviewReport, ReviewState, ReviewTrack};
use delune_library::import::{self, Plan, ReleaseContext, StagedTrack};
use delune_library::{NamingOptions, Template, album_check, inspect, verify};

use crate::AppState;
use crate::accounts::CurrentUser;

/// Import settings, from the server configuration.
#[derive(Debug, Clone)]
pub struct LibrarySettings {
    /// The music folder Navidrome scans. Without it, reviews work but importing doesn't.
    pub library_dir: Option<PathBuf>,
    pub template: Template,
    pub options: NamingOptions,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            library_dir: None,
            template: Template::parse(DEFAULT_TEMPLATE).expect("default template is valid"),
            options: NamingOptions::default(),
        }
    }
}

pub const DEFAULT_TEMPLATE: &str = "{album_artist}/[{year} - ]{album}/{track} - {title}";

/// The outcome of checking a job: the report shown to people, and the plan used
/// if they approve it.
#[derive(Debug, Clone)]
pub struct Checked {
    pub report: ReviewReport,
    pub plan: Plan,
}

const AUDIO: &[&str] = &["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga"];
const IMAGES: &[&str] = &["jpg", "jpeg", "png", "webp"];

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

/// Inspect, verify and plan the files in `staging`. CPU- and disk-heavy; call it
/// from a blocking thread.
pub fn check(staging: &Path, context: &ReleaseContext, settings: &LibrarySettings) -> std::io::Result<Checked> {
    let mut audio: Vec<PathBuf> = Vec::new();
    let mut images: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(staging)? {
        let path = entry?.path();
        let ext = extension(&path);
        if AUDIO.contains(&ext.as_str()) {
            audio.push(path);
        } else if IMAGES.contains(&ext.as_str()) {
            images.push(path);
        }
    }
    audio.sort();

    let mut staged = Vec::new();
    let mut findings = Vec::new();
    let mut unreadable = Vec::new();
    for path in &audio {
        match examine(path) {
            Ok((track, verification, problem)) => {
                staged.push(track);
                findings.push((verification, problem));
            }
            Err(message) => unreadable.push(format!(
                "{} couldn't be read and won't be imported ({message}).",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
        }
    }

    let plan = match &settings.library_dir {
        Some(root) => import::plan_in(root, &staged, &images, context, &settings.template, &settings.options),
        None => import::plan(&staged, &images, context, &settings.template, &settings.options),
    };
    let conflicts = match &settings.library_dir {
        Some(root) => import::conflicts(&plan, root)
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.strip_prefix(root).unwrap_or(&p).display().to_string())
            .collect(),
        None => Vec::new(),
    };

    let tracks: Vec<ReviewTrack> = plan
        .tracks
        .iter()
        .zip(&staged)
        .zip(&findings)
        .map(|((planned, track), (verification, problem))| ReviewTrack {
            file: track.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            destination: planned.destination.clone(),
            title: planned.fields.title.clone(),
            artist: planned.fields.artist.clone(),
            track: planned.fields.track,
            disc: planned.fields.disc,
            quality: Some(track.info.quality),
            quality_label: Some(track.info.quality.to_string()),
            duration_secs: Some(track.info.duration_secs),
            cutoff_hz: verification.as_ref().and_then(|v| v.cutoff_hz),
            suspect_transcode: verification.as_ref().is_some_and(|v| v.suspect_transcode),
            problem: problem.clone(),
            replaces: planned
                .replaces
                .as_ref()
                .map(|r| r.quality.map_or_else(|| "an unknown quality".to_owned(), |q| q.to_string())),
            skipped: planned.skip,
        })
        .collect();

    let mut warnings = plan.warnings.clone();
    warnings.extend(unreadable);

    let blocked_reason = blocked_reason(settings, &tracks, &conflicts, plan.crowded);

    let first = plan.tracks.first().map(|t| &t.fields);
    let report = ReviewReport {
        album_artist: first.map(|f| f.album_artist.clone()).unwrap_or_default(),
        album: first.map_or_else(|| context.album.clone(), |f| f.album.clone()),
        year: first.and_then(|f| f.year),
        cover: plan.cover.as_ref().map(|(_, destination)| destination.clone()),
        tracks,
        warnings,
        conflicts,
        library_dir: settings.library_dir.as_ref().map(|p| p.display().to_string()),
        blocked_reason,
        faults: Vec::new(),
        maybe_rest_of: None,
        put_after: None,
    };
    Ok(Checked { report, plan })
}

/// Where these tracks would go put after the album `context` joins, for tracks that
/// joining it as they are would crowd: `None` when that would crowd it too.
#[must_use]
pub fn put_after(staging: &Path, context: &ReleaseContext, settings: &LibrarySettings) -> Option<PutAfter> {
    let folder = context.existing.as_ref()?.folder.clone();
    if context.after {
        return None;
    }
    let after = ReleaseContext { after: true, ..context.clone() };
    let plan = check(staging, &after, settings).ok()?.plan;
    if plan.crowded {
        return None;
    }
    let numbers = plan.tracks.iter().filter(|t| !t.skip).map(|t| t.fields.track);
    let (first, last) = (numbers.clone().min()?, numbers.max()?);
    Some(PutAfter { folder, first, last })
}

/// How a review's reason for blocking starts when the album's faults are the reason,
/// so accepting them can lift it.
pub const FAULTS_BLOCK: &str = "This isn't the whole album at one quality";

/// What a download is checked against as an album.
#[derive(Debug, Clone, Copy)]
pub struct Album<'a> {
    /// The release's tracklist, empty when unknown.
    pub expected: &'a [album_check::ExpectedTrack],
    /// Tracks of it the library already has, which count as there.
    pub had: &'a [album_check::OfferedTrack],
    /// An album hunt's download, which must be the whole release: missing tracks
    /// are always a fault, however few arrived ([`album_check::album_faults`]).
    pub whole: bool,
}

/// Check the tracks against the release's tracklist and list what's wrong with them
/// as an album. Unless someone accepted them, faults block importing.
pub fn apply_faults(checked: &mut Checked, album: &Album<'_>, accepted: bool) {
    let report = &mut checked.report;
    let mut tracks: Vec<album_check::OfferedTrack> = report
        .tracks
        .iter()
        .map(|t| album_check::OfferedTrack {
            title: t.title.clone(),
            number: Some(t.track).filter(|n| *n > 0),
            disc: Some(t.disc).filter(|d| *d > 0),
            duration_secs: t.duration_secs,
            quality: t.quality,
        })
        .collect();
    tracks.extend_from_slice(album.had);
    let damaged = report.tracks.iter().filter(|t| t.problem.is_some() && !t.suspect_transcode).count();
    let mut faults = album_check::album_faults(album.expected, &tracks, damaged, album.whole);
    let converted = report.tracks.iter().filter(|t| t.suspect_transcode).count();
    if converted > 0 {
        faults.push(if converted == 1 {
            "1 file looks converted from a lossy copy".to_owned()
        } else {
            format!("{converted} files look converted from a lossy copy")
        });
    }
    if !faults.is_empty() && !accepted && report.blocked_reason.is_none() {
        report.blocked_reason = Some(format!("{FAULTS_BLOCK}. Accept what's wrong to import it anyway."));
    }
    report.faults = faults;
}

/// A fetch must hold exactly the album's `expected` tracks: any other count is a
/// fault, which blocks importing unless someone accepted it.
pub fn apply_track_count(checked: &mut Checked, expected: usize, accepted: bool) {
    let report = &mut checked.report;
    let got = report.tracks.len();
    if expected == 0 || got == expected {
        return;
    }
    report.faults.push(if got < expected {
        format!("Got {got} of {expected} tracks")
    } else {
        format!("Got {got} tracks, expected {expected}")
    });
    if !accepted && report.blocked_reason.is_none() {
        report.blocked_reason = Some(format!("{FAULTS_BLOCK}. Accept what's wrong to import it anyway."));
    }
}

/// The library has part of an album by this name, in `folder`, and these share none of
/// its songs, with nothing to show they're one release: the rest of it, or another album.
/// A fault, so it waits for someone to look: joined to `folder` ([`join`]), or accepted,
/// in as an album of its own.
pub fn apply_unsure_rest(checked: &mut Checked, folder: &str, accepted: bool) {
    let report = &mut checked.report;
    report.faults.push(format!("Maybe the rest of {folder}, maybe another album"));
    report.maybe_rest_of = Some(folder.to_owned());
    if !accepted && report.blocked_reason.is_none() {
        report.blocked_reason = Some(format!("{FAULTS_BLOCK}. Accept what's wrong to import it anyway."));
    }
}

/// Lossy files are a fault: delune keeps and shares lossless music only. Unless
/// someone accepted them, they block importing like any other fault.
pub fn apply_lossless_only(checked: &mut Checked, accepted: bool) {
    let report = &mut checked.report;
    let lossy =
        report.tracks.iter().filter(|t| !t.skipped && !t.quality.is_some_and(|q| q.codec.is_lossless())).count();
    if lossy == 0 {
        return;
    }
    report.faults.push(if lossy == 1 {
        "1 file isn't lossless".to_owned()
    } else {
        format!("{lossy} files aren't lossless")
    });
    if !accepted && report.blocked_reason.is_none() {
        report.blocked_reason = Some(format!("{FAULTS_BLOCK}. Accept what's wrong to import it anyway."));
    }
}

/// Whether a checked download may go into the library with nobody looking: nothing
/// blocks it (faults do, unless someone accepted them), no file needs a look, and
/// every file is lossless.
fn imports_itself(report: &ReviewReport) -> bool {
    report.blocked_reason.is_none()
        && report.conflicts.is_empty()
        && report
            .tracks
            .iter()
            .filter(|t| !t.skipped)
            .all(|t| !t.suspect_transcode && t.problem.is_none() && t.quality.is_some_and(|q| q.codec.is_lossless()))
}

/// Inspect and verify one audio file, describing anything wrong with it.
fn examine(path: &Path) -> Result<(StagedTrack, Option<verify::Verification>, Option<String>), String> {
    let info = inspect::inspect(path).map_err(|e| e.to_string())?;
    let verification = verify::verify(path, info.quality.codec.is_lossless());
    let problem = match &verification {
        Err(error) => Some(format!("Won't play: {error}")),
        Ok(v) if v.decode_errors > 0 => {
            Some(format!("{} damaged sections; this copy will skip or click", v.decode_errors))
        }
        Ok(v) if f64::from(info.duration_secs) - v.decoded_secs > 2.0 => {
            Some("The file is shorter than its header says; the download may be incomplete".into())
        }
        Ok(v) if v.suspect_transcode => Some(format!(
            "Sound stops at {} kHz, which usually means it was converted from a lossy file",
            v.cutoff_hz.unwrap_or(0) / 1000
        )),
        Ok(_) => None,
    };
    Ok((StagedTrack { path: path.to_owned(), info }, verification.ok(), problem))
}

fn blocked_reason(
    settings: &LibrarySettings,
    tracks: &[ReviewTrack],
    conflicts: &[String],
    crowded: bool,
) -> Option<String> {
    let unplayable = tracks
        .iter()
        .filter(|t| !t.skipped && t.problem.as_deref().is_some_and(|p| p.starts_with("Won't play")))
        .count();
    if settings.library_dir.is_none() {
        Some(
            "No library folder is configured. Start the server with DELUNE_LIBRARY_DIR set to your music folder."
                .into(),
        )
    } else if tracks.is_empty() {
        Some("There are no playable audio files to import.".into())
    } else if tracks.iter().all(|t| t.skipped) {
        Some("Your library already has all of these in the same or better quality.".into())
    } else if !conflicts.is_empty() {
        Some(format!("{} of these files already exist in your library.", conflicts.len()))
    } else if unplayable > 0 {
        Some(format!("{unplayable} file(s) won't play. Download a different copy instead."))
    } else if crowded {
        Some(delune_library::import::CROWDED.into())
    } else {
        None
    }
}

/// `GET /api/v1/downloads/{id}/review`
#[utoipa::path(
    get,
    operation_id = "review_report",
    path = "/api/v1/downloads/{id}/review",
    tag = "review",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ReviewReport),
        (status = 202, description = "Still checking the files", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn report(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if !app.downloads.owner(&id).is_some_and(|owner| user.can_see(owner.as_deref())) {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    }
    let Some((status, review, checked)) = app.downloads.review(&id) else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    match (review, checked) {
        (ReviewState::Ready, Some(checked)) => Json(checked.report).into_response(),
        (ReviewState::Failed, _) => {
            error(StatusCode::INTERNAL_SERVER_ERROR, "review-failed", "The files couldn't be checked.")
        }
        _ if status == JobStatus::Imported => {
            error(StatusCode::GONE, "already-imported", "This release is already in your library.")
        }
        _ => error(StatusCode::ACCEPTED, "not-ready", "Still checking the files."),
    }
}

/// `POST /api/v1/downloads/{id}/accept-faults`: import this album despite what's wrong with it.
#[utoipa::path(
    post,
    operation_id = "review_accept_faults",
    path = "/api/v1/downloads/{id}/accept-faults",
    tag = "review",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ReviewReport),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn accept_faults(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let Some(owner) = app.downloads.owner(&id).filter(|owner| user.can_see(owner.as_deref())) else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    // Accepting what's wrong is half of importing, so it takes the same permission.
    let own = owner.as_deref() == Some(user.username.as_str());
    if !(user.permissions.approve || (own && user.can_import)) {
        return error(
            StatusCode::FORBIDDEN,
            "needs-approval",
            "An admin needs to approve this before it goes into the library.",
        );
    }
    app.downloads.accept_faults(&id);
    crate::events::changed(&app, crate::events::Topic::Downloads);
    match app.downloads.review(&id) {
        Some((_, ReviewState::Ready, Some(checked))) => Json(checked.report).into_response(),
        _ => error(StatusCode::CONFLICT, "not-ready", "Still checking the files."),
    }
}

/// `POST /api/v1/downloads/{id}/join`: these songs are the rest of the album the review
/// says they may be the rest of. Checks them again as part of it and returns the review;
/// importing is a separate step.
#[utoipa::path(
    post,
    operation_id = "review_join",
    path = "/api/v1/downloads/{id}/join",
    tag = "review",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ReviewReport),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Nothing to join, or can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn join(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let Some(owner) = app.downloads.owner(&id).filter(|owner| user.can_see(owner.as_deref())) else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    // Saying where it goes is half of importing, so it takes the same permission.
    let own = owner.as_deref() == Some(user.username.as_str());
    if !(user.permissions.approve || (own && user.can_import)) {
        return error(
            StatusCode::FORBIDDEN,
            "needs-approval",
            "An admin needs to approve this before it goes into the library.",
        );
    }
    let folder = match app.downloads.review(&id) {
        Some((JobStatus::Ready, ReviewState::Ready, Some(checked))) => checked.report.maybe_rest_of,
        _ => return error(StatusCode::CONFLICT, "not-ready", "Still checking the files."),
    };
    let Some(folder) = folder else {
        return error(StatusCode::CONFLICT, "nothing-to-join", "These songs aren't waiting to join an album.");
    };
    app.downloads.join_to(&id, &folder);
    crate::downloads::check_again(&app, &id).await;
    // Joined, two songs would share a track: refused, and it waits as it was, to import
    // as its own album or be put after the album.
    let crowded = matches!(app.downloads.review(&id),
        Some((_, _, Some(checked))) if checked.report.maybe_rest_of.is_some() && checked.report.put_after.is_some());
    if crowded {
        app.downloads.unjoin(&id);
    }
    crate::events::changed(&app, crate::events::Topic::Downloads);
    if crowded {
        return error(StatusCode::CONFLICT, "crowded", import::CROWDED);
    }
    match app.downloads.review(&id) {
        Some((_, ReviewState::Ready, Some(checked))) => Json(checked.report).into_response(),
        _ => error(StatusCode::CONFLICT, "not-ready", "Still checking the files."),
    }
}

/// `POST /api/v1/downloads/{id}/put-after`: these songs go after the album the review
/// says joining would crowd, numbered on from its last track. Checks them again as part
/// of it and returns the review; importing is a separate step.
#[utoipa::path(
    post,
    operation_id = "review_put_after",
    path = "/api/v1/downloads/{id}/put-after",
    tag = "review",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ReviewReport),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Nothing to put after, or can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn put_after_album(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let Some(owner) = app.downloads.owner(&id).filter(|owner| user.can_see(owner.as_deref())) else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    let own = owner.as_deref() == Some(user.username.as_str());
    if !(user.permissions.approve || (own && user.can_import)) {
        return error(
            StatusCode::FORBIDDEN,
            "needs-approval",
            "An admin needs to approve this before it goes into the library.",
        );
    }
    let offer = match app.downloads.review(&id) {
        Some((JobStatus::Ready, ReviewState::Ready, Some(checked))) => checked.report.put_after,
        _ => return error(StatusCode::CONFLICT, "not-ready", "Still checking the files."),
    };
    let Some(offer) = offer else {
        return error(StatusCode::CONFLICT, "nothing-to-put-after", "These songs don't need putting after an album.");
    };
    app.downloads.put_after(&id, &offer.folder);
    crate::downloads::check_again(&app, &id).await;
    crate::events::changed(&app, crate::events::Topic::Downloads);
    match app.downloads.review(&id) {
        Some((_, ReviewState::Ready, Some(checked))) => Json(checked.report).into_response(),
        _ => error(StatusCode::CONFLICT, "not-ready", "Still checking the files."),
    }
}

/// `POST /api/v1/downloads/{id}/import`
#[utoipa::path(
    post,
    operation_id = "review_import",
    path = "/api/v1/downloads/{id}/import",
    tag = "review",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ImportResult),
        (status = 202, description = "Waiting for a library fix; it goes in after", body = delune_core::api::ImportResult),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn import(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let Some(owner) = app.downloads.owner(&id).filter(|owner| user.can_see(owner.as_deref())) else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    let own = owner.as_deref() == Some(user.username.as_str());
    if !(user.permissions.approve || (own && user.can_import)) {
        return error(
            StatusCode::FORBIDDEN,
            "needs-approval",
            "An admin needs to approve this before it goes into the library.",
        );
    }
    // This tap's answer is what stands now, not why an earlier one didn't go in.
    app.downloads.clear_import_error(&id);
    if let Some(_turn) = app.library_health.jobs.try_turn() {
        return match import_now(&app, &id, &user.username, owner.as_deref()).await {
            Ok(result) => Json(result).into_response(),
            Err(response) => *response,
        };
    }
    // A library fix holds the library, maybe for a long while: answer now, and import
    // once it's done. The job stays `ready`, marked `import_queued`, until it's in.
    if let Err(refused) = importable(&app, &id) {
        return *refused;
    }
    if app.downloads.queue_import(&id, &user.username) {
        let (later, actor) = (app.clone(), user.username.clone());
        tokio::spawn(async move { import_queued(&later, &id, &actor, owner.as_deref()).await });
        crate::events::changed(&app, crate::events::Topic::Downloads);
    }
    let waiting = ImportResult { imported: 0, folder: String::new(), scan_started: false, queued: true };
    (StatusCode::ACCEPTED, Json(waiting)).into_response()
}

/// Import download `id`, which was waiting for a library fix, once the library is
/// free. If it can't go in, the job says why and `actor` hears.
async fn import_queued(app: &AppState, id: &str, actor: &str, owner: Option<&str>) {
    let rechecks = app.downloads.import_rechecks(id);
    let failed = match import_job(app, id, actor, owner).await {
        Ok(_) => None,
        // The library changed under it: it's being checked again, and goes in after if
        // that check still allows it (see `resume_import`). Still waiting meanwhile.
        Err(_) if app.downloads.import_rechecks(id) != rechecks => {
            tracing::info!(%id, "a waiting import is checked again first; it carries on after");
            return;
        }
        Err(refused) => Some(reason(*refused).await),
    };
    queued_import_done(app, id, actor, failed);
}

/// An import still waiting once its job was checked again (after a restart, or after
/// the library changed under it): it goes in now if that check still allows it. If
/// not, the job says what the check found.
pub(crate) async fn resume_import(app: &AppState, id: &str, actor: &str) {
    let owner = app.downloads.owner(id).flatten();
    if let Err(refused) = importable(app, id) {
        let why = reason(*refused).await;
        return queued_import_done(app, id, actor, Some(why));
    }
    tracing::info!(%id, "carrying on with a waiting import, checked again");
    import_queued(app, id, actor, owner.as_deref()).await;
}

/// Whether `actor` may import a download `owner` started, as their rights stand now.
fn may_import(app: &AppState, actor: &str, owner: Option<&str>) -> bool {
    let own = owner == Some(actor);
    app.accounts.person(actor).is_some_and(|p| p.permissions.approve || (own && p.can_import))
}

/// A waiting import is over: in, or not and why. Someone else may have imported it
/// meanwhile, which isn't a failure.
fn queued_import_done(app: &AppState, id: &str, actor: &str, failed: Option<String>) {
    let job = app.downloads.get(id);
    let failed = failed.filter(|_| job.as_ref().is_some_and(|j| j.status != JobStatus::Imported));
    if let (Some(why), Some(job)) = (&failed, job) {
        tracing::warn!(%id, %why, "an import that waited for the library didn't go in; it's still in Review");
        // Nothing failed to download: it waits in Review, for a look.
        let kind = delune_core::api::NotificationKind::ReviewReady;
        app.notifications.notify(actor, kind, job.title, Some(why.clone()), "/review");
    }
    // Said last, so whoever sees it stop waiting also finds the reason and the notice.
    app.downloads.unqueue_import(id, failed);
    crate::events::changed(app, crate::events::Topic::Downloads);
}

/// What a refusal says, as the app would show it.
async fn reason(refused: Response) -> String {
    let body = axum::body::to_bytes(refused.into_body(), 64 * 1024).await.unwrap_or_default();
    serde_json::from_slice::<delune_core::api::ApiError>(&body)
        .map_or_else(|_| "It couldn't go into the library.".to_owned(), |e| e.message)
}

/// Why download `id` can't be imported as it stands, before waiting for the library.
fn importable(app: &AppState, id: &str) -> Result<(), Box<Response>> {
    let fail = |status, code: &str, message: &str| Err(Box::new(error(status, code, message)));
    let Some((status, _, Some(checked))) = app.downloads.review(id) else {
        return fail(StatusCode::CONFLICT, "not-ready", "This download isn't ready for import yet.");
    };
    if status != JobStatus::Ready {
        return fail(StatusCode::CONFLICT, "not-ready", "Only finished downloads can be imported.");
    }
    if let Some(reason) = &checked.report.blocked_reason {
        return fail(StatusCode::CONFLICT, "blocked", reason);
    }
    if app.library.library_dir.is_none() {
        return fail(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    }
    Ok(())
}

/// Import a checked download into the library as `actor`, telling its owner if that's
/// someone else, once the library is free. Artwork, lyrics and the Navidrome rescan
/// follow in the background.
async fn import_job(app: &AppState, id: &str, actor: &str, owner: Option<&str>) -> Result<ImportResult, Box<Response>> {
    // Imports and library fixes take turns: two at once could import one album twice, or
    // move the copy an upgrade replaces from under it. What's ready is read after the wait.
    let _turn = app.library_health.jobs.turn().await;
    // Rights can change while it waits: whoever asked must still exist and still may.
    if !may_import(app, actor, owner) {
        return Err(Box::new(error(StatusCode::FORBIDDEN, "needs-approval", "You can't import this any more.")));
    }
    import_now(app, id, actor, owner).await
}

/// [`import_job`], with the library's turn already held.
async fn import_now(app: &AppState, id: &str, actor: &str, owner: Option<&str>) -> Result<ImportResult, Box<Response>> {
    let fail = |status, code: &str, message: &str| Box::new(error(status, code, message));
    let Some((status, _, Some(checked))) = app.downloads.review(id) else {
        return Err(fail(StatusCode::CONFLICT, "not-ready", "This download isn't ready for import yet."));
    };
    if status != JobStatus::Ready {
        return Err(fail(StatusCode::CONFLICT, "not-ready", "Only finished downloads can be imported."));
    }
    if let Some(reason) = &checked.report.blocked_reason {
        return Err(fail(StatusCode::CONFLICT, "blocked", reason));
    }
    let Some(root) = app.library.library_dir.clone() else {
        return Err(fail(StatusCode::CONFLICT, "no-library", "No library folder is configured."));
    };

    // Checked against a library that has changed since (a fix moved the copy it
    // replaces, someone else's copy arrived): importing now could leave two copies, so
    // it's checked again first.
    let changed_since = tokio::task::spawn_blocking({
        let (plan, root) = (checked.plan.clone(), root.clone());
        move || library_changed(&plan, &root)
    })
    .await
    .unwrap_or(true);
    if changed_since {
        // An import that waited for the library goes in after that check, if it still may.
        app.downloads.import_after_recheck(id);
        if let Some(job) = app.downloads.get(id) {
            crate::downloads::recheck(app, &job);
        }
        return Err(fail(
            StatusCode::CONFLICT,
            "library-changed",
            "The library changed since this was checked. Checking it again.",
        ));
    }

    let plan = checked.plan.clone();
    let result = tokio::task::spawn_blocking({
        let root = root.clone();
        move || {
            // The ratings on the copies being replaced are the library's own: they stay.
            let ratings = replaced_ratings(&plan, &root);
            import::execute(&plan, &root).map(|imported| (imported, ratings))
        }
    })
    .await;
    let (imported, ratings) = match result {
        Ok(Ok(done)) => done,
        Ok(Err(e)) => return Err(fail(StatusCode::CONFLICT, "import-failed", &format!("Import stopped: {e}."))),
        Err(_) => return Err(fail(StatusCode::INTERNAL_SERVER_ERROR, "import-failed", "Import stopped unexpectedly.")),
    };

    forget_their_ratings(app, id, &root, &checked.plan).await;
    keep_our_ratings(app, &root, ratings).await;

    // The import itself gave every track of the album one set of album tags, and
    // checked the folder shows as one album: see `import::execute`.
    app.library_health.changed();
    app.library_cache.clear();
    // Share what just arrived.
    crate::sharing::refresh(app);
    let staging = crate::downloads::staging_dir(&app.data_dir, id);
    let _ = tokio::fs::remove_dir_all(&staging).await;

    let folder = checked
        .plan
        .tracks
        .iter()
        .find(|t| !t.skip)
        .and_then(|t| t.destination.rsplit_once('/').map(|(dir, _)| dir.to_owned()))
        .unwrap_or_default();
    app.downloads.mark_imported(id, &folder);
    crate::events::changed(app, crate::events::Topic::Downloads);
    // A Navidrome playlist made from the playlist this hunt came from gets the new songs.
    // So do saved playlists with its album.
    if let Some(hunt) = app.downloads.get(id).and_then(|job| job.hunt_id).and_then(|hunt| app.hunts.get(&hunt)) {
        crate::mirrors::after_import(app, &hunt.requested_by, hunt.playlist.as_deref(), &hunt.artist, &hunt.album);
    }
    tell_arrival(app, &checked.report, actor, owner);
    // Logged in the diary of whoever it was for.
    crate::diary::imported(app, owner.unwrap_or(actor), &checked.report.album_artist, &checked.report.album);
    // Artwork, lyrics and the rescan happen in the background.
    let finishing = checked
        .plan
        .tracks
        .iter()
        .filter(|t| !t.skip)
        .map(|t| crate::finishing::Imported {
            path: root.join(&t.destination),
            title: t.fields.title.clone(),
            artist: t.fields.artist.clone(),
        })
        .collect();
    let cover = checked.plan.cover.as_ref().map(|(_, relative)| root.join(relative));
    let album = crate::finishing::AlbumName {
        artist: checked.report.album_artist.clone(),
        title: checked.report.album.clone(),
    };
    crate::finishing::finish(app, finishing, cover, album);
    let scan_started = app.navidrome.is_some();
    tracing::info!(%id, files = imported.len(), %folder, scan_started, "imported into the library");
    Ok(ImportResult {
        imported: u32::try_from(imported.len()).unwrap_or(u32::MAX),
        folder,
        scan_started,
        queued: false,
    })
}

/// Ratings in downloaded files are whoever shared them's, not ours: a Soulseek
/// download's are taken out (and nothing else), and no file delune imported fills
/// Navidrome's ratings.
async fn forget_their_ratings(app: &AppState, id: &str, root: &Path, plan: &Plan) {
    let arrived: Vec<String> = plan.tracks.iter().filter(|t| !t.skip).map(|t| t.destination.clone()).collect();
    if app.downloads.get(id).is_some_and(|job| !crate::downloads::is_external(&job)) {
        let (root, files) = (root.to_owned(), arrived.clone());
        let stripped = tokio::task::spawn_blocking(move || {
            files.iter().filter(|f| delune_library::rating::strip(&root.join(f)).unwrap_or(false)).count()
        })
        .await
        .unwrap_or(0);
        if stripped > 0 {
            tracing::info!(%id, stripped, "took the sharer's ratings out of the files");
        }
    }
    app.diaries.imported_into(arrived.iter().filter_map(|f| f.rsplit_once('/').map(|(dir, _)| dir.to_owned())));
}

/// Whether the library at `root` has moved on from `plan`: a file it would write is
/// taken, a copy it replaces or a track it renumbers is gone.
fn library_changed(plan: &Plan, root: &Path) -> bool {
    let gone = |relative: &str| !root.join(relative).exists();
    import::conflicts(plan, root).map_or(true, |c| !c.is_empty())
        || plan.tracks.iter().filter(|t| !t.skip).filter_map(|t| t.replaces.as_ref()).any(|r| gone(&r.file))
        || plan.renumber.iter().any(|r| gone(&r.from))
}

/// The stars on each copy `plan` replaces, by where its better copy goes.
fn replaced_ratings(plan: &Plan, root: &Path) -> Vec<(String, u8)> {
    plan.tracks
        .iter()
        .filter(|t| !t.skip)
        .filter_map(|t| {
            let old = t.replaces.as_ref()?;
            let stars = delune_library::rating::read(&root.join(&old.file)).ok().flatten()?;
            Some((t.destination.clone(), stars))
        })
        .collect()
}

/// A better copy takes the rating of the one it replaced (and only that field), and
/// counts as the library's own for the ratings sync, unlike the rest of a download.
async fn keep_our_ratings(app: &AppState, root: &Path, ratings: Vec<(String, u8)>) {
    if ratings.is_empty() {
        return;
    }
    let root = root.to_owned();
    let kept = tokio::task::spawn_blocking(move || {
        ratings
            .into_iter()
            .filter(|(file, stars)| delune_library::rating::replace(&root.join(file), *stars).is_ok())
            .map(|(file, _)| file)
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    tracing::info!(kept = kept.len(), "kept the ratings of the copies an upgrade replaced");
    app.diaries.rated_by_us(kept);
}

/// An album reached the library: tell only the people it's for. Whoever's download it
/// was hears unless they imported it themselves (by hand or automatically), and people
/// following the artist hear; nobody else does, and an automatic import says nothing
/// about itself.
fn tell_arrival(app: &AppState, report: &ReviewReport, actor: &str, owner: Option<&str>) {
    if let Some(owner) = owner.filter(|o| *o != actor) {
        app.notifications.notify_about(
            owner,
            delune_core::api::NotificationKind::Imported,
            report.album.clone(),
            Some(format!("Added by {actor}")),
            "/review",
            crate::notifications::About::album(Some(&report.album_artist), &report.album).by(actor),
        );
    }
    for follower in app.automation.followers(&report.album_artist) {
        if follower == actor || Some(follower.as_str()) == owner {
            continue;
        }
        app.notifications.notify_about(
            &follower,
            delune_core::api::NotificationKind::Imported,
            report.album.clone(),
            Some(format!("New from {}", report.album_artist)),
            "/library",
            crate::notifications::About::album(Some(&report.album_artist), &report.album),
        );
    }
}

/// A download just passed its checks. If nothing about it needs a look, it goes
/// straight into the library when it belongs to someone who approves imports, or is
/// music someone with "Import without approval" added themselves. Everyone else's,
/// and anything flagged or lossy, waits in Review.
pub async fn auto_import(app: &AppState, id: &str) {
    let Some(owner) = app.downloads.owner(id).flatten() else { return };
    let upload = app.downloads.get(id).is_some_and(|job| crate::uploads::is_upload(&job));
    let trusted =
        app.accounts.person(&owner).is_some_and(|p| p.permissions.approve || (upload && p.permissions.skip_approval));
    if !trusted {
        return;
    }
    let Some((JobStatus::Ready, _, Some(checked))) = app.downloads.review(id) else { return };
    if !imports_itself(&checked.report) {
        tracing::info!(%id, "left for review: something about it needs a look");
        return;
    }
    // Better copies replace library files by themselves only of the very same edition,
    // or of the album the download was for.
    let replaces = checked.plan.tracks.iter().any(|t| !t.skip && t.replaces.is_some());
    let certain = checked.plan.joins_target
        || app.library.library_dir.as_deref().is_some_and(|root| import::replaces_same_edition(&checked.plan, root));
    if replaces && !certain {
        tracing::info!(%id, "left for review: it replaces tracks of what may be another edition");
        return;
    }
    // Nobody did this by hand, so it notifies nobody about itself: the owner already
    // heard it finished downloading.
    if let Ok(result) = import_job(app, id, &owner, Some(&owner)).await {
        tracing::info!(%id, folder = %result.folder, "imported automatically for an admin");
    } else {
        tracing::warn!(%id, "automatic import didn't work; it's waiting in Review");
    }
}

/// A downloaded file that `user` may see, by its file name in the job.
fn staged_file(app: &AppState, user: &CurrentUser, id: &str, name: &str) -> Result<PathBuf, Box<Response>> {
    let missing = || Box::new(error(StatusCode::NOT_FOUND, "no-such-file", "That file isn't in this download."));
    let job = app.downloads.list().into_iter().find(|j| j.id == id && user.can_see(j.requested_by.as_deref()));
    let Some(job) = job else { return Err(missing()) };
    // Only names the job lists, so nothing outside its folder can be asked for.
    if job.status == JobStatus::Imported || !job.files.iter().any(|f| f.name == name) {
        return Err(missing());
    }
    let path = crate::downloads::staging_dir(&app.data_dir, id).join(name);
    if path.is_file() { Ok(path) } else { Err(missing()) }
}

/// `GET /api/v1/downloads/{id}/files/{name}`: play a downloaded file before importing it.
#[utoipa::path(
    get,
    operation_id = "review_play",
    path = "/api/v1/downloads/{id}/files/{name}",
    tag = "review",
    params(("id" = String, Path), ("name" = String, Path, description = "The file's name in the download")),
    responses(
        (status = 200, description = "The file; ranges are supported", content_type = "audio/*"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn play(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath((id, name)): UrlPath<(String, String)>,
    request: axum::extract::Request,
) -> Response {
    use tower::ServiceExt as _;
    let path = match staged_file(&app, &user, &id, &name) {
        Ok(path) => path,
        Err(response) => return *response,
    };
    let mime = match extension(&path).as_str() {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" | "alac" | "aac" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg; codecs=opus",
        "wav" => "audio/wav",
        "aif" | "aiff" => "audio/aiff",
        _ => "application/octet-stream",
    };
    match tower_http::services::ServeFile::new(&path).oneshot(request).await {
        Ok(response) => {
            let mut response = response.into_response();
            response.headers_mut().insert(axum::http::header::CONTENT_TYPE, axum::http::HeaderValue::from_static(mime));
            response
        }
        // Serving a file never fails here: its errors become responses.
        Err(never) => match never {},
    }
}

/// `GET /api/v1/downloads/{id}/files/{name}/spectrogram`: the file's frequencies over time, as a PNG.
#[utoipa::path(
    get,
    operation_id = "review_spectrogram",
    path = "/api/v1/downloads/{id}/files/{name}/spectrogram",
    tag = "review",
    params(("id" = String, Path), ("name" = String, Path, description = "The file's name in the download")),
    responses(
        (status = 200, description = "A PNG", content_type = "image/png"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn spectrogram(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath((id, name)): UrlPath<(String, String)>,
) -> Response {
    let path = match staged_file(&app, &user, &id, &name) {
        Ok(path) => path,
        Err(response) => return *response,
    };
    let cache_dir = app.data_dir.join("cache").join("spectrograms");
    let key = {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        name.hash(&mut hasher);
        std::fs::metadata(&path).ok().and_then(|m| m.len().into()).hash(&mut hasher);
        format!("{id}-{:016x}.png", hasher.finish())
    };
    let cached = cache_dir.join(&key);
    let image = if let Ok(bytes) = tokio::fs::read(&cached).await {
        bytes
    } else {
        let rendered = tokio::task::spawn_blocking(move || delune_library::spectrogram::render(&path, 900, 320)).await;
        match rendered {
            Ok(Ok(bytes)) => {
                let _ = tokio::fs::create_dir_all(&cache_dir).await;
                let _ = tokio::fs::write(&cached, &bytes).await;
                bytes
            }
            Ok(Err(e)) => {
                return error(StatusCode::UNPROCESSABLE_ENTITY, "undecodable", &capitalise(&e.to_string()));
            }
            Err(_) => {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "render-failed", "Couldn't draw the spectrogram.");
            }
        }
    };
    (
        [(axum::http::header::CONTENT_TYPE, "image/png"), (axum::http::header::CACHE_CONTROL, "private, max-age=3600")],
        image,
    )
        .into_response()
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

#[cfg(test)]
mod upgrade_tests;

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write as _;
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    /// One second of 16-bit mono silence, as a WAV file.
    fn wav(path: &std::path::Path) {
        let (rate, samples) = (44_100u32, 44_100u32);
        let mut file = std::fs::File::create(path).unwrap();
        let data = samples * 2;
        let mut header = Vec::new();
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(36 + data).to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes()); // PCM
        header.extend_from_slice(&1u16.to_le_bytes()); // mono
        header.extend_from_slice(&rate.to_le_bytes());
        header.extend_from_slice(&(rate * 2).to_le_bytes());
        header.extend_from_slice(&2u16.to_le_bytes());
        header.extend_from_slice(&16u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&data.to_le_bytes());
        file.write_all(&header).unwrap();
        file.write_all(&vec![0u8; data as usize]).unwrap();
    }

    /// Tag a WAV from [`wav`] as song `n` of the made-up album the join tests use.
    fn tag_wav(path: &std::path::Path, n: u32, title: &str, year: &str) {
        tag_wav_as(path, n, title, year, "Glass Orchard");
    }

    fn tag_wav_as(path: &std::path::Path, n: u32, title: &str, year: &str, album: &str) {
        use lofty::file::TaggedFileExt as _;
        use lofty::prelude::{Accessor as _, ItemKey, TagExt as _};
        use lofty::tag::{Tag, TagType};
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title(title.to_owned());
        tag.set_artist("Velvet Harbor".to_owned());
        tag.set_album(album.to_owned());
        tag.set_track(n);
        tag.insert_text(ItemKey::AlbumArtist, "Velvet Harbor".to_owned());
        tag.insert_text(ItemKey::RecordingDate, year.to_owned());
        tag.save_to_path(path, lofty::config::WriteOptions::default()).unwrap();
        let read = lofty::read_from_path(path).unwrap();
        assert!(read.tag(TagType::Id3v2).is_some(), "tagged");
    }

    /// A checked download of these tracks of a twelve-track album, A to L.
    pub(crate) fn checked_with(titles: &[&str]) -> Checked {
        let quality = delune_core::Quality::lossless(delune_core::Codec::Flac, 16, 44_100);
        let tracks = titles
            .iter()
            .map(|t| {
                let n = u32::from(t.as_bytes()[0] - b'A' + 1);
                ReviewTrack {
                    file: format!("{t}.flac"),
                    destination: format!("X/Y/{t}.flac"),
                    title: (*t).into(),
                    artist: "X".into(),
                    track: n,
                    disc: 1,
                    quality: Some(quality),
                    quality_label: Some(quality.to_string()),
                    duration_secs: Some(200),
                    cutoff_hz: None,
                    suspect_transcode: false,
                    problem: None,
                    replaces: None,
                    skipped: false,
                }
            })
            .collect();
        Checked {
            report: ReviewReport {
                album_artist: "X".into(),
                album: "Y".into(),
                year: None,
                tracks,
                cover: None,
                warnings: Vec::new(),
                conflicts: Vec::new(),
                library_dir: Some("/music".into()),
                blocked_reason: None,
                faults: Vec::new(),
                maybe_rest_of: None,
                put_after: None,
            },
            plan: delune_library::import::Plan {
                tracks: Vec::new(),
                cover: None,
                warnings: Vec::new(),
                renumber: Vec::new(),
                retag: false,
                joins_target: false,
                crowded: false,
                track_total: None,
            },
        }
    }

    pub(crate) fn twelve() -> Vec<album_check::ExpectedTrack> {
        ('A'..='L')
            .zip(1..)
            .map(|(t, position)| album_check::ExpectedTrack {
                disc: 1,
                position,
                title: t.to_string(),
                duration_secs: Some(200),
            })
            .collect()
    }

    #[test]
    fn a_hunts_download_missing_tracks_is_blocked() {
        fn hunt<'a>(release: &'a [album_check::ExpectedTrack], had: &'a [album_check::OfferedTrack]) -> Album<'a> {
            Album { expected: release, had, whole: true }
        }
        let release = twelve();
        let mut three = checked_with(&["A", "B", "C"]);
        apply_faults(&mut three, &hunt(&release, &[]), false);
        assert_eq!(three.report.faults, vec!["Missing 9 tracks: D, E, F and 6 more".to_owned()]);
        assert!(three.report.blocked_reason.as_deref().is_some_and(|r| r.starts_with(FAULTS_BLOCK)));

        let mut chosen = checked_with(&["A", "B", "C"]);
        apply_faults(&mut chosen, &Album { whole: false, ..hunt(&release, &[]) }, false);
        assert!(chosen.report.faults.is_empty(), "a manual download of a few songs is fine");

        // Joining the library's copy: what it has counts, but the rest must come.
        let library: Vec<album_check::OfferedTrack> = ["D", "E", "F", "G", "H", "I", "J", "K"]
            .iter()
            .map(|t| album_check::OfferedTrack {
                title: (*t).into(),
                number: None,
                disc: None,
                duration_secs: None,
                quality: None,
            })
            .collect();
        let mut joining = checked_with(&["A", "B", "C"]);
        apply_faults(&mut joining, &hunt(&release, &library), false);
        assert_eq!(joining.report.faults, vec!["Missing 1 track: L".to_owned()]);
        assert!(joining.report.blocked_reason.is_some());
        let mut whole = checked_with(&["A", "B", "C", "L"]);
        apply_faults(&mut whole, &hunt(&release, &library), false);
        assert!(whole.report.faults.is_empty() && whole.report.blocked_reason.is_none());

        let mut no_list = checked_with(&["A", "B"]);
        apply_faults(&mut no_list, &Album { expected: &[], had: &[], whole: true }, false);
        assert!(no_list.report.blocked_reason.is_some(), "a hunt's download can't pass unchecked");
    }

    #[test]
    fn a_fetch_with_the_wrong_track_count_is_flagged_not_imported() {
        let mut short = checked_with(&["A", "B"]);
        apply_track_count(&mut short, 3, false);
        assert_eq!(short.report.faults, ["Got 2 of 3 tracks"]);
        assert!(short.report.blocked_reason.as_deref().is_some_and(|r| r.starts_with(FAULTS_BLOCK)));
        assert!(!imports_itself(&short.report));

        let mut extra = checked_with(&["A", "B", "C"]);
        apply_track_count(&mut extra, 2, false);
        assert_eq!(extra.report.faults, ["Got 3 tracks, expected 2"]);
        assert!(!imports_itself(&extra.report));

        let mut right = checked_with(&["A", "B"]);
        apply_track_count(&mut right, 2, false);
        assert!(right.report.faults.is_empty() && right.report.blocked_reason.is_none());
        apply_track_count(&mut right, 0, false);
        assert!(right.report.faults.is_empty(), "an unknown count isn't a fault");
    }

    /// Maybe the rest of an album the library has part of, maybe another album of its
    /// name: it waits in Review, even for someone trusted, until accepted.
    #[test]
    fn a_maybe_rest_waits_in_review() {
        let mut maybe = checked_with(&["A", "B"]);
        apply_unsure_rest(&mut maybe, "Velvet Harbor/1994 - Velvet Harbor", false);
        assert_eq!(maybe.report.faults, ["Maybe the rest of Velvet Harbor/1994 - Velvet Harbor, maybe another album"]);
        assert!(maybe.report.blocked_reason.as_deref().is_some_and(|r| r.starts_with(FAULTS_BLOCK)));
        assert!(!imports_itself(&maybe.report));
        let mut accepted = checked_with(&["A", "B"]);
        apply_unsure_rest(&mut accepted, "Velvet Harbor/1994 - Velvet Harbor", true);
        assert!(accepted.report.blocked_reason.is_none());
    }

    #[test]
    fn only_clean_lossless_albums_import_themselves() {
        let whole = checked_with(&["A", "B"]);
        assert!(imports_itself(&whole.report));

        let mut lossy = checked_with(&["A", "B"]);
        lossy.report.tracks[1].quality = Some(delune_core::Quality::lossy(delune_core::Codec::Mp3, 320));
        assert!(!imports_itself(&lossy.report), "a lossy file never goes in by itself");
        apply_lossless_only(&mut lossy, false);
        assert_eq!(lossy.report.faults, ["1 file isn't lossless"]);
        assert!(lossy.report.blocked_reason.as_deref().is_some_and(|r| r.starts_with(FAULTS_BLOCK)));

        let mut accepted = checked_with(&["A"]);
        accepted.report.tracks[0].quality = None;
        apply_lossless_only(&mut accepted, true);
        assert!(accepted.report.blocked_reason.is_none(), "someone accepted it in Review");
        assert!(!imports_itself(&accepted.report), "but it still doesn't go in by itself");

        let mut faulty = checked_with(&["A"]);
        apply_faults(&mut faulty, &Album { expected: &twelve(), had: &[], whole: true }, false);
        assert!(!imports_itself(&faulty.report), "half an album waits");
    }

    /// Fetch a one-track album for `owner` and wait until its checks are done.
    async fn fetched_album(app: &AppState, owner: &str, name: &str) -> String {
        let (job, _cancel) = crate::downloads::begin_external(app, "test", name, Some("Test Artist"), owner);
        let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
        std::fs::create_dir_all(&staging).unwrap();
        wav(&staging.join("01 - Song.wav"));
        crate::downloads::finish_external(app, &job.id, Ok(())).await;
        job.id
    }

    async fn status_settles(app: &AppState, id: &str, wanted: JobStatus) -> bool {
        for _ in 0..200 {
            let job = app.downloads.list().into_iter().find(|j| j.id == id).unwrap();
            if job.status == wanted {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        false
    }

    #[tokio::test]
    async fn admins_downloads_go_straight_in_and_members_wait_for_review() {
        let root = std::env::temp_dir().join(format!("delune-auto-import-{}", std::process::id()));
        let library = root.join("music");
        std::fs::create_dir_all(&library).unwrap();
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        accounts.signed_in("aidan", true);
        accounts.signed_in("sam", false);
        let app = AppState {
            accounts,
            data_dir: root.join("data"),
            library: Arc::new(LibrarySettings { library_dir: Some(library.clone()), ..LibrarySettings::default() }),
            ..AppState::default()
        };

        let admins = fetched_album(&app, "aidan", "Admin Album").await;
        assert!(status_settles(&app, &admins, JobStatus::Imported).await, "an admin's clean download imports itself");
        assert!(library.join("Test Artist").exists());
        for who in ["aidan", "sam"] {
            assert!(app.notifications.inbox(who).items.is_empty(), "an automatic import notifies nobody");
        }

        let members = fetched_album(&app, "sam", "Member Album").await;
        // Give an import every chance to happen, then check it didn't.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let job = app.downloads.list().into_iter().find(|j| j.id == members).unwrap();
        assert_eq!(job.status, JobStatus::Ready, "a member's download waits for review");

        std::fs::remove_dir_all(root).unwrap();
    }

    /// An album arriving reaches whoever it was for and people following the artist,
    /// never anyone else; whoever imported it by hand isn't told what they just did.
    #[tokio::test]
    async fn an_album_arriving_tells_only_the_people_it_is_for() {
        let root = std::env::temp_dir().join(format!("delune-arrival-{}", std::process::id()));
        let library = root.join("music");
        std::fs::create_dir_all(&library).unwrap();
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        for (who, admin) in [("aidan", true), ("sam", false), ("fan", false), ("ann", false)] {
            accounts.signed_in(who, admin);
        }
        let app = AppState {
            accounts,
            data_dir: root.join("data"),
            library: Arc::new(LibrarySettings { library_dir: Some(library), ..LibrarySettings::default() }),
            ..AppState::default()
        };
        app.automation.follow_for_tests("Test Artist", "fan");
        app.automation.follow_for_tests("Someone Else", "ann");

        let id = fetched_album(&app, "sam", "Member Album").await;
        assert!(status_settles(&app, &id, JobStatus::Ready).await);
        for _ in 0..200 {
            if matches!(app.downloads.review(&id), Some((_, ReviewState::Ready, Some(_)))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        if let Err(refused) = import_job(&app, &id, "aidan", Some("sam")).await {
            let body = http_body_util::BodyExt::collect(refused.into_body()).await.unwrap().to_bytes();
            panic!("{}", String::from_utf8_lossy(&body));
        }
        let titles = |who: &str| {
            app.notifications
                .inbox(who)
                .items
                .into_iter()
                .map(|n| format!("{}: {}", n.title, n.detail.unwrap_or_default()))
                .collect::<Vec<_>>()
        };
        assert_eq!(titles("sam"), ["Member Album: Added by aidan"], "the requester");
        assert_eq!(titles("fan"), ["Member Album: New from Test Artist"], "a follower of the artist");
        assert!(titles("ann").is_empty(), "nobody unrelated");
        assert!(titles("aidan").is_empty(), "not whoever did it");

        std::fs::remove_dir_all(root).unwrap();
    }

    /// Half an album in the library, the rest downloaded from a copy of another year, and
    /// neither names a track total: nothing shows it's the rest rather than another
    /// album. Even an admin's waits in Review, and "Join" plans it into the half's folder.
    #[tokio::test]
    async fn a_maybe_rest_joins_the_half_when_someone_says() {
        use axum::body::Body;
        use http_body_util::BodyExt as _;
        use tower::ServiceExt as _;

        let root = std::env::temp_dir().join(format!("delune-join-rest-{}", std::process::id()));
        let library = root.join("music");
        let half = library.join("Velvet Harbor/1998 - Glass Orchard");
        let song = |dir: &Path, n: u32, title: &str, year: &str| {
            let track = n.to_string();
            let tags = [
                ("ALBUM", "Glass Orchard"),
                ("ALBUMARTIST", "Velvet Harbor"),
                ("ARTIST", "Velvet Harbor"),
                ("TITLE", title),
                ("TRACKNUMBER", track.as_str()),
                ("DATE", year),
            ];
            delune_library::testing::flac_at(&dir.join(format!("{n:02} - {title}.flac")), &tags, 16, 44_100);
        };
        let titles = ["Paper Lanterns", "Salt Road", "Night Ferry", "Copper Sky", "Hollow Bells", "Quiet Engines"];
        for (n, title) in (1..).zip(titles) {
            song(&half, n, title, "1998");
        }
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (aidans, _) = accounts.signed_in("aidan", true);
        let app = AppState {
            accounts,
            data_dir: root.join("data"),
            library: Arc::new(LibrarySettings { library_dir: Some(library.clone()), ..LibrarySettings::default() }),
            ..AppState::default()
        };
        let (job, _cancel) =
            crate::downloads::begin_external(&app, "test", "Glass Orchard", Some("Velvet Harbor"), "aidan");
        let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
        let rest = ["Ember & Ash", "Lake Song", "Northbound", "Glasshouse", "Little Wars", "Last Light"];
        for (n, title) in (7..).zip(rest) {
            song(&staging, n, title, "2008");
        }
        crate::downloads::finish_external(&app, &job.id, Ok(())).await;
        let id = job.id;
        assert!(status_settles(&app, &id, JobStatus::Ready).await);
        for _ in 0..200 {
            if matches!(app.downloads.review(&id), Some((_, ReviewState::Ready, Some(_)))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let held = app.downloads.review(&id).and_then(|(_, _, c)| c).unwrap().report;
        assert_eq!(held.maybe_rest_of.as_deref(), Some("Velvet Harbor/1998 - Glass Orchard"));
        assert!(held.blocked_reason.is_some(), "it waits, even an admin's");
        assert!(!status_settles(&app, &id, JobStatus::Imported).await, "and isn't imported by itself");

        let router = crate::router(app.clone());
        let post = |path: String| {
            let request = axum::http::Request::post(path)
                .header("authorization", format!("Bearer {aidans}"))
                .body(Body::empty())
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                (status, response.into_body().collect().await.unwrap().to_bytes())
            }
        };
        let (status, body) = post(format!("/api/v1/downloads/{id}/join")).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let joined: ReviewReport = serde_json::from_slice(&body).unwrap();
        assert_eq!(joined.maybe_rest_of, None);
        assert!(joined.faults.iter().all(|f| !f.starts_with("Maybe the rest")), "{:?}", joined.faults);
        let into = |report: &ReviewReport| {
            report.tracks.iter().all(|t| t.destination.starts_with("Velvet Harbor/1998 - Glass Orchard/"))
        };
        assert!(!into(&held), "held, it would be an album of its own");
        assert!(into(&joined), "joined, it goes in the half's folder: {:?}", joined.tracks);
        assert_eq!(app.downloads.get(&id).unwrap().join_to.as_deref(), Some("Velvet Harbor/1998 - Glass Orchard"));
        let (status, _) = post(format!("/api/v1/downloads/{id}/join")).await;
        assert_ne!(status, StatusCode::OK, "nothing left to join");

        std::fs::remove_dir_all(root).unwrap();
    }

    /// Half an album in the library numbered 1 to 6, the rest as "Glass Orchard [FLAC]"
    /// numbered 1 to 6 too and no track totals: joined as they are, two songs would share each track. It
    /// waits as maybe the rest; "Join" is refused and changes nothing, so "Import as its own
    /// album" still works, under its own name; "Put after" numbers the rest 7 to 12 "of 12" in the half's folder.
    async fn crowded_rest(name: &str) -> (tempfile::TempDir, AppState, String, String) {
        let root = tempfile::tempdir().unwrap();
        let library = root.path().join("music");
        let song = |dir: &Path, n: u32, title: &str, year: &str| {
            let track = n.to_string();
            let tags = [
                ("ALBUM", "Glass Orchard"),
                ("ALBUMARTIST", "Velvet Harbor"),
                ("ARTIST", "Velvet Harbor"),
                ("TITLE", title),
                ("TRACKNUMBER", track.as_str()),
                ("DATE", year),
            ];
            delune_library::testing::flac_at(&dir.join(format!("{n:02} - {title}.flac")), &tags, 16, 44_100);
        };
        let half = library.join("Velvet Harbor/1998 - Glass Orchard");
        for (n, title) in
            (1..).zip(["Paper Lanterns", "Salt Road", "Night Ferry", "Copper Sky", "Hollow Bells", "Quiet Engines"])
        {
            song(&half, n, title, "1998");
        }
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("aidan", true);
        let app = AppState {
            accounts,
            data_dir: root.path().join("data"),
            library: Arc::new(LibrarySettings { library_dir: Some(library), ..LibrarySettings::default() }),
            ..AppState::default()
        };
        let (job, _cancel) =
            crate::downloads::begin_external(&app, name, "Glass Orchard", Some("Velvet Harbor"), "aidan");
        let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
        // The rest has to play to go in: tagged silence.
        std::fs::create_dir_all(&staging).unwrap();
        let rest = ["Ember & Ash", "Lake Song", "Northbound", "Glasshouse", "Little Wars", "Last Light"];
        for (n, title) in (1..).zip(rest) {
            let path = staging.join(format!("{n:02} - {title}.wav"));
            wav(&path);
            tag_wav_as(&path, n, title, "1998", "Glass Orchard [FLAC]");
        }
        crate::downloads::finish_external(&app, &job.id, Ok(())).await;
        assert!(status_settles(&app, &job.id, JobStatus::Ready).await);
        for _ in 0..200 {
            if matches!(app.downloads.review(&job.id), Some((_, ReviewState::Ready, Some(_)))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        (root, app, job.id, token)
    }

    async fn post(app: &AppState, token: &str, path: String) -> (StatusCode, axum::body::Bytes) {
        use http_body_util::BodyExt as _;
        use tower::ServiceExt as _;
        let request = axum::http::Request::post(path)
            .header("authorization", format!("Bearer {token}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = crate::router(app.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        (status, response.into_body().collect().await.unwrap().to_bytes())
    }

    #[tokio::test]
    async fn a_refused_join_still_imports_as_its_own_album() {
        let (root, app, id, token) = crowded_rest("refused join").await;
        let held = app.downloads.review(&id).and_then(|(_, _, c)| c).unwrap().report;
        let folder = "Velvet Harbor/1998 - Glass Orchard";
        assert_eq!(held.maybe_rest_of.as_deref(), Some(folder));
        let offer = held.put_after.clone().expect("put after the half");
        assert_eq!((offer.folder.as_str(), offer.first, offer.last), (folder, 7, 12));
        let (status, body) = post(&app, &token, format!("/api/v1/downloads/{id}/join")).await;
        assert_eq!(status, StatusCode::CONFLICT, "{}", String::from_utf8_lossy(&body));
        let after = app.downloads.review(&id).and_then(|(_, _, c)| c).unwrap().report;
        assert_eq!(after.maybe_rest_of.as_deref(), Some(folder), "Import as its own album is still there");
        assert_eq!(app.downloads.get(&id).unwrap().join_to, None);
        let (status, body) = post(&app, &token, format!("/api/v1/downloads/{id}/accept-faults")).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let (status, body) = post(&app, &token, format!("/api/v1/downloads/{id}/import")).await;
        assert!(status.is_success(), "{status}: {}", String::from_utf8_lossy(&body));
        assert!(status_settles(&app, &id, JobStatus::Imported).await);
        let half = root.path().join("music").join(folder);
        assert_eq!(delune_library::album_tags::audio_in(&half).len(), 6, "the half is as it was");
        // An album of its own under its own name, not a second half of the same album.
        let rest = root.path().join("music/Velvet Harbor/1998 - Glass Orchard [FLAC]");
        let reads: Vec<delune_library::album_tags::Read> = delune_library::album_tags::audio_in(&rest)
            .iter()
            .map(|f| delune_library::album_tags::read(f).unwrap())
            .collect();
        assert_eq!(reads.len(), 6);
        let half_key = delune_library::album_tags::navidrome_key(
            &delune_library::album_tags::read(&delune_library::album_tags::audio_in(&half)[0]).unwrap(),
        );
        assert!(reads.iter().all(|r| delune_library::album_tags::navidrome_key(r) != half_key));
    }

    #[tokio::test]
    async fn a_rest_put_after_the_half_is_numbered_on() {
        let (root, app, id, token) = crowded_rest("put after").await;
        let (status, body) = post(&app, &token, format!("/api/v1/downloads/{id}/put-after")).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let put: ReviewReport = serde_json::from_slice(&body).unwrap();
        let mut numbers: Vec<u32> = put.tracks.iter().map(|t| t.track).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (7..=12).collect::<Vec<_>>(), "{:?}", put.tracks);
        assert_eq!(put.blocked_reason, None);
        let (status, body) = post(&app, &token, format!("/api/v1/downloads/{id}/import")).await;
        assert!(status.is_success(), "{status}: {}", String::from_utf8_lossy(&body));
        assert!(status_settles(&app, &id, JobStatus::Imported).await);
        let half = root.path().join("music/Velvet Harbor/1998 - Glass Orchard");
        let mut places: Vec<(u32, Option<u32>)> = delune_library::album_tags::audio_in(&half)
            .iter()
            .map(|f| delune_library::album_tags::read(f).unwrap())
            .map(|r| (r.track.unwrap(), r.track_total))
            .collect();
        places.sort_unstable();
        let tail: Vec<(u32, Option<u32>)> = places.split_off(6);
        assert_eq!(places.iter().map(|p| p.0).collect::<Vec<_>>(), (1..=6).collect::<Vec<_>>());
        assert_eq!(tail, (7..=12).map(|n| (n, Some(12))).collect::<Vec<_>>());
    }

    /// The half-album join, end to end, with a library fix holding the library when
    /// Import is tapped: the answer comes at once, and once the fix is done the rest goes
    /// into the half's folder, one album, each song once.
    #[tokio::test]
    async fn a_joined_rest_imported_while_a_fix_runs_goes_in_after_into_the_half() {
        use axum::body::Body;
        use http_body_util::BodyExt as _;
        use tower::ServiceExt as _;

        let root = tempfile::tempdir().unwrap();
        let library = root.path().join("music");
        let folder = "Velvet Harbor/1998 - Glass Orchard";
        let half = library.join(folder);
        let song = |dir: &Path, n: u32, title: &str, year: &str| {
            let track = n.to_string();
            let tags = [
                ("ALBUM", "Glass Orchard"),
                ("ALBUMARTIST", "Velvet Harbor"),
                ("ARTIST", "Velvet Harbor"),
                ("TITLE", title),
                ("TRACKNUMBER", track.as_str()),
                ("DATE", year),
            ];
            delune_library::testing::flac_at(&dir.join(format!("{n:02} - {title}.flac")), &tags, 16, 44_100);
        };
        let first = ["Paper Lanterns", "Salt Road", "Night Ferry", "Copper Sky", "Hollow Bells", "Quiet Engines"];
        for (n, title) in (1..).zip(first) {
            song(&half, n, title, "1998");
        }
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("aidan", true);
        let app = AppState {
            accounts,
            data_dir: root.path().join("data"),
            library: Arc::new(LibrarySettings { library_dir: Some(library.clone()), ..LibrarySettings::default() }),
            ..AppState::default()
        };
        let (job, _cancel) =
            crate::downloads::begin_external(&app, "test", "Glass Orchard", Some("Velvet Harbor"), "aidan");
        let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
        // The rest has to play to go in: tagged silence.
        let rest = ["Ember & Ash", "Lake Song", "Northbound", "Glasshouse", "Little Wars", "Last Light"];
        std::fs::create_dir_all(&staging).unwrap();
        for (n, title) in (7..).zip(rest) {
            let path = staging.join(format!("{n:02} - {title}.wav"));
            wav(&path);
            tag_wav(&path, n, title, "2008");
        }
        crate::downloads::finish_external(&app, &job.id, Ok(())).await;
        let id = job.id;
        assert!(status_settles(&app, &id, JobStatus::Ready).await);
        for _ in 0..200 {
            if matches!(app.downloads.review(&id), Some((_, ReviewState::Ready, Some(_)))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        let router = crate::router(app.clone());
        let post = |path: String| {
            let request = axum::http::Request::post(path)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                (status, response.into_body().collect().await.unwrap().to_bytes())
            }
        };
        let (status, body) = post(format!("/api/v1/downloads/{id}/join")).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

        let fix = app.library_health.jobs.turn().await;
        let answered = tokio::time::timeout(Duration::from_secs(5), post(format!("/api/v1/downloads/{id}/import")));
        let (status, body) = answered.await.expect("answered at once");
        assert_eq!(status, StatusCode::ACCEPTED, "{}", String::from_utf8_lossy(&body));
        let waiting = app.downloads.get(&id).unwrap();
        assert!(waiting.import_queued && waiting.status == JobStatus::Ready);
        assert_eq!(waiting.join_to.as_deref(), Some(folder), "still joining the half");
        drop(fix);
        assert!(status_settles(&app, &id, JobStatus::Imported).await, "goes in once the fix is done");
        let done = app.downloads.get(&id).unwrap();
        assert!(!done.import_queued && done.import_error.is_none());
        assert_eq!(done.imported_to.as_deref(), Some(folder));

        let mut songs: Vec<String> = Vec::new();
        let mut folders = vec![library.clone()];
        while let Some(dir) = folders.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    if entry.file_name() != delune_library::trash::DIR {
                        folders.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "flac" || e == "wav") {
                    songs.push(path.strip_prefix(&library).unwrap().display().to_string());
                }
            }
        }
        songs.sort();
        assert_eq!(songs.len(), 12, "the half and the rest, each once: {songs:?}");
        assert!(
            songs.iter().all(|s| s.starts_with(&format!("{folder}/"))),
            "one album, in the half's folder: {songs:?}"
        );
    }

    #[tokio::test]
    async fn downloads_can_be_played_and_seen_before_importing() {
        use axum::body::Body;
        use http_body_util::BodyExt as _;
        use tower::ServiceExt as _;

        let root = std::env::temp_dir().join(format!("delune-play-{}", std::process::id()));
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        let app = AppState { accounts, data_dir: root.join("data"), ..AppState::default() };
        let id = fetched_album(&app, "sam", "Member Album").await;
        assert!(status_settles(&app, &id, JobStatus::Ready).await);
        let router = crate::router(app.clone());
        let get = |path: String, token: &str, range: Option<&str>| {
            let mut request = axum::http::Request::get(path).header("authorization", format!("Bearer {token}"));
            if let Some(range) = range {
                request = request.header("range", range);
            }
            router.clone().oneshot(request.body(Body::empty()).unwrap())
        };

        let file = format!("/api/v1/downloads/{id}/files/01%20-%20Song.wav");
        let whole = get(file.clone(), &sams, None).await.unwrap();
        assert_eq!(whole.status(), StatusCode::OK);
        assert_eq!(whole.headers()["content-type"], "audio/wav");
        let part = get(file.clone(), &sams, Some("bytes=0-99")).await.unwrap();
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT, "seeking works");
        assert_eq!(part.into_body().collect().await.unwrap().to_bytes().len(), 100);

        let picture = get(format!("{file}/spectrogram"), &sams, None).await.unwrap();
        assert_eq!(picture.status(), StatusCode::OK);
        assert!(picture.into_body().collect().await.unwrap().to_bytes().starts_with(b"\x89PNG"));

        let strangers = get(file.clone(), &anns, None).await.unwrap();
        assert_eq!(strangers.status(), StatusCode::NOT_FOUND, "someone else's download stays private");
        let escape = get(format!("/api/v1/downloads/{id}/files/..%2F..%2Fdelune.db"), &sams, None).await.unwrap();
        assert_eq!(escape.status(), StatusCode::NOT_FOUND, "only files the download lists");

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn only_whoever_could_import_can_accept_faults() {
        use axum::body::Body;
        use tower::ServiceExt as _;

        let root = std::env::temp_dir().join(format!("delune-faults-{}", std::process::id()));
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        let (alexs, _) = accounts.signed_in("alex", true);
        let app = AppState { accounts, data_dir: root.join("data"), ..AppState::default() };
        let id = fetched_album(&app, "sam", "Member Album").await;
        assert!(status_settles(&app, &id, JobStatus::Ready).await);
        for _ in 0..200 {
            if matches!(app.downloads.review(&id), Some((_, ReviewState::Ready, Some(_)))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let router = crate::router(app.clone());
        let accept = |token: Option<&str>| {
            let mut request = axum::http::Request::post(format!("/api/v1/downloads/{id}/accept-faults"));
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            let router = router.clone();
            async move { router.oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status() }
        };

        assert_eq!(accept(None).await, StatusCode::UNAUTHORIZED);
        assert_eq!(accept(Some(&anns)).await, StatusCode::NOT_FOUND, "someone else's download stays private");
        let approval = |on: bool| {
            let request = axum::http::Request::put("/api/v1/users/approval")
                .header("authorization", format!("Bearer {alexs}"))
                .header("content-type", "application/json")
                .body(Body::from(format!(r#"{{"require_approval":{on}}}"#)))
                .unwrap();
            let router = router.clone();
            async move { assert_eq!(router.oneshot(request).await.unwrap().status(), StatusCode::OK) }
        };
        approval(true).await;
        assert_eq!(accept(Some(&sams)).await, StatusCode::FORBIDDEN, "needs the right to import");
        assert!(!app.downloads.get(&id).unwrap().faults_accepted);
        approval(false).await;
        assert_eq!(accept(Some(&sams)).await, StatusCode::OK);
        assert!(app.downloads.get(&id).unwrap().faults_accepted);

        std::fs::remove_dir_all(root).unwrap();
    }
}
