//! Albums nobody plays: every album in the library that no one delune can read plays
//! for has played, biggest first, so they can go to the trash to free up room.
//!
//! Plays come from Navidrome, per person (Subsonic tells each person only their own):
//! delune's own account, and everyone delune holds a Navidrome key for. Each album
//! folder is matched to Navidrome's album by the tags of a track in it, or by its
//! folder names, and only where exactly one album fits.
//!
//! Removing moves the whole folder into the library's trash, where Undo (here, or under
//! Recent changes) puts it back. Only someone with the delete permission, or whoever's
//! request brought the album in, may remove it or put it back.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::path::Path;
use std::sync::PoisonError;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, LibraryJob, LibraryJobKind, UnplayedAlbum, UnplayedAlbums};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::artwork::normalize;
use crate::library_health::error;
use crate::library_jobs::{self, Done, Failed, Need, Plan};

/// How long a look is reused before it's done again in the background.
const KEEP_FOR: Duration = Duration::from_secs(15 * 60);
/// Albums read from Navidrome per request, and pages at most.
const PAGE: u32 = 500;
const PAGES: u32 = 100;
/// Who removed what, so they (and nobody else without the delete permission) can undo it.
const REMOVALS: &str = "library-removals";
const AUDIO: &[&str] = &["flac", "mp3", "m4a", "aac", "ogg", "opus", "wav", "aiff", "aif", "alac", "wv", "ape", "dsf"];

/// The last look.
#[derive(Debug, Clone)]
pub struct Found {
    at: Instant,
    unix_at: u64,
    albums: Vec<UnplayedAlbum>,
    stale: bool,
}

impl Found {
    fn fresh(&self) -> bool {
        !self.stale && self.at.elapsed() < KEEP_FOR
    }
}

/// An album as Navidrome lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub artist: String,
    pub album: String,
    pub added_at: Option<u64>,
    pub cover: Option<String>,
}

/// An album folder in the library, and what its tracks say it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// `<artist>/<album>`, library-relative.
    pub folder: String,
    pub bytes: u64,
    /// Album artist and album from a track's tags.
    pub tagged: Option<(String, String)>,
    pub owner: Option<String>,
}

fn key(artist: &str, album: &str) -> Option<String> {
    let (artist, album) = (normalize(artist), normalize(album));
    (!artist.is_empty() && !album.is_empty()).then(|| format!("{artist}\u{1f}{album}"))
}

/// Folder names say less than tags: "Untrue (2007)" is the album "Untrue".
fn folder_key(folder: &str) -> Option<String> {
    let (artist, album) = folder.split_once('/')?;
    let album = album.trim();
    let album = match album.rsplit_once(['(', '[']) {
        Some((name, year)) if year.trim_end_matches([')', ']']).chars().all(|c| c.is_ascii_digit()) => name.trim(),
        _ => album,
    };
    key(artist, album)
}

/// The albums in `folders` that Navidrome lists as `albums` and that aren't in
/// `played`, biggest first. A folder counts only when exactly one listed album fits it
/// and no other folder fits that album.
#[must_use]
pub fn never_played<S: BuildHasher>(
    folders: &[Folder],
    albums: &[Listed],
    played: &HashSet<String, S>,
) -> Vec<UnplayedAlbum> {
    let mut by_key: HashMap<String, Vec<&Listed>> = HashMap::new();
    for album in albums {
        if let Some(k) = key(&album.artist, &album.album) {
            by_key.entry(k).or_default().push(album);
        }
    }
    let fits = |folder: &Folder| -> Option<&Listed> {
        let tagged = folder.tagged.as_ref().and_then(|(artist, album)| key(artist, album));
        [tagged, folder_key(&folder.folder)].into_iter().flatten().find_map(|k| match by_key.get(&k)?.as_slice() {
            [one] => Some(*one),
            _ => None,
        })
    };
    let matched: Vec<(&Folder, &Listed)> = folders.iter().filter_map(|f| fits(f).map(|a| (f, a))).collect();
    let mut taken: HashMap<&str, usize> = HashMap::new();
    for (_, album) in &matched {
        *taken.entry(album.id.as_str()).or_default() += 1;
    }
    let mut out: Vec<UnplayedAlbum> = matched
        .into_iter()
        .filter(|(_, album)| taken.get(album.id.as_str()) == Some(&1) && !played.contains(&album.id))
        .map(|(folder, album)| UnplayedAlbum {
            id: album.id.clone(),
            folder: folder.folder.clone(),
            artist: album.artist.clone(),
            album: album.album.clone(),
            bytes: folder.bytes,
            added_at: album.added_at,
            cover: album.cover.clone(),
            owner: folder.owner.clone(),
        })
        .collect();
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.folder.cmp(&b.folder)));
    out
}

