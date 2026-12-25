//! How much room the library takes, and whose requests brought it: every album folder
//! delune imported belongs to the person whose download filled it last.
//!
//! People who manage others see everyone and the totals; anyone else sees their own
//! row only.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{AlbumSize, ApiError, DownloadJob, JobStatus, LibraryStorage, PersonStorage};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::library_health::{count, error};

/// How long a measure is reused: it reads the size of every file in the library.
const KEEP_FOR: Duration = Duration::from_secs(10 * 60);
const BIGGEST: usize = 10;

/// One measure of the library.
#[derive(Debug, Clone)]
pub struct Measured {
    at: Instant,
    root: PathBuf,
    unix_at: u64,
    library_bytes: u64,
    disk: Option<(u64, u64)>,
    people: Vec<PersonStorage>,
    biggest: Vec<AlbumSize>,
    /// Every `<artist>/<album>` folder and its size.
    pub(crate) albums: Vec<(String, u64)>,
    /// Whose request brought each imported album folder in.
    pub(crate) owners: HashMap<String, String>,
    /// Something changed since: still shown, but measured again in the background.
    stale: bool,
}

impl Measured {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    fn fresh(&self) -> bool {
        !self.stale && self.at.elapsed() < KEEP_FOR
    }
}

fn size_of(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => size_of(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// The `<artist>/<album>` folder a library-relative path is in.
fn album_folder(relative: &str) -> Option<String> {
    let mut parts = relative.trim_matches('/').split('/').filter(|p| !p.is_empty());
    let (artist, album) = (parts.next()?, parts.next()?);
    (!hidden(artist) && !hidden(album) && artist != ".." && album != "..").then(|| format!("{artist}/{album}"))
}

/// Who each imported album folder belongs to: whoever's download went there last.
fn owners(jobs: &[DownloadJob]) -> HashMap<String, (String, u64)> {
    let mut owners: HashMap<String, (String, u64)> = HashMap::new();
    for job in jobs.iter().filter(|j| j.status == JobStatus::Imported) {
        let (Some(who), Some(to)) = (&job.requested_by, &job.imported_to) else { continue };
        let Some(folder) = album_folder(to) else { continue };
        let at = job.imported_at.unwrap_or(job.created_at);
        if owners.get(&folder).is_none_or(|(_, before)| at >= *before) {
            owners.insert(folder, (who.clone(), at));
        }
    }
    owners
}

/// Measure the library at `root`, crediting folders as `jobs` say.
#[must_use]
pub fn measure(root: &Path, jobs: &[DownloadJob]) -> Measured {
    let mut library_bytes = 0;
    let mut albums: Vec<(String, u64)> = Vec::new();
    if let Ok(top) = fs::read_dir(root) {
        for entry in top.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if hidden(&name) {
                continue;
            }
            if kind.is_file() {
                library_bytes += entry.metadata().map_or(0, |m| m.len());
                continue;
            }
            if !kind.is_dir() {
                continue;
            }
            let Ok(inner) = fs::read_dir(entry.path()) else { continue };
            for album in inner.flatten() {
                let Ok(kind) = album.file_type() else { continue };
                if kind.is_file() {
                    library_bytes += album.metadata().map_or(0, |m| m.len());
                } else if kind.is_dir() {
                    let bytes = size_of(&album.path());
                    library_bytes += bytes;
                    albums.push((format!("{name}/{}", album.file_name().to_string_lossy()), bytes));
                }
            }
        }
    }
    let sizes: HashMap<&str, u64> = albums.iter().map(|(f, b)| (f.as_str(), *b)).collect();
    let mut people: HashMap<String, (u64, usize)> = HashMap::new();
    let mut owned: HashMap<String, String> = HashMap::new();
    for (folder, (who, _)) in owners(jobs) {
        if let Some(bytes) = sizes.get(folder.as_str()) {
            let row = people.entry(who.clone()).or_default();
            row.0 += bytes;
            row.1 += 1;
            owned.insert(folder, who);
        }
    }
    let mut people: Vec<PersonStorage> = people
        .into_iter()
        .map(|(username, (bytes, albums))| PersonStorage { username, bytes, albums: count(albums) })
        .collect();
    people.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.username.cmp(&b.username)));
    albums.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let biggest = albums
        .iter()
        .take(BIGGEST)
        .map(|(folder, bytes)| {
            // What the album is called, which its page goes by. Its folder's name can have the year in it.
            let (artist, album) = crate::unplayed::tagged(&root.join(folder)).unwrap_or_else(|| {
                let (artist, album) = folder.split_once('/').unwrap_or(("", folder));
                (artist.to_owned(), album.to_owned())
            });
            AlbumSize { artist, album, folder: folder.clone(), bytes: *bytes }
        })
        .collect();
    Measured {
        at: Instant::now(),
        root: root.to_path_buf(),
        unix_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        library_bytes,
        disk: disk(root),
        people,
        biggest,
        albums,
        owners: owned,
        stale: false,
    }
}

