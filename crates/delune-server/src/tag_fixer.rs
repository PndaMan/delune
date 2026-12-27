//! Tags and covers: albums with no year, no (or a "feat.") album artist, tracks
//! called "Track 3", or a missing or tiny cover, and what Deezer says they should be.
//!
//! A check only reads the library. Each fix is shown first and changes exactly what
//! was shown: the old tags are kept in a trash batch and a replaced cover goes to the
//! trash, so undoing the batch puts the album back as it was.
//!
//! The whole library is checked, each album once: what Deezer says about it is kept, so
//! the next check asks only about albums it hasn't seen.
//!
//! Blanks fill in by themselves too (see [`crate::self_heal`]): only `blanks_only`
//! of a fix, applied the same way, so the same trash batch undoes it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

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
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Background};
use crate::library_health::{after_change_in, count, error};
use crate::library_jobs::{self, Done, Failed, Need, Plan};
use crate::music::Unreachable;
use crate::store::Database;

/// What Deezer said about an album isn't asked again for this long, in seconds: whether it knows it hardly changes.
const ASK_AGAIN_AFTER: u64 = 30 * 24 * 60 * 60;
/// An older answer is kept this long, for when Deezer can't be reached.
const KEPT_FOR: u64 = 2 * ASK_AGAIN_AFTER;
/// Albums read ahead of the one being looked up.
const READ_AHEAD: usize = 64;
/// Between telling how many were found so far.
const TELL_EVERY: Duration = Duration::from_secs(1);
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

/// What Deezer says about an album, as far as a fix can use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Listing {
    year: Option<String>,
    artist: Option<String>,
    /// Each track's number and title.
    tracks: Vec<(u32, String)>,
    cover: Option<String>,
}

/// Where the answer about `album` is kept. Deezer is only ever asked for its artist and title, so whatever else changes
/// in its files, the answer stands.
fn answer_key(album: &Album) -> String {
    format!("{}{}\u{1f}{}", Database::ALBUM_LOOKUPS, album.artist, album.album)
}

/// What Deezer said about `album` (`None` inside: it doesn't know it), when that's no older than `max_age` seconds.
#[allow(clippy::option_option, reason = "not asked, not known and known are three answers")]
fn answered(app: &AppState, album: &Album, max_age: u64) -> Option<Option<Listing>> {
    app.db.looked_up(&answer_key(album), max_age)
}

/// Ask Deezer about `album`, behind everyone who's waiting for an answer, and keep what it says. `Err` when it couldn't
/// be asked, which says nothing about the album.
async fn ask(app: &AppState, album: &Album) -> Result<Option<Listing>, Unreachable> {
    let found = crate::music::unhurried(crate::music::find_album_checked(app, Some(&album.artist), &album.album));
    let listing = match found.await? {
        None => None,
        Some((best, full, tracks)) => {
            let full = full?.unwrap_or_else(|| best.clone());
            let artist = full.pointer("/artist/name").and_then(Value::as_str).map(str::trim);
            Some(Listing {
                year: year_of(&full).or_else(|| year_of(&best)),
                artist: artist.filter(|a| !a.is_empty()).map(str::to_owned),
                tracks: tracks.into_iter().map(|t| (t.position, t.title.trim().to_owned())).collect(),
                cover: full
                    .get("cover_xl")
                    .or_else(|| best.get("cover_xl"))
                    .and_then(Value::as_str)
                    .filter(|src| crate::artwork::is_allowed_image(src))
                    .map(str::to_owned),
            })
        }
    };
    app.db.remember_lookup(&answer_key(album), &listing);
    Ok(listing)
}

/// What Deezer says `album` should have, limited to what's missing or wrong. `Err` when
/// Deezer couldn't be asked, which says nothing about the album.
pub(crate) async fn propose(app: &AppState, album: Album) -> Result<Option<Proposal>, Unreachable> {
    let listing = match answered(app, &album, ASK_AGAIN_AFTER) {
        Some(known) => known,
        None => ask(app, &album).await?,
    };
    Ok(listing.and_then(|listing| offer(album, &listing)))
}