/// A track's album artist and album, from the first audio file in `dir` (or a disc
/// folder in it).
pub(crate) fn tagged(dir: &Path) -> Option<(String, String)> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    entries.sort();
    let audio = |p: &Path| {
        p.is_file()
            && p.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
    };
    let first = entries.iter().find(|p| audio(p)).cloned().or_else(|| {
        entries.iter().filter(|p| p.is_dir()).find_map(|sub| {
            let mut inner: Vec<_> = std::fs::read_dir(sub).ok()?.flatten().map(|e| e.path()).collect();
            inner.sort();
            inner.into_iter().find(|p| audio(p))
        })
    })?;
    let id = delune_library::tidy::identity(&first).ok()?;
    let artist = id.album_artists.first().cloned().or(id.artist)?;
    Some((artist, id.album?))
}

fn seconds(stamp: Option<&str>) -> Option<u64> {
    stamp?.parse::<jiff::Timestamp>().ok().and_then(|t| u64::try_from(t.as_second()).ok())
}

fn cover(id: &str, cover_art: Option<&str>) -> String {
    let art = cover_art.map_or_else(|| format!("al-{id}"), str::to_owned);
    let encoded: String = url::form_urlencoded::byte_serialize(art.as_bytes()).collect();
    format!("/api/v1/library/cover/{encoded}")
}

/// Everyone delune can read plays for: its own account, and everyone with a key.
fn people(app: &AppState) -> Vec<String> {
    let mut people = app.navidrome_keys.people();
    if let Some((_, own)) = &app.navidrome_account
        && !people.iter().any(|p| p.eq_ignore_ascii_case(own))
    {
        people.push(own.clone());
    }
    people
}

/// Every album Navidrome holds, and the ids of those anyone has played.
async fn read_navidrome(app: &AppState) -> Result<(Vec<Listed>, HashSet<String>), String> {
    let Some(client) = app.navidrome.clone() else { return Err("No Navidrome is connected.".into()) };
    let mut albums = Vec::new();
    let mut played = HashSet::new();
    for page in 0..PAGES {
        let batch = client.albums(page * PAGE, PAGE).await.map_err(|e| e.to_string())?;
        let short = batch.len() < usize::try_from(PAGE).unwrap_or(usize::MAX);
        for a in batch {
            if a.play_count.unwrap_or(0) > 0 || a.played.is_some() {
                played.insert(a.id.clone());
            }
            albums.push(Listed {
                cover: Some(cover(&a.id, a.cover_art.as_deref())),
                added_at: seconds(a.created.as_deref()),
                artist: a.artist.unwrap_or_default(),
                album: a.name,
                id: a.id,
            });
        }
        if short {
            break;
        }
    }
    for username in people(app) {
        let Some(client) = crate::diary::client_for(app, &username) else { continue };
        for kind in ["frequent", "recent"] {
            for page in 0..PAGES {
                let batch = client.album_list(kind, page * PAGE, PAGE).await.map_err(|e| e.to_string())?;
                let short = batch.len() < usize::try_from(PAGE).unwrap_or(usize::MAX);
                played.extend(batch.into_iter().filter(|a| a.play_count.unwrap_or(1) > 0).map(|a| a.id));
                if short {
                    break;
                }
            }
        }
    }
    Ok((albums, played))
}

