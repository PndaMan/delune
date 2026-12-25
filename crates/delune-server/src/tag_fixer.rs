//! Tags and covers: albums with no year, no (or a "feat.") album artist, tracks
//! called "Track 3", or a missing or tiny cover, and what Deezer says they should be.
//!
//! A check only reads the library. Each fix is shown first and changes exactly what
//! was shown: the old tags are kept in a trash batch and a replaced cover goes to the
//! trash, so undoing the batch puts the album back as it was.
//!
//! Blanks fill in by themselves too (see [`crate::self_heal`]): only `blanks_only`
//! of a fix, applied the same way, so the same trash batch undoes it.

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, CoverProblem, LibraryJob, LibraryJobKind, LibraryTags, TagChange, TagField, TagFinding, TagFixRequest,
};
use delune_library::tagcheck::{self, Album, Change};
use serde_json::Value;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Background};
use crate::library_health::{after_change_in, count, error};
use crate::library_jobs::{self, Done, Failed, Need, Plan};
use crate::music::Unreachable;

/// Albums looked up per check that finds something, so one check doesn't keep Deezer busy
/// for long. The rest come up once these are fixed.
const LOOKUPS_PER_CHECK: usize = 40;
/// Albums in a row Deezer couldn't be asked about before a check stops asking. Each was
/// already tried several times.
pub(crate) const GIVE_UP_AFTER: u32 = 2;
/// The biggest cover a fix downloads.
const MAX_COVER_BYTES: usize = 20 * 1024 * 1024;

/// An album from the last check and the fix it was shown.
#[derive(Debug, Clone)]
pub struct Proposal {
    album: Album,
    changes: Vec<Change>,
    cover_src: Option<String>,
    finding: TagFinding,
}

fn year_of(value: &Value) -> Option<String> {
    let date = value.get("release_date").and_then(Value::as_str)?;
    let year: u16 = date.get(..4)?.parse().ok()?;
    (1900..3000).contains(&year).then(|| year.to_string())
}

fn names_guest(artist: &str) -> bool {
    let lower = format!(" {} ", artist.to_lowercase());
    [" feat. ", " feat ", " ft. ", " featuring "].iter().any(|w| lower.contains(w))
}

/// What Deezer says `album` should have, limited to what's missing or wrong. `Err` when
/// Deezer couldn't be asked, which says nothing about the album.
pub(crate) async fn propose(app: &AppState, album: Album) -> Result<Option<Proposal>, Unreachable> {
    let Some((best, full, listed)) = crate::music::find_album_checked(app, Some(&album.artist), &album.album).await?
    else {
        return Ok(None);
    };
    let whole = full.is_some();
    let full = full.unwrap_or_else(|| best.clone());
    let mut changes = Vec::new();
    let mut shown = Vec::new();

    if album.year.is_none()
        && let Some(year) = year_of(&full).or_else(|| year_of(&best))
    {
        shown.push(TagChange { field: TagField::Year, file: None, from: None, to: year.clone() });
        changes.push(Change::Year(year));
    }
    if album.album_artist_wrong
        && let Some(name) = full.pointer("/artist/name").and_then(Value::as_str).map(str::trim)
        && !name.is_empty()
        && !names_guest(name)
        && album.album_artist.as_deref() != Some(name)
    {
        shown.push(TagChange {
            field: TagField::AlbumArtist,
            file: None,
            from: album.album_artist.clone(),
            to: name.to_owned(),
        });
        changes.push(Change::AlbumArtist(name.to_owned()));
    }
    // Titles by track number, only when Deezer lists the same tracks on one disc.
    let one_disc = album.tracks.iter().all(|t| t.disc.unwrap_or(1) <= 1);
    if one_disc && listed.len() == album.tracks.len() {
        for track in album.tracks.iter().filter(|t| t.generic_title) {
            let Some(number) = track.track else { continue };
            let Some(title) = listed.iter().find(|l| l.position == number).map(|l| l.title.trim().to_owned()) else {
                continue;
            };
            if tagcheck::is_generic_title(Some(&title)) {
                continue;
            }
            shown.push(TagChange {
                field: TagField::Title,
                file: Some(track.file.clone()),
                from: track.title.clone(),
                to: title.clone(),
            });
            changes.push(Change::Title(track.file.clone(), title));
        }
    }
    let cover_src = album
        .cover
        .and(full.get("cover_xl").or_else(|| best.get("cover_xl")).and_then(Value::as_str))
        .filter(|src| crate::artwork::is_allowed_image(src))
        .map(str::to_owned);
    if changes.is_empty() && cover_src.is_none() {
        // Found, but its record (the year, the songs) didn't come.
        return if whole { Ok(None) } else { Err(Unreachable) };
    }
    let finding = TagFinding {
        id: album.id.clone(),
        folder: album.folder.clone(),
        artist: album.album_artist.clone().unwrap_or_else(|| album.artist.clone()),
        album: album.album.clone(),
        cover_problem: cover_src.as_ref().and(album.cover).map(|p| match p {
            tagcheck::CoverProblem::Missing => CoverProblem::Missing,
            tagcheck::CoverProblem::Small => CoverProblem::Small,
        }),
        cover: cover_src.as_deref().map(crate::artwork::proxy),
        changes: shown,
    };
    Ok(Some(Proposal { album, changes, cover_src, finding }))
}