/// The fix `listing` makes for `album`, if there's anything in it the album lacks.
fn offer(album: Album, listing: &Listing) -> Option<Proposal> {
    let mut changes = Vec::new();
    let mut shown = Vec::new();

    if album.year.is_none()
        && let Some(year) = &listing.year
    {
        shown.push(TagChange { field: TagField::Year, file: None, from: None, to: year.clone() });
        changes.push(Change::Year(year.clone()));
    }
    if album.album_artist_wrong
        && let Some(name) = &listing.artist
        && !names_guest(name)
        && album.album_artist.as_ref() != Some(name)
    {
        shown.push(TagChange {
            field: TagField::AlbumArtist,
            file: None,
            from: album.album_artist.clone(),
            to: name.clone(),
        });
        changes.push(Change::AlbumArtist(name.clone()));
    }
    // Titles by track number, only when Deezer lists the same tracks on one disc.
    let one_disc = album.tracks.iter().all(|t| t.disc.unwrap_or(1) <= 1);
    if one_disc && listing.tracks.len() == album.tracks.len() {
        for track in album.tracks.iter().filter(|t| t.generic_title) {
            let Some(number) = track.track else { continue };
            let Some((_, title)) = listing.tracks.iter().find(|(position, _)| *position == number) else { continue };
            if tagcheck::is_generic_title(Some(title)) {
                continue;
            }
            shown.push(TagChange {
                field: TagField::Title,
                file: Some(track.file.clone()),
                from: track.title.clone(),
                to: title.clone(),
            });
            changes.push(Change::Title(track.file.clone(), title.clone()));
        }
    }
    let cover_src = album.cover.and(listing.cover.clone());
    if changes.is_empty() && cover_src.is_none() {
        return None;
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
    Some(Proposal { album, changes, cover_src, finding })
}

impl Proposal {
    /// The fix for the album in `folder` were Deezer to say it came out in `year`.
    #[cfg(test)]
    pub(crate) fn year_for(root: &std::path::Path, folder: &str, year: &str) -> Option<Self> {
        let album = tagcheck::look(root, &root.join(folder))?;
        offer(album, &Listing { year: Some(year.to_owned()), artist: None, tracks: Vec::new(), cover: None })
    }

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

/// Read the library and look up every album that needs something. Each answer is kept, so a check only asks about what's
/// new to it, and one cut short (Deezer gone, a restart) carries on where it stopped.
async fn survey(app: AppState, root: PathBuf) -> Result<TagsCheck, String> {
    let (send, mut read) = tokio::sync::mpsc::channel(READ_AHEAD);
    let reading = tokio::task::spawn_blocking(move || {
        background::readable(&root)?;
        tagcheck::each(&root, &mut |total, album| send.blocking_send((total, album)).is_ok());
        Ok(())
    });
    let mut check = TagsCheck::default();
    let (mut done, mut missed, mut told) = (0, 0, None::<Instant>);
    while let Some((total, album)) = read.recv().await {
        check.albums += usize::from(album.is_some());
        if let Some(album) = album.filter(Album::needs_anything) {
            let known = answered(&app, &album, ASK_AGAIN_AFTER);
            let listing = match known {
                Some(known) => Some(known),
                None if missed < GIVE_UP_AFTER => ask(&app, &album).await.ok().inspect(|_| missed = 0),
                None => None,
            };
            if listing.is_none() {
                missed += 1;
                check.unreachable = true;
            }
            // What it said before still stands.
            match listing.or_else(|| answered(&app, &album, KEPT_FOR)) {
                Some(Some(listing)) => check.proposals.extend(offer(album, &listing)),
                Some(None) => check.unmatched += 1,
                None => {}
            }
        }
        done += 1;
        pick(&app).progress(done, total);
        if !check.proposals.is_empty() && told.is_none_or(|at| at.elapsed() >= TELL_EVERY) {
            told = Some(Instant::now());
            pick(&app).partial(check.clone());
        }
    }
    reading.await.unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_owned()))?;
    app.db.forget_lookups(Some(Database::ALBUM_LOOKUPS), KEPT_FOR);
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
    start_check(app, root, force);
    // Its list comes whole, so a quick first check is waited for, not only what it finds first.
    if pick(app).snapshot().value.is_none() {
        pick(app).settled(background::FIRST_WAIT).await;
    }
    let checked = pick(app).snapshot();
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

/// An image's bytes and file extension.
type Cover = (Vec<u8>, &'static str);

/// The cover at `src` (a Deezer image), when it really is a bigger image. `Err` when it couldn't be fetched just now.
async fn fetch_cover(app: &AppState, src: &str, current: Option<u32>) -> Result<Option<Cover>, Unreachable> {
    let response = app.music_http.get(src).send().await.map_err(|_| Unreachable)?;
    if response.status().is_server_error() || response.status() == StatusCode::TOO_MANY_REQUESTS {
        return Err(Unreachable);
    }
    if !response.status().is_success() {
        return Ok(None);
    }
    let ext = match response.headers().get("content-type").and_then(|v| v.to_str().ok()) {
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        Some("image/jpeg" | "image/jpg") => "jpg",
        _ => return Ok(None),
    };
    if response.content_length().is_some_and(|n| n > MAX_COVER_BYTES as u64) {
        return Ok(None);
    }
    let bytes = response.bytes().await.map_err(|_| Unreachable)?;
    Ok(better_cover(&bytes, current).then(|| (bytes.to_vec(), ext)))
}

/// Whether `bytes` are a cover worth putting in place of one `current` pixels on its longer side: bigger, and not
/// small itself, or the next check would offer to replace it all over again.
pub(crate) fn better_cover(bytes: &[u8], current: Option<u32>) -> bool {
    let side = tagcheck::image_size(bytes).map(|(w, h)| w.max(h));
    bytes.len() <= MAX_COVER_BYTES
        && side.is_some_and(|side| side > current.unwrap_or(0) && side >= tagcheck::SMALL_COVER)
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
        apply(&progress, &app, root, proposal, label, &by).await
    })
}