/// Look again, once however many ask at the same time.
async fn look_again(app: &AppState) -> Result<Found, Box<Response>> {
    let _one_at_a_time = app.library_health.finding.lock().await;
    if let Some(found) = kept(app).filter(Found::fresh) {
        return Ok(found);
    }
    let changes = app.library_health.changes();
    let measured = crate::storage::fresh(app).await?;
    let (albums, played) = read_navidrome(app).await.map_err(|e| {
        tracing::warn!(error = %e, "couldn't read albums and plays from Navidrome");
        Box::new(error(StatusCode::BAD_GATEWAY, "navidrome", "Couldn't read plays from Navidrome."))
    })?;
    let found = tokio::task::spawn_blocking(move || {
        let root = measured.root();
        let folders: Vec<Folder> = measured
            .albums
            .iter()
            .map(|(folder, bytes)| Folder {
                folder: folder.clone(),
                bytes: *bytes,
                tagged: tagged(&root.join(folder)),
                owner: measured.owners.get(folder).cloned(),
            })
            .collect();
        never_played(&folders, &albums, &played)
    })
    .await
    .map_err(|_| Box::new(error(StatusCode::INTERNAL_SERVER_ERROR, "look-failed", "Looking stopped unexpectedly.")))?;
    let found = Found {
        at: Instant::now(),
        unix_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        albums: found,
        stale: app.library_health.changes() != changes,
    };
    let mut kept = app.library_health.unplayed.lock().unwrap_or_else(PoisonError::into_inner);
    // The library changed while it ran (a remove or undo finished): the list as those left
    // it is truer than this look. It's looked at again next time.
    if found.stale
        && let Some(kept) = kept.as_mut()
    {
        kept.stale = true;
        return Ok(kept.clone());
    }
    *kept = Some(found.clone());
    Ok(found)
}

fn kept(app: &AppState) -> Option<Found> {
    app.library_health.unplayed.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The last look at once when there is one (looked at again in the background when
/// it's old), else a new one.
async fn current(app: &AppState) -> Result<Found, Box<Response>> {
    match kept(app) {
        Some(found) if found.fresh() => Ok(found),
        Some(found) => {
            let app = app.clone();
            tokio::spawn(async move {
                let _ = look_again(&app).await;
            });
            Ok(found)
        }
        None => look_again(app).await,
    }
}

/// How many albums `list` shows `user`, from the last look; nothing before the first.
pub(crate) fn count(app: &AppState, user: &CurrentUser) -> Option<usize> {
    kept(app).map(|found| found.albums.iter().filter(|a| user.can_remove(a.owner.as_deref())).count())
}

/// Measure the library and look for albums nobody plays, in the background, when the last look is old. One at a
/// time; clients hear `library` changed when it's done.
pub(crate) fn refresh(app: &AppState) {
    if kept(app).is_some_and(|found| found.fresh()) || app.library_health.finding.try_lock().is_err() {
        return;
    }
    let known = |app: &AppState| (kept(app).map(|found| found.unix_at), crate::storage::measured_at(app));
    let (app, before) = (app.clone(), known(app));
    tokio::spawn(async move {
        if look_again(&app).await.is_err() {
            // Without Navidrome there's no look, and still a measure.
            let _ = crate::storage::fresh(&app).await;
        }
        // Only news: whoever hears it asks again, which would start another look that can't be done either.
        if known(&app) != before {
            crate::events::changed(&app, crate::events::Topic::Library);
        }
    });
}

/// `GET /api/v1/library/unplayed`: albums nobody has played, biggest first.
#[utoipa::path(
    get,
    operation_id = "library_unplayed",
    path = "/api/v1/library/unplayed",
    tag = "library",
    responses(
        (status = 200, description = "Everyone's with the delete permission, else your own", body = UnplayedAlbums),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 502, description = "Navidrome couldn't be read", body = ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Response {
    if app.library.library_dir.is_none() {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    }
    match current(&app).await {
        Ok(found) => Json(UnplayedAlbums {
            albums: found.albums.into_iter().filter(|a| user.can_remove(a.owner.as_deref())).collect(),
            measured_at: found.unix_at,
        })
        .into_response(),
        Err(response) => *response,
    }
}

/// An album someone moved to the trash from here.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Removal {
    by: String,
    album: UnplayedAlbum,
    /// Put back already: putting it back again changes nothing.
    #[serde(default)]
    restored: bool,
}

fn removals(app: &AppState) -> HashMap<String, Removal> {
    app.db.load(REMOVALS).unwrap_or_default()
}

/// The library changed: what's shown stays, and is looked at again in the background.
pub(crate) fn changed(scan: &crate::library_health::LastScan) {
    if let Some(found) = scan.unplayed.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        found.stale = true;
    }
}

fn show(app: &AppState, change: impl FnOnce(&mut Vec<UnplayedAlbum>)) {
    if let Some(found) = app.library_health.unplayed.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        change(&mut found.albums);
    }
}