impl Proposal {
    pub(crate) fn album(&self) -> &Album {
        &self.album
    }

    pub(crate) fn finding(&self) -> &TagFinding {
        &self.finding
    }
}

/// Only the part of a fix that fills a blank: a year where no track has one, a title
/// where a track's is a placeholder ("Track 3", none), and a cover where there's none
/// at all. Never an album artist, and never a cover that replaces one. `None` when
/// that leaves nothing.
#[must_use]
pub(crate) fn blanks_only(mut proposal: Proposal) -> Option<Proposal> {
    let album = &proposal.album;
    let placeholder = |file: &str| album.tracks.iter().any(|t| t.file == file && t.generic_title);
    proposal.changes.retain(|change| match change {
        Change::Year(_) => album.year.is_none(),
        Change::Title(file, _) => placeholder(file),
        Change::AlbumArtist(_) => false,
    });
    proposal.finding.changes.retain(|shown| match shown.field {
        TagField::Year => album.year.is_none(),
        TagField::Title => shown.file.as_deref().is_some_and(placeholder),
        TagField::AlbumArtist => false,
    });
    if album.cover != Some(tagcheck::CoverProblem::Missing) || album.cover_file.is_some() {
        proposal.cover_src = None;
        proposal.finding.cover = None;
        proposal.finding.cover_problem = None;
    }
    (!proposal.changes.is_empty() || proposal.cover_src.is_some()).then_some(proposal)
}

/// The last tags and covers check: what was shown, and each album's fix.
#[derive(Debug, Clone, Default)]
pub struct TagsCheck {
    albums: usize,
    unmatched: u32,
    proposals: Vec<Proposal>,
    /// Deezer couldn't be asked about some of them.
    unreachable: bool,
}

impl TagsCheck {
    pub(crate) fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }

    /// When it was checked, and why it's not the whole answer. Nothing found because nothing could be asked isn't a
    /// finished check: without a time, every app says why and offers Try again instead of "Nothing to fix".
    pub(crate) fn standing(&self, at: Option<u64>) -> (Option<u64>, Option<String>) {
        let at = at.filter(|_| !self.unreachable || !self.proposals.is_empty());
        (at, self.unreachable.then(|| "Couldn't reach Deezer.".to_owned()))
    }
}

pub(crate) fn pick(app: &AppState) -> &Background<TagsCheck> {
    &app.library_health.tags
}