/// Make `proposal`'s changes, recorded in trash batch `batch`, which may hold nothing else yet: one that fails is
/// undone whole. The library stays `progress`'s job's until the write is done, even past its limit.
pub(crate) async fn apply_in(
    progress: &library_jobs::Progress,
    app: &AppState,
    root: &std::path::Path,
    proposal: &Proposal,
    batch: &str,
) -> Result<tagcheck::Applied, Failed> {
    let cover = match &proposal.cover_src {
        Some(src) => match fetch_cover(app, src, proposal.album.cover_size).await {
            Ok(Some(cover)) => Some(cover),
            Ok(None) => {
                without_cover(app, &proposal.album);
                return Err(Failed::new("no-cover", "Deezer's cover isn't any better. Nothing changed."));
            }
            Err(Unreachable) => {
                return Err(Failed::new("unreachable", "Couldn't fetch the new cover. Nothing changed."));
            }
        },
        None => None,
    };
    let (root, batch, album) = (root.to_path_buf(), batch.to_owned(), proposal.album.clone());
    let (changes, named, holding) = (proposal.changes.clone(), label(&proposal.finding), progress.clone());
    let kept = batch.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _holding = holding;
        library_jobs::writing(&root);
        let cover = cover.as_ref().map(|(bytes, ext)| (bytes.as_slice(), *ext));
        let result = tagcheck::apply(&root, &album, &changes, cover, &batch);
        // What couldn't go back stays in the trash, named, where it can still be undone.
        let mut stayed = false;
        if result.is_err() {
            stayed = !delune_library::tidy::undo(&root, &batch).is_ok_and(|left| left.is_empty());
            if stayed {
                delune_library::trash::describe(&root, &batch, &format!("Couldn't finish: {named}"));
            } else {
                let _ = std::fs::remove_dir_all(root.join(delune_library::trash::DIR).join(&batch));
            }
        }
        (result, stayed)
    })
    .await;
    match result {
        Ok((Ok(applied), _)) => Ok(applied),
        Ok((Err(tagcheck::ApplyError::Changed), _)) => {
            Err(Failed::new("changed", "The album changed since it was checked."))
        }
        Ok((Err(tagcheck::ApplyError::Io(e)), false)) => {
            Err(Failed::new("fix-failed", format!("That didn't work, and nothing changed: {e}.")))
        }
        Ok((Err(tagcheck::ApplyError::Io(e)), true)) => Err(Failed::new(
            "fix-failed",
            format!("That didn't work: {e}. Some files couldn't go back; undo it in Recent changes."),
        )
        .kept(&kept)),
        Err(_) => Err(Failed::new("fix-failed", "The fix stopped unexpectedly.")),
    }
}

pub(crate) async fn apply(
    progress: &library_jobs::Progress,
    app: &AppState,
    root: std::path::PathBuf,
    proposal: Proposal,
    label: String,
    by: &str,
) -> library_jobs::Outcome {
    let batch = delune_library::trash::batch_name();
    let applied = apply_in(progress, app, &root, &proposal, &batch).await?;
    delune_library::trash::describe(&root, &batch, &label);
    fixed(app, &proposal.finding.id);
    tracing::info!(%by, retagged = applied.retagged, cover = applied.cover, %batch, "fixed an album's tags");
    after_change_in(app, std::slice::from_ref(&proposal.finding.folder));
    Ok(Done { fixed: 1, batch: Some(batch), ..Done::default() })
}

/// Deezer's cover for `album` is no use, so it isn't offered again: only what else there is to fix.
pub(crate) fn without_cover(app: &AppState, album: &Album) {
    let Some(Some(mut listing)) = answered(app, album, KEPT_FOR) else { return };
    listing.cover = None;
    app.db.remember_lookup(&answer_key(album), &listing);
    pick(app).update(|check| {
        let Some(at) = check.proposals.iter().position(|p| p.album.id == album.id) else { return };
        match offer(album.clone(), &listing) {
            Some(rest) => check.proposals[at] = rest,
            None => drop(check.proposals.remove(at)),
        }
    });
}

/// `id`'s fix is made: it leaves the last check.
pub(crate) fn fixed(app: &AppState, id: &str) {
    pick(app).update(|check| check.proposals.retain(|p| p.finding.id != id));
}

/// What one fix is called in Recent changes.
pub(crate) fn label(finding: &TagFinding) -> String {
    format!("Fixed the tags of {} by {}", finding.album, finding.artist)
}