fn put_in_list(app: &AppState, album: &UnplayedAlbum) {
    show(app, |albums| {
        if !albums.iter().any(|a| a.id == album.id) {
            albums.push(album.clone());
            albums.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.folder.cmp(&b.folder)));
        }
    });
}

/// `DELETE /api/v1/library/unplayed/{id}`: move an album nobody plays to the trash, in
/// the background. It leaves the list at once; the finished job names the batch that
/// puts it back.
#[utoipa::path(
    delete,
    operation_id = "library_unplayed_remove",
    path = "/api/v1/library/unplayed/{id}",
    tag = "library",
    params(("id" = String, Path, description = "Navidrome's album id")),
    responses(
        (status = 202, description = "Moving to the trash", body = LibraryJob),
        (status = 404, description = "Not in the last look, or not yours", body = ApiError),
    ),
)]
pub async fn remove(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    // Someone else's album looks exactly like a missing one.
    let album = kept(&app).and_then(|f| f.albums.into_iter().find(|a| a.id == id));
    let Some(album) = album.filter(|a| user.can_remove(a.owner.as_deref())) else {
        return error(StatusCode::NOT_FOUND, "not-found", "That album isn't there any more.");
    };
    show(&app, |albums| albums.retain(|a| a.id != id));
    let about = format!("Removed {} by {}", album.album, album.artist);
    let plan = Plan { kind: LibraryJobKind::UnplayedRemove, need: Need::Anyone, label: about.clone(), items: vec![id] };
    let by = user.username.clone();
    library_jobs::start(&app, &user, plan, move |progress| async move {
        let app = progress.app_state();
        let batch = delune_library::trash::batch_name();
        let moved = tokio::task::spawn_blocking({
            let (root, batch, folder, holding) = (root.clone(), batch.clone(), album.folder.clone(), progress.clone());
            move || {
                // The library stays this job's until the files are moved, even past its limit.
                let _holding = holding;
                library_jobs::writing(&root);
                let moved = delune_library::trash::put_folder(&root, &folder, &batch)?;
                delune_library::trash::describe(&root, &batch, &about);
                Ok::<_, std::io::Error>(moved)
            }
        })
        .await;
        let failed = match moved {
            Ok(Ok(moved)) => {
                let mut removals = removals(&app);
                let trash = root.join(delune_library::trash::DIR);
                removals.retain(|b, _| trash.join(b).is_dir());
                removals.insert(batch.clone(), Removal { by: by.clone(), album: album.clone(), restored: false });
                app.db.save(REMOVALS, &removals);
                tracing::info!(%by, folder = %album.folder, files = moved.len(), %batch, "moved an album nobody plays to the trash");
                crate::library_health::after_change_in(&app, std::slice::from_ref(&album.folder));
                return Ok(Done { fixed: 1, batch: Some(batch), ..Done::default() });
            }
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Failed::new("not-found", "That album isn't there any more.")
            }
            Ok(Err(e)) => {
                tracing::warn!(error = %e, folder = %album.folder, "couldn't move an album to the trash");
                Failed::new("remove-failed", "That didn't work, and nothing changed.")
            }
            Err(_) => Failed::new("remove-failed", "Removing stopped unexpectedly."),
        };
        if failed.code != "not-found" {
            put_in_list(&app, &album);
        }
        Err(failed)
    })
}