/// Read the library and look up what needs it.
async fn survey(app: AppState, root: std::path::PathBuf) -> Result<TagsCheck, String> {
    let reading = app.clone();
    let (albums, needing) = tokio::task::spawn_blocking(move || {
        background::readable(&root)?;
        // An album is done once it's looked up too, the slow part: those still to come are kept back.
        let ahead = |total: usize| total.saturating_sub(LOOKUPS_PER_CHECK);
        Ok(tagcheck::survey_with(&root, &|done, total| pick(&reading).progress(done.min(ahead(total)), total)))
    })
    .await
    .unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_owned()))?;
    let mut before = pick(&app).snapshot().value.map(|check| check.proposals).unwrap_or_default();
    let mut check = TagsCheck { albums, ..TagsCheck::default() };
    let mut missed = 0;
    let asking = needing.len().min(LOOKUPS_PER_CHECK);
    for (n, album) in needing.into_iter().enumerate() {
        // Past that only while there's nothing to show: "Nothing to fix" is said once they were all asked about.
        if n >= LOOKUPS_PER_CHECK && !check.proposals.is_empty() {
            break;
        }
        pick(&app).progress(albums.saturating_sub(asking.saturating_sub(n)), albums);
        let id = album.id.clone();
        let asked = if missed < GIVE_UP_AFTER { propose(&app, album).await } else { Err(Unreachable) };
        match asked {
            Ok(Some(proposal)) => {
                missed = 0;
                check.proposals.push(proposal);
            }
            Ok(None) => {
                missed = 0;
                check.unmatched += 1;
            }
            Err(Unreachable) => {
                missed += 1;
                check.unreachable = true;
                // What the last check found for it still stands.
                check.proposals.extend(before.iter().position(|p| p.album.id == id).map(|i| before.swap_remove(i)));
            }
        }
    }
    Ok(check)
}

/// Start the check when it's due (or `force`), in the background.
pub(crate) fn start_check(app: &AppState, root: std::path::PathBuf, force: bool) {
    background::start(app, pick, force, move |app| survey(app, root.clone()));
}

async fn report(app: &AppState, user: &CurrentUser, force: bool) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "fix the library's tags") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let checked = background::answer(app, pick, force, move |app| survey(app, root.clone())).await;
    let check = checked.value.unwrap_or_default();
    let (at, unreachable) = check.standing(checked.at);
    Json(LibraryTags {
        albums: count(check.albums),
        findings: check.proposals.iter().map(|p| p.finding.clone()).collect(),
        unmatched: check.unmatched,
        checking: checked.checking,
        checked_at: at,
        progress: background::shown(checked.progress),
        error: checked.error.or(unreachable),
    })
    .into_response()
}

/// `GET /api/v1/library/tags`: albums whose tags or cover a fix would correct, from the
/// last check; an old one is checked again in the background.
#[utoipa::path(
    get,
    operation_id = "library_tags",
    path = "/api/v1/library/tags",
    tag = "library",
    responses(
        (status = 200, description = "What was found, and each fix", body = LibraryTags),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn check(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, false).await
}

/// `POST /api/v1/library/tags/check`: check tags and covers again now.
#[utoipa::path(
    post,
    operation_id = "library_tags_recheck",
    path = "/api/v1/library/tags/check",
    tag = "library",
    responses(
        (status = 200, description = "The last result, with a new check running", body = LibraryTags),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn recheck(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, true).await
}