#[cfg(unix)]
fn disk(path: &Path) -> Option<(u64, u64)> {
    let stats = rustix::fs::statvfs(path).ok()?;
    Some((stats.f_blocks.saturating_mul(stats.f_frsize), stats.f_bavail.saturating_mul(stats.f_frsize)))
}

#[cfg(not(unix))]
fn disk(_: &Path) -> Option<(u64, u64)> {
    None
}

/// What `user` may see of `measured`.
fn view(measured: &Measured, user: &CurrentUser) -> LibraryStorage {
    let manager = user.permissions.people || user.permissions.settings;
    if manager {
        return LibraryStorage {
            library_bytes: Some(measured.library_bytes),
            disk_bytes: measured.disk.map(|d| d.0),
            disk_free_bytes: measured.disk.map(|d| d.1),
            people: measured.people.clone(),
            biggest: measured.biggest.clone(),
            measured_at: measured.unix_at,
        };
    }
    let own = measured.people.iter().find(|p| p.username == user.username).cloned().unwrap_or(PersonStorage {
        username: user.username.clone(),
        bytes: 0,
        albums: 0,
    });
    LibraryStorage {
        library_bytes: None,
        disk_bytes: None,
        disk_free_bytes: None,
        people: vec![own],
        biggest: Vec::new(),
        measured_at: measured.unix_at,
    }
}

/// `GET /api/v1/library/storage`: what the library takes on disk, and whose requests
/// brought it.
#[utoipa::path(
    get,
    operation_id = "library_storage",
    path = "/api/v1/library/storage",
    tag = "library",
    responses(
        (status = 200, description = "Sizes; only your own unless you manage people", body = LibraryStorage),
        (status = 409, description = "No library folder", body = ApiError),
    ),
)]
pub async fn storage(State(app): State<AppState>, user: CurrentUser) -> Response {
    match current(&app).await {
        Ok(measured) => Json(view(&measured, &user)).into_response(),
        Err(response) => *response,
    }
}

fn kept(app: &AppState, root: &Path) -> Option<Measured> {
    app.library_health
        .storage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .filter(|m| m.root == root)
}

/// How big the library was when last measured, for people who see its totals; nothing before the first measure.
pub(crate) fn total(app: &AppState, user: &CurrentUser) -> Option<u64> {
    view(&kept(app, app.library.library_dir.as_deref()?)?, user).library_bytes
}

/// When the library was last measured.
pub(crate) fn measured_at(app: &AppState) -> Option<u64> {
    Some(kept(app, app.library.library_dir.as_deref()?)?.unix_at)
}

/// The last measure: at once when there is one (measured again in the background when
/// it's old), else a new one.
pub(crate) async fn current(app: &AppState) -> Result<Measured, Box<Response>> {
    let Some(root) = app.library.library_dir.clone() else {
        return Err(Box::new(error(StatusCode::CONFLICT, "no-library", "No library folder is configured.")));
    };
    match kept(app, &root) {
        Some(measured) if measured.fresh() => Ok(measured),
        Some(measured) => {
            let app = app.clone();
            tokio::spawn(async move {
                let _ = measure_again(&app, root).await;
            });
            Ok(measured)
        }
        None => measure_again(app, root).await,
    }
}

/// Measure, once however many ask at the same time.
async fn measure_again(app: &AppState, root: PathBuf) -> Result<Measured, Box<Response>> {
    let _one_at_a_time = app.library_health.measuring.lock().await;
    if let Some(measured) = kept(app, &root).filter(Measured::fresh) {
        return Ok(measured);
    }
    let jobs = app.downloads.list();
    let changes = app.library_health.changes();
    let Ok(mut measured) = tokio::task::spawn_blocking(move || measure(&root, &jobs)).await else {
        return Err(Box::new(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "measure-failed",
            "Measuring stopped unexpectedly.",
        )));
    };
    // Kept even when the library changed while it ran (on a busy library it always does):
    // shown, and measured again next time.
    measured.stale = app.library_health.changes() != changes;
    *app.library_health.storage.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(measured.clone());
    Ok(measured)
}

/// A measure that's up to date, measured now when the last one isn't.
pub(crate) async fn fresh(app: &AppState) -> Result<Measured, Box<Response>> {
    let Some(root) = app.library.library_dir.clone() else {
        return Err(Box::new(error(StatusCode::CONFLICT, "no-library", "No library folder is configured.")));
    };
    measure_again(app, root).await
}

/// The library changed: the next look shows the last measure and measures again.
pub(crate) fn changed(scan: &crate::library_health::LastScan) {
    scan.changes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(measured) = scan.storage.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
        measured.stale = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_folders_stay_inside_the_library() {
        assert_eq!(album_folder("Burial/Untrue/01.flac").as_deref(), Some("Burial/Untrue"));
        assert_eq!(album_folder("Burial/Untrue").as_deref(), Some("Burial/Untrue"));
        assert_eq!(album_folder("Burial"), None);
        assert_eq!(album_folder("../x/y"), None);
        assert_eq!(album_folder(".delune-trash/1/x"), None);
    }
}