/// `POST /api/v1/library/unplayed/undo/{batch}`: put a removed album back, in the
/// background. Putting back one that's back already changes nothing and ends done.
#[utoipa::path(
    post,
    operation_id = "library_unplayed_undo",
    path = "/api/v1/library/unplayed/undo/{batch}",
    tag = "library",
    params(("batch" = String, Path)),
    responses(
        (status = 202, description = "Putting back", body = LibraryJob),
        (status = 404, description = "Not a removal of yours", body = ApiError),
    ),
)]
pub async fn undo(State(app): State<AppState>, user: CurrentUser, UrlPath(batch): UrlPath<String>) -> Response {
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let Some(removal) =
        removals(&app).get(&batch).cloned().filter(|r| user.permissions.delete || r.by == user.username)
    else {
        return error(StatusCode::NOT_FOUND, "not-found", "There's nothing of yours to put back.");
    };
    let label = format!("Put back {} by {}", removal.album.album, removal.album.artist);
    let plan = Plan { kind: LibraryJobKind::UnplayedUndo, need: Need::Anyone, label, items: vec![batch.clone()] };
    let by = user.username.clone();
    library_jobs::start(&app, &user, plan, move |progress| async move {
        let app = progress.app_state();
        if removal.restored {
            return Ok(Done { batch: Some(batch), ..Done::default() });
        }
        let result = tokio::task::spawn_blocking({
            let (root, batch, holding) = (root.clone(), batch.clone(), progress.clone());
            move || {
                // The library stays this job's until the files are back, even past its limit.
                let _holding = holding;
                library_jobs::writing(&root);
                delune_library::tidy::undo(&root, &batch)
            }
        })
        .await;
        match result {
            Ok(Ok(left)) => {
                if left.is_empty() {
                    let mut removals = removals(&app);
                    if let Some(r) = removals.get_mut(&batch) {
                        r.restored = true;
                    }
                    app.db.save(REMOVALS, &removals);
                }
                // Back in the list at once; the look in the background confirms it.
                put_in_list(&app, &removal.album);
                tracing::info!(%by, removed_by = %removal.by, %batch, "put a removed album back");
                crate::library_health::after_change_in(&app, std::slice::from_ref(&removal.album.folder));
                Ok(Done { fixed: 1, batch: Some(batch), left, ..Done::default() })
            }
            Ok(Err(e)) => Err(Failed::new("restore-failed", e.to_string())),
            Err(_) => Err(Failed::new("restore-failed", "Restoring stopped unexpectedly.")),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(id: &str, artist: &str, album: &str) -> Listed {
        Listed { id: id.into(), artist: artist.into(), album: album.into(), added_at: Some(10), cover: None }
    }

    fn folder(path: &str, bytes: u64, tagged: Option<(&str, &str)>) -> Folder {
        Folder {
            folder: path.into(),
            bytes,
            tagged: tagged.map(|(a, b)| (a.into(), b.into())),
            owner: Some("sam".into()),
        }
    }

    #[test]
    fn only_albums_nobody_played_biggest_first() {
        let albums = [
            listed("a1", "Burial", "Untrue"),
            listed("a2", "Four Tet", "Rounds"),
            listed("a3", "Björk", "Homogenic"),
            listed("a4", "Nobody", "Not On Disk"),
        ];
        let folders = [
            folder("Burial/Untrue (2007)", 300, None),
            folder("Four Tet/Rounds", 500, Some(("Four Tet", "Rounds"))),
            // Tags win over a folder named some other way.
            folder("Bjork/1997 - Homogenic", 900, Some(("Björk", "Homogenic"))),
            folder("Unknown/Mystery", 9_000, None),
        ];
        let played: HashSet<String> = ["a2".to_owned()].into();
        let found = never_played(&folders, &albums, &played);
        let rows: Vec<(&str, &str, u64)> = found.iter().map(|a| (a.id.as_str(), a.folder.as_str(), a.bytes)).collect();
        assert_eq!(rows, [("a3", "Bjork/1997 - Homogenic", 900), ("a1", "Burial/Untrue (2007)", 300)]);
        assert_eq!(found[0].owner.as_deref(), Some("sam"));
        assert_eq!(found[0].added_at, Some(10));
    }

    #[test]
    fn nothing_is_guessed_when_two_could_fit() {
        let albums = [listed("a1", "Burial", "Untrue"), listed("a2", "Burial", "Untrue")];
        assert!(never_played(&[folder("Burial/Untrue", 1, None)], &albums, &HashSet::new()).is_empty());
        // Two folders for one album: neither is offered.
        let one = [listed("a1", "Burial", "Untrue")];
        let two = [folder("Burial/Untrue", 1, None), folder("Burial/Untrue [2007]", 2, None)];
        assert!(never_played(&two, &one, &HashSet::new()).is_empty());
    }
}