/// The cover at `src` (a Deezer image), when it really is a bigger image.
async fn fetch_cover(app: &AppState, src: &str, current: Option<u32>) -> Option<(Vec<u8>, &'static str)> {
    let response = app.music_http.get(src).send().await.ok()?.error_for_status().ok()?;
    let ext = match response.headers().get("content-type").and_then(|v| v.to_str().ok()) {
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        Some("image/jpeg" | "image/jpg") => "jpg",
        _ => return None,
    };
    if response.content_length().is_some_and(|n| n > MAX_COVER_BYTES as u64) {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    let (w, h) = tagcheck::image_size(&bytes)?;
    (bytes.len() <= MAX_COVER_BYTES && w.max(h) > current.unwrap_or(0)).then(|| (bytes.to_vec(), ext))
}

/// `POST /api/v1/library/tags/fix`: apply one fix from the last check, exactly as it
/// was shown, in the background (a new cover is fetched first). The finished job names
/// the trash batch that undoes it.
#[utoipa::path(
    post,
    operation_id = "library_tags_fix",
    path = "/api/v1/library/tags/fix",
    tag = "library",
    request_body = TagFixRequest,
    responses(
        (status = 202, description = "Fixing", body = LibraryJob),
        (status = 409, description = "Not in the latest check", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn fix(State(app): State<AppState>, user: CurrentUser, Json(request): Json<TagFixRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "fix the library's tags") {
        return denied;
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let proposal =
        pick(&app).snapshot().value.and_then(|check| check.proposals.into_iter().find(|p| p.finding.id == request.id));
    let Some(proposal) = proposal else {
        return error(StatusCode::CONFLICT, "changed", "That's not in the latest check.");
    };
    let label = label(&proposal.finding);
    let plan = Plan { kind: LibraryJobKind::TagFix, need: Need::Delete, label: label.clone(), items: vec![request.id] };
    let by = user.username.clone();
    library_jobs::start(&app, &user, plan, move |progress| async move {
        let app = progress.app_state();
        apply(&app, root, proposal, label, &by).await
    })
}

/// Make `proposal`'s changes, recorded in trash batch `batch`, which may hold nothing else yet: one that fails is
/// undone whole.
pub(crate) async fn apply_in(
    app: &AppState,
    root: &std::path::Path,
    proposal: &Proposal,
    batch: &str,
) -> Result<tagcheck::Applied, Failed> {
    let cover = match &proposal.cover_src {
        Some(src) => match fetch_cover(app, src, proposal.album.cover_size).await {
            Some(cover) => Some(cover),
            None => return Err(Failed::new("no-cover", "Couldn't fetch the new cover. Nothing changed.")),
        },
        None => None,
    };
    let (root, batch, album) = (root.to_path_buf(), batch.to_owned(), proposal.album.clone());
    let changes = proposal.changes.clone();
    let result = tokio::task::spawn_blocking(move || {
        let cover = cover.as_ref().map(|(bytes, ext)| (bytes.as_slice(), *ext));
        let result = tagcheck::apply(&root, &album, &changes, cover, &batch);
        if result.is_err() {
            let _ = delune_library::tidy::undo(&root, &batch);
            let _ = std::fs::remove_dir_all(root.join(delune_library::trash::DIR).join(&batch));
        }
        result
    })
    .await;
    match result {
        Ok(Ok(applied)) => Ok(applied),
        Ok(Err(tagcheck::ApplyError::Changed)) => {
            Err(Failed::new("changed", "The album changed since it was checked."))
        }
        Ok(Err(tagcheck::ApplyError::Io(e))) => {
            Err(Failed::new("fix-failed", format!("That didn't work, and nothing changed: {e}.")))
        }
        Err(_) => Err(Failed::new("fix-failed", "The fix stopped unexpectedly.")),
    }
}

pub(crate) async fn apply(
    app: &AppState,
    root: std::path::PathBuf,
    proposal: Proposal,
    label: String,
    by: &str,
) -> library_jobs::Outcome {
    let batch = delune_library::trash::batch_name();
    let applied = apply_in(app, &root, &proposal, &batch).await?;
    delune_library::trash::describe(&root, &batch, &label);
    fixed(app, &proposal.finding.id);
    tracing::info!(%by, retagged = applied.retagged, cover = applied.cover, %batch, "fixed an album's tags");
    after_change_in(app, std::slice::from_ref(&proposal.finding.folder));
    Ok(Done { fixed: 1, batch: Some(batch), ..Done::default() })
}

/// `id`'s fix is made: it leaves the last check.
pub(crate) fn fixed(app: &AppState, id: &str) {
    pick(app).update(|check| check.proposals.retain(|p| p.finding.id != id));
}

/// What one fix is called in Recent changes.
pub(crate) fn label(finding: &TagFinding) -> String {
    format!("Fixed the tags of {} by {}", finding.album, finding.artist)
}
