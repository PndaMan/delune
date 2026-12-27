//! Adding music you already have: tracks, a folder or a zip, uploaded from the browser.
//!
//! An upload becomes a download like any other. Its files go through the same checks
//! (do they play, are they really lossless), are named from their tags, join an album
//! already in the library, and wait for review unless the uploader may import directly.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Body,
    extract::{Multipart, Path as UrlPath, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, FinishUpload, UploadIncomplete, UploadReceived, UploadSession};
use futures_util::StreamExt as _;
use tokio::io::AsyncWriteExt as _;

use crate::AppState;
use crate::accounts::CurrentUser;

/// The most one upload may add up to, unpacked.
pub const MAX_UPLOAD: u64 = 20 * 1024 * 1024 * 1024;

/// The most one piece of a session upload may carry. Well under Cloudflare's 100 MB.
pub const MAX_CHUNK: u64 = 64 * 1024 * 1024;

/// Sessions nobody has touched for this long are thrown away.
const SESSION_IDLE: Duration = Duration::from_secs(24 * 60 * 60);

const MAX_SESSION_FILES: usize = 10_000;

const AUDIO: &[&str] = &["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape"];
const IMAGES: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// What an upload's job is named after, in place of a Soulseek user.
const SOURCE: &str = "upload";

/// Whether this job is music someone uploaded.
pub(crate) fn is_upload(job: &delune_core::api::DownloadJob) -> bool {
    job.folder.is_empty() && job.username == SOURCE
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

fn extension(name: &str) -> String {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

/// Whether delune keeps a file of this name.
fn wanted(name: &str) -> bool {
    let ext = extension(name);
    AUDIO.contains(&ext.as_str()) || IMAGES.contains(&ext.as_str())
}

/// A safe, unused file name in the staging folder for `name` (which may carry a path).
fn slot(staging: &Path, taken: &mut HashSet<String>, name: &str) -> Option<PathBuf> {
    let base = Path::new(&name.replace('\\', "/")).file_name()?.to_str()?.trim().to_owned();
    let base: String = base
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    // Hidden files, like macOS's "._song.flac" shadows, aren't music.
    if base.is_empty() || base.starts_with('.') {
        return None;
    }
    let (stem, ext) = match base.rsplit_once('.') {
        Some((stem, ext)) if ext.len() <= 16 => (stem.to_owned(), format!(".{ext}")),
        _ => (base.clone(), String::new()),
    };
    // File systems take 255 bytes a name: a longer one is cut, keeping its extension and room
    // for a " (12)".
    let stem = cut_to(stem.trim_end(), MAX_NAME - ext.len() - 8).to_owned();
    let mut candidate = format!("{stem}{ext}");
    let mut n = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{stem} ({n}){ext}");
        n += 1;
    }
    Some(staging.join(candidate))
}

/// The longest file name delune writes, in bytes.
const MAX_NAME: usize = 240;

/// `text` cut to at most `bytes` bytes, on a character boundary.
fn cut_to(text: &str, bytes: usize) -> &str {
    if text.len() <= bytes {
        return text;
    }
    let mut end = bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Unpack the music and pictures in `archive` into `staging`, flat. Returns what it wrote.
fn unzip(archive: &Path, staging: &Path, taken: &mut HashSet<String>, budget: u64) -> Result<u64, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "That isn't a readable zip.".to_owned())?;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|_| "The zip is damaged.".to_owned())?;
        let Some(relative) = entry.enclosed_name() else { continue };
        let name = relative.to_string_lossy().into_owned();
        // macOS adds "__MACOSX/._name" shadows of every file.
        if entry.is_dir() || !wanted(&name) || name.contains("__MACOSX") {
            continue;
        }
        let Some(path) = slot(staging, taken, &name) else { continue };
        let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let room = budget.saturating_sub(total);
        let written = std::io::copy(&mut (&mut entry).take(room + 1), &mut out).map_err(|e| e.to_string())?;
        if written > room {
            return Err("That zip unpacks to far more than delune takes in one upload.".into());
        }
        total += written;
    }
    Ok(total)
}

/// The album and artist the uploaded files are tagged with, most common first.
fn tagged_release(staging: &Path) -> (Option<String>, Option<String>) {
    let mut albums: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut artists: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let Ok(entries) = std::fs::read_dir(staging) else { return (None, None) };
    for entry in entries.flatten().take(200) {
        let path = entry.path();
        if !AUDIO.contains(&extension(&path.to_string_lossy()).as_str()) {
            continue;
        }
        let Ok(info) = delune_library::inspect::inspect(&path) else { continue };
        if let Some(album) = info.tags.album {
            *albums.entry(album).or_default() += 1;
        }
        if let Some(artist) = info.tags.album_artist.or(info.tags.artist) {
            *artists.entry(artist).or_default() += 1;
        }
    }
    let top = |m: std::collections::HashMap<String, usize>| m.into_iter().max_by_key(|(_, n)| *n).map(|(v, _)| v);
    (top(albums), top(artists))
}

/// `POST /api/v1/uploads`: multipart with `file` fields (tracks, pictures or zips), and
/// optionally `title`, `artist`, `follow` (`true` to keep the album complete), and
/// `target_artist` with `target_album` for the library album the tracks fill in.
#[utoipa::path(
    post,
    operation_id = "uploads_create",
    path = "/api/v1/uploads",
    tag = "downloads",
    request_body(content_type = "multipart/form-data", description = "Files, and optional title, artist and follow"),
    responses(
        (status = 200, description = "Added, and being checked", body = delune_core::api::DownloadJob),
        (status = 400, description = "Nothing usable was uploaded", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
#[allow(clippy::too_many_lines, reason = "one pass over the form's fields, then one answer")]
pub async fn create(State(app): State<AppState>, user: CurrentUser, mut form: Multipart) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.download, "add music") {
        return denied;
    }
    let (job, _cancel) = crate::downloads::begin_external(&app, SOURCE, "Upload", None, &user.username);
    let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
    if let Err(e) = tokio::fs::create_dir_all(&staging).await {
        crate::downloads::finish_external(&app, &job.id, Err(format!("Couldn't store the upload: {e}"))).await;
        return error(StatusCode::INTERNAL_SERVER_ERROR, "store-failed", "Couldn't store the upload.");
    }

    let mut taken = HashSet::new();
    let (mut title, mut artist, mut follow) = (None, None, false);
    let (mut target_artist, mut target_album) = (None, None);
    let mut total = 0u64;
    let mut failure: Option<String> = None;
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(e) => {
                failure = Some(format!("The upload was interrupted: {e}"));
                break;
            }
        };
        match field.name().unwrap_or_default() {
            "title" => title = field.text().await.ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()),
            "artist" => artist = field.text().await.ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()),
            "follow" => follow = field.text().await.is_ok_and(|t| t == "true"),
            "target_artist" => target_artist = field.text().await.ok(),
            "target_album" => target_album = field.text().await.ok(),
            "file" => {
                let name = field.file_name().unwrap_or_default().to_owned();
                let zip = extension(&name) == "zip";
                if !zip && !wanted(&name) {
                    continue;
                }
                let target = if zip {
                    Some(staging.join(format!(".upload-{}.zip", taken.len())))
                } else {
                    slot(&staging, &mut taken, &name)
                };
                let Some(target) = target else { continue };
                if let Err(e) = write_field(field, &target, MAX_UPLOAD.saturating_sub(total)).await {
                    failure = Some(e);
                    break;
                }
                let size = tokio::fs::metadata(&target).await.map_or(0, |m| m.len());
                if zip {
                    let (archive, into, budget) = (target.clone(), staging.clone(), MAX_UPLOAD.saturating_sub(total));
                    let mut names = std::mem::take(&mut taken);
                    let unpacked = tokio::task::spawn_blocking(move || {
                        let result = unzip(&archive, &into, &mut names, budget);
                        let _ = std::fs::remove_file(&archive);
                        (result, names)
                    })
                    .await;
                    match unpacked {
                        Ok((Ok(written), names)) => {
                            taken = names;
                            total += written;
                        }
                        Ok((Err(e), _)) => {
                            failure = Some(e);
                            break;
                        }
                        Err(_) => {
                            failure = Some("Couldn't unpack the zip.".into());
                            break;
                        }
                    }
                } else {
                    total += size;
                }
            }
            _ => {}
        }
    }

    let target = target_artist.zip(target_album).map(|(artist, album)| delune_core::api::TargetAlbum { artist, album });
    let target = match crate::library::check_target(&app, &user, target).await {
        Ok(target) => target,
        Err(refused) => {
            crate::downloads::finish_external(&app, &job.id, Err("It wasn't added.".into())).await;
            return *refused;
        }
    };
    crate::downloads::aim(&app, &job.id, target);
    let outcome = match failure {
        Some(reason) => Err(reason),
        None if taken.is_empty() => {
            Err("No music was in the upload. delune takes audio files, pictures and zips of them.".into())
        }
        None => Ok(()),
    };
    if outcome.is_ok() {
        name_and_follow(&app, &job.id, &staging, (title, artist), follow.then_some(user.username.as_str())).await;
    }
    let failed = outcome.as_ref().err().cloned();
    crate::downloads::finish_external(&app, &job.id, outcome).await;
    if let Some(message) = failed {
        return error(StatusCode::BAD_REQUEST, "upload-failed", &message);
    }
    let job = app.downloads.list().into_iter().find(|j| j.id == job.id);
    job.map_or_else(|| StatusCode::NO_CONTENT.into_response(), |job| Json(job).into_response())
}

/// Name the upload after what its files say (unless told), and follow the album for
/// `follower` if asked.
async fn name_and_follow(
    app: &AppState,
    id: &str,
    staging: &Path,
    (title, artist): (Option<String>, Option<String>),
    follower: Option<&str>,
) {
    let dir = staging.to_path_buf();
    let (album, by) = tokio::task::spawn_blocking(move || tagged_release(&dir)).await.unwrap_or_default();
    let (title, artist) = (title.or(album), artist.or(by));
    app.downloads.retitle(id, title.as_deref().unwrap_or("Upload"), artist.as_deref());
    if let (Some(who), Some(album)) = (follower, title) {
        let (app, who) = (app.clone(), who.to_owned());
        tokio::spawn(async move {
            if let Err(message) = crate::automation::follow_album_for(&app, &who, artist.as_deref(), &album).await {
                tracing::info!(%album, %message, "couldn't follow an uploaded album");
            }
        });
    }
}

async fn write_field(mut field: axum::extract::multipart::Field<'_>, path: &Path, budget: u64) -> Result<(), String> {
    let mut file = tokio::fs::File::create(path).await.map_err(|e| format!("Couldn't store the upload: {e}"))?;
    let mut written = 0u64;
    while let Some(chunk) = field.chunk().await.map_err(|e| format!("The upload was interrupted: {e}"))? {
        written += chunk.len() as u64;
        if written > budget {
            return Err("That's more than delune takes in one upload (20 GB).".into());
        }
        file.write_all(&chunk).await.map_err(|e| format!("Couldn't store the upload: {e}"))?;
    }
    file.flush().await.map_err(|e| e.to_string())
}

/// Uploads arriving in pieces: one request per piece of each file, then a finish. Files can
/// arrive side by side and in any order; the pieces of one file come one after another.
#[derive(Debug, Default)]
pub struct Sessions {
    inner: std::sync::Mutex<HashMap<String, Session>>,
    /// Sessions already finished, by id: their owner and job, so a finish sent again (its answer
    /// was lost on the way) gets the same job instead of a second upload.
    finished: std::sync::Mutex<HashMap<String, Finished>>,
}

#[derive(Debug)]
struct Finished {
    owner: String,
    job: String,
    at: Instant,
}

#[derive(Debug)]
struct Session {
    owner: String,
    dir: PathBuf,
    /// Each file by index. One not sent yet is empty.
    files: Vec<Part>,
    touched: Instant,
    /// Bytes of pieces still arriving, so pieces sent side by side can't pass the limit together.
    arriving: u64,
}

#[derive(Debug, Default)]
struct Part {
    name: String,
    /// How much of it has arrived.
    received: u64,
    /// A piece of it is being written; another for the same file waits its turn.
    busy: bool,
}

impl Session {
    fn total(&self) -> u64 {
        self.files.iter().map(|p| p.received).sum()
    }

    fn busy(&self) -> bool {
        self.files.iter().any(|p| p.busy)
    }
}

fn sessions_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("upload-sessions")
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn finished(&self) -> std::sync::MutexGuard<'_, HashMap<String, Finished>> {
        self.finished.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Forget sessions left idle, and their files.
    fn sweep(&self) {
        self.finished().retain(|_, f| f.at.elapsed() <= SESSION_IDLE);
        let stale: Vec<PathBuf> = {
            let mut sessions = self.lock();
            let old: Vec<String> = sessions
                .iter()
                .filter(|(_, s)| !s.busy() && s.touched.elapsed() > SESSION_IDLE)
                .map(|(id, _)| id.clone())
                .collect();
            old.iter().filter_map(|id| sessions.remove(id)).map(|s| s.dir).collect()
        };
        for dir in stale {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Remove what an earlier run left in the sessions folder; sessions don't outlive it.
pub fn clear_sessions(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(sessions_dir(data_dir));
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct ChunkQuery {
    /// The file's name, as the person has it.
    name: String,
    /// Where this piece starts in the file.
    offset: u64,
}

/// `POST /api/v1/uploads/sessions`: start an upload sent in pieces.
#[utoipa::path(
    post,
    operation_id = "uploads_start",
    path = "/api/v1/uploads/sessions",
    tag = "downloads",
    responses(
        (status = 200, description = "Send pieces to this session", body = UploadSession),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn start(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.download, "add music") {
        return denied;
    }
    app.upload_sessions.sweep();
    let mut raw = [0u8; 16];
    if getrandom::fill(&mut raw).is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "store-failed", "Couldn't start the upload.");
    }
    let id = hex::encode(raw);
    let dir = sessions_dir(&app.data_dir).join(&id);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        tracing::warn!(error = %e, "couldn't start an upload");
        return error(StatusCode::INTERNAL_SERVER_ERROR, "store-failed", "Couldn't store the upload.");
    }
    app.upload_sessions.lock().insert(
        id.clone(),
        Session { owner: user.username.clone(), dir, files: Vec::new(), touched: Instant::now(), arriving: 0 },
    );
    Json(UploadSession { id, max_chunk: MAX_CHUNK }).into_response()
}

/// Clears a file's busy mark, and what its piece had counted as arriving, however the
/// piece's request ends.
struct Busy<'a> {
    app: &'a AppState,
    id: &'a str,
    index: usize,
    arriving: u64,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if let Some(session) = self.app.upload_sessions.lock().get_mut(self.id) {
            if let Some(part) = session.files.get_mut(self.index) {
                part.busy = false;
            }
            session.arriving = session.arriving.saturating_sub(self.arriving);
            session.touched = Instant::now();
        }
    }
}

/// `PUT /api/v1/uploads/sessions/{id}/files/{index}`: one piece of file `index`,
/// starting at `offset`. A piece that doesn't start where the file ends is refused with
/// how much has arrived, so a retry can carry on from there. Different files can be sent
/// at the same time, in any order.
#[utoipa::path(
    put,
    operation_id = "uploads_piece",
    path = "/api/v1/uploads/sessions/{id}/files/{index}",
    tag = "downloads",
    params(("id" = String, Path), ("index" = usize, Path), ChunkQuery),
    request_body(content_type = "application/octet-stream", description = "The bytes"),
    responses(
        (status = 200, description = "Stored", body = UploadReceived),
        (status = 409, description = "Not where the file ends; carry on from `received`", body = UploadReceived),
        (status = 404, description = "No such upload", body = ApiError),
        (status = 413, description = "Too big", body = ApiError),
        (status = 422, description = "Not what its `Content-Digest` says; send it again", body = ApiError),
    ),
)]
pub async fn piece(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath((id, index)): UrlPath<(String, usize)>,
    Query(query): Query<ChunkQuery>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let digest = match piece_digest(&headers) {
        Ok(digest) => digest,
        Err(refused) => return refused,
    };
    let (path, received) = {
        let mut sessions = app.upload_sessions.lock();
        let Some(session) = sessions.get_mut(&id).filter(|s| s.owner == user.username) else {
            return error(StatusCode::NOT_FOUND, "no-upload", "That upload has ended. Start it again.");
        };
        if index >= MAX_SESSION_FILES {
            return error(StatusCode::BAD_REQUEST, "bad-index", "That's more files than delune takes in one upload.");
        }
        if index >= session.files.len() {
            session.files.resize_with(index + 1, Part::default);
        }
        let part = &mut session.files[index];
        if part.busy {
            return error(StatusCode::CONFLICT, "busy", "Another piece of this file is still arriving.");
        }
        let received = part.received;
        if query.offset != received {
            return (StatusCode::CONFLICT, Json(UploadReceived { received })).into_response();
        }
        if received == 0 {
            part.name.clone_from(&query.name);
        }
        part.busy = true;
        (session.dir.join(index.to_string()), received)
    };
    let mut busy = Busy { app: &app, id: &id, index, arriving: 0 };

    let file = tokio::fs::OpenOptions::new().create(true).append(true).open(&path).await;
    let mut file = match file {
        Ok(file) => file,
        Err(e) => {
            tracing::warn!(error = %e, "couldn't store an upload piece");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "store-failed", "Couldn't store the upload.");
        }
    };
    // What's on disk is the truth: a piece cut off halfway still counts for what arrived.
    if file.metadata().await.map_or(0, |m| m.len()) != received {
        let _ = file.set_len(received).await;
    }
    let mut written = 0u64;
    let mut stream = body.into_data_stream();
    let mut failure = None;
    let mut hasher = digest.map(|_| <sha2::Sha256 as sha2::Digest>::new());
    while let Some(chunk) = stream.next().await {
        let Ok(chunk) = chunk else {
            failure = Some(error(StatusCode::BAD_REQUEST, "interrupted", "The piece was cut off."));
            break;
        };
        written += chunk.len() as u64;
        busy.arriving += chunk.len() as u64;
        // Counted with every other piece on its way, so files sent side by side share the limit.
        let over = app.upload_sessions.lock().get_mut(&id).is_some_and(|s| {
            s.arriving += chunk.len() as u64;
            s.total() + s.arriving > MAX_UPLOAD
        });
        if written > MAX_CHUNK || over {
            failure = Some(error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too-big",
                "That's more than delune takes in one upload (20 GB).",
            ));
            break;
        }
        if let Some(hasher) = hasher.as_mut() {
            sha2::Digest::update(hasher, &chunk);
        }
        if let Err(e) = file.write_all(&chunk).await {
            tracing::warn!(error = %e, "couldn't store an upload piece");
            failure = Some(error(StatusCode::INTERNAL_SERVER_ERROR, "store-failed", "Couldn't store the upload."));
            break;
        }
    }
    // A whole piece that isn't what was sent (its checksum says so) is let go, to be sent again.
    if failure.is_none()
        && let (Some(wanted), Some(hasher)) = (digest, hasher)
        && <[u8; 32]>::from(sha2::Digest::finalize(hasher)) != wanted
    {
        failure =
            Some(error(StatusCode::UNPROCESSABLE_ENTITY, "bad-checksum", "That piece arrived damaged. Send it again."));
    }
    let _ = file.flush().await;
    let on_disk = file.metadata().await.map_or(received, |m| m.len());
    // Past the limit, or damaged, nothing is kept of the piece.
    let kept = if failure
        .as_ref()
        .is_some_and(|r| matches!(r.status(), StatusCode::PAYLOAD_TOO_LARGE | StatusCode::UNPROCESSABLE_ENTITY))
    {
        let _ = file.set_len(received).await;
        received
    } else {
        on_disk
    };
    if let Some(part) = app.upload_sessions.lock().get_mut(&id).and_then(|s| s.files.get_mut(index)) {
        part.received = kept;
    }
    failure.unwrap_or_else(|| Json(UploadReceived { received: kept }).into_response())
}

/// The SHA-256 a piece says it has, from its `Content-Digest` header (RFC 9530:
/// `sha-256=:<base64>:`). None without one, or with only other algorithms; a 400 for a
/// SHA-256 that can't be read.
fn piece_digest(headers: &HeaderMap) -> Result<Option<[u8; 32]>, Response> {
    use base64::Engine as _;
    let Some(value) = headers.get("content-digest") else { return Ok(None) };
    let refused = || error(StatusCode::BAD_REQUEST, "bad-digest", "That piece's checksum can't be read.");
    let value = value.to_str().map_err(|_| refused())?;
    for entry in value.split(',') {
        let Some((algorithm, encoded)) = entry.trim().split_once('=') else { continue };
        if !algorithm.trim().eq_ignore_ascii_case("sha-256") {
            continue;
        }
        let encoded = encoded.trim().strip_prefix(':').and_then(|e| e.strip_suffix(':')).ok_or_else(refused)?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| refused())?;
        return <[u8; 32]>::try_from(bytes.as_slice()).map(Some).map_err(|_| refused());
    }
    Ok(None)
}

/// `DELETE /api/v1/uploads/sessions/{id}`: give up on an upload.
#[utoipa::path(
    delete,
    operation_id = "uploads_abandon",
    path = "/api/v1/uploads/sessions/{id}",
    tag = "downloads",
    params(("id" = String, Path)),
    responses(
        (status = 204, description = "Gone"),
        (status = 404, description = "No such upload, or someone else's", body = ApiError),
        (status = 409, description = "A piece is still arriving", body = ApiError),
    ),
)]
pub async fn abandon(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let removed = {
        let mut sessions = app.upload_sessions.lock();
        match sessions.get(&id) {
            Some(s) if s.owner == user.username && !s.busy() => sessions.remove(&id),
            Some(s) if s.owner == user.username => {
                return error(StatusCode::CONFLICT, "busy", "A piece of this upload is still arriving.");
            }
            // Someone else's upload looks the same as one that doesn't exist.
            _ => None,
        }
    };
    let Some(session) = removed else {
        return error(StatusCode::NOT_FOUND, "no-upload", "That upload has ended.");
    };
    let _ = tokio::fs::remove_dir_all(session.dir).await;
    StatusCode::NO_CONTENT.into_response()
}

/// `POST /api/v1/uploads/sessions/{id}/finish`: everything has arrived. The upload
/// becomes a download straight away and is checked in the background, so this answers
/// quickly however big it was.
#[utoipa::path(
    post,
    operation_id = "uploads_finish",
    path = "/api/v1/uploads/sessions/{id}/finish",
    tag = "downloads",
    params(("id" = String, Path)),
    request_body = FinishUpload,
    responses(
        (status = 200, description = "Added, and being checked", body = delune_core::api::DownloadJob),
        (status = 400, description = "Nothing usable was uploaded", body = ApiError),
        (status = 404, description = "No such upload", body = ApiError),
        (status = 409, description = "Some file hasn't all arrived; carry on from `received`", body = UploadIncomplete),
    ),
)]
#[allow(clippy::too_many_lines, reason = "one pass: check, take the session, start the job")]
pub async fn finish(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(request): Json<FinishUpload>,
) -> Response {
    let target = match crate::library::check_target(&app, &user, request.target_album.clone()).await {
        Ok(target) => target,
        Err(refused) => return *refused,
    };
    let session = {
        let mut sessions = app.upload_sessions.lock();
        match sessions.get(&id) {
            Some(s) if s.owner == user.username && !s.busy() => {
                // Every byte the sender has must be here: a finish never makes a partial upload.
                if let Some(sizes) = &request.sizes
                    && let Some(received) = incomplete(s, sizes)
                {
                    let body = UploadIncomplete { code: "incomplete".into(), received };
                    return (StatusCode::CONFLICT, Json(body)).into_response();
                }
                sessions.remove(&id)
            }
            Some(s) if s.owner == user.username => {
                return error(StatusCode::CONFLICT, "busy", "A piece of this upload is still arriving.");
            }
            _ => None,
        }
    };
    let Some(session) = session else {
        // Finished already, and the answer was lost: the same job again.
        let done = app.upload_sessions.finished().get(&id).filter(|f| f.owner == user.username).map(|f| f.job.clone());
        if let Some(job) = done.and_then(|job| app.downloads.get(&job)) {
            return Json(job).into_response();
        }
        return error(StatusCode::NOT_FOUND, "no-upload", "That upload has ended. Start it again.");
    };
    let usable = session.files.iter().any(|p| p.received > 0 && (wanted(&p.name) || extension(&p.name) == "zip"));
    if !usable {
        let _ = tokio::fs::remove_dir_all(&session.dir).await;
        return error(
            StatusCode::BAD_REQUEST,
            "upload-failed",
            "No music was in the upload. delune takes audio files, pictures and zips of them.",
        );
    }

    let clean = |t: Option<String>| t.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    let (title, artist) = (clean(request.title), clean(request.artist));
    let (job, _cancel) = crate::downloads::begin_external(
        &app,
        SOURCE,
        title.as_deref().unwrap_or("Upload"),
        artist.as_deref(),
        &user.username,
    );
    let job = crate::downloads::aim(&app, &job.id, target).unwrap_or(job);
    app.upload_sessions
        .finished()
        .insert(id.clone(), Finished { owner: user.username.clone(), job: job.id.clone(), at: Instant::now() });
    let follower = request.follow.then(|| user.username.clone());
    let (app2, job_id) = (app.clone(), job.id.clone());
    tokio::spawn(async move {
        let staging = crate::downloads::staging_dir(&app2.data_dir, &job_id);
        let dir = session.dir.clone();
        let files: Vec<(String, u64)> = session.files.into_iter().map(|p| (p.name, p.received)).collect();
        let outcome = tokio::task::spawn_blocking({
            let staging = staging.clone();
            move || gather(&dir, &files, &staging)
        })
        .await
        .unwrap_or_else(|_| Err("Couldn't unpack the upload.".into()));
        let _ = tokio::fs::remove_dir_all(&session.dir).await;
        if outcome.is_ok() {
            name_and_follow(&app2, &job_id, &staging, (title, artist), follower.as_deref()).await;
        }
        crate::downloads::finish_external(&app2, &job_id, outcome).await;
    });
    Json(job).into_response()
}

/// What has arrived of each file, when it isn't all of `sizes` (by index), or more of some file
/// than its size, or a file not in `sizes` at all.
fn incomplete(session: &Session, sizes: &[u64]) -> Option<Vec<u64>> {
    let received: Vec<u64> =
        (0..sizes.len().max(session.files.len())).map(|i| session.files.get(i).map_or(0, |p| p.received)).collect();
    let whole = received.iter().enumerate().all(|(i, &got)| got == sizes.get(i).copied().unwrap_or(0));
    (!whole).then_some(received)
}

/// Move a session's files into `staging`, unpacking zips. Pictures and music only.
fn gather(dir: &Path, files: &[(String, u64)], staging: &Path) -> Result<(), String> {
    std::fs::create_dir_all(staging).map_err(|e| format!("Couldn't store the upload: {e}"))?;
    let mut taken = HashSet::new();
    let mut total = 0u64;
    // The same file picked twice goes in once: by name and size, then byte for byte.
    let mut kept: HashMap<(String, u64), Vec<PathBuf>> = HashMap::new();
    for (index, (name, size)) in files.iter().enumerate() {
        let source = dir.join(index.to_string());
        if *size == 0 {
            continue;
        }
        let key = (name.replace('\\', "/").rsplit('/').next().unwrap_or(name).trim().to_lowercase(), *size);
        if extension(name) != "zip"
            && kept.get(&key).is_some_and(|copies| copies.iter().any(|copy| same_bytes(copy, &source)))
        {
            continue;
        }
        if extension(name) == "zip" {
            total += unzip(&source, staging, &mut taken, MAX_UPLOAD.saturating_sub(total))?;
        } else if wanted(name) {
            let Some(target) = slot(staging, &mut taken, name) else { continue };
            std::fs::rename(&source, &target).map_err(|e| format!("Couldn't store the upload: {e}"))?;
            kept.entry(key).or_default().push(target);
            total += size;
        }
    }
    if taken.is_empty() {
        return Err("No music was in the upload. delune takes audio files, pictures and zips of them.".into());
    }
    Ok(())
}

/// Whether two files hold the same bytes.
fn same_bytes(first: &Path, second: &Path) -> bool {
    let (Ok(first), Ok(second)) = (std::fs::File::open(first), std::fs::File::open(second)) else { return false };
    let (mut first, mut second) = (std::io::BufReader::new(first), std::io::BufReader::new(second));
    let (mut ours, mut theirs) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let (Ok(read), Ok(other)) = (read_full(&mut first, &mut ours), read_full(&mut second, &mut theirs)) else {
            return false;
        };
        if read != other || ours[..read] != theirs[..other] {
            return false;
        }
        if read == 0 {
            return true;
        }
    }
}

/// Fill `buf` as far as the file goes.
fn read_full(file: &mut impl std::io::Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

#[cfg(test)]
#[path = "uploads_tests.rs"]
mod sweep_tests;

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use axum::body::Body;
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;

    #[test]
    fn names_stay_inside_and_unique() {
        let staging = Path::new("/staging");
        let mut taken = HashSet::new();
        assert_eq!(slot(staging, &mut taken, "../../etc/passwd.flac"), Some(staging.join("passwd.flac")));
        assert_eq!(slot(staging, &mut taken, r"CD1\01 Song.flac"), Some(staging.join("01 Song.flac")));
        assert_eq!(slot(staging, &mut taken, "cd2/01 song.flac"), Some(staging.join("01 song (2).flac")));
        assert_eq!(slot(staging, &mut taken, ".hidden"), None);
        assert_eq!(slot(staging, &mut taken, "Album/._01 Song.flac"), None);
        assert!(wanted("cover.JPG") && wanted("a.flac") && !wanted("notes.exe") && !wanted("x.cue"));
    }

    fn part(boundary: &str, name: &str, filename: Option<&str>, body: &[u8]) -> Vec<u8> {
        let mut out = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"").into_bytes();
        if let Some(filename) = filename {
            out.extend_from_slice(
                format!("; filename=\"{filename}\"\r\nContent-Type: application/octet-stream").as_bytes(),
            );
        }
        out.extend_from_slice(b"\r\n\r\n");
        out.extend_from_slice(body);
        out.extend_from_slice(b"\r\n");
        out
    }

    fn wav() -> Vec<u8> {
        let data = 44_100u32 * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&44_100u32.to_le_bytes());
        out.extend_from_slice(&88_200u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        out.extend(std::iter::repeat_n(0u8, data as usize));
        out
    }

    #[tokio::test]
    async fn uploads_become_downloads_waiting_for_review() {
        let root = std::env::temp_dir().join(format!("delune-upload-{}", std::process::id()));
        let accounts =
            std::sync::Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("sam", false);
        let app = AppState { accounts, data_dir: root.join("data"), ..AppState::default() };
        let router = crate::router(app.clone());

        let zip = {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("Album/02 - Second.wav", options).unwrap();
            zip.write_all(&wav()).unwrap();
            zip.start_file("__MACOSX/Album/._02 - Second.wav", options).unwrap();
            zip.write_all(b"junk").unwrap();
            zip.start_file("Album/readme.txt", options).unwrap();
            zip.write_all(b"skip me").unwrap();
            zip.finish().unwrap().into_inner()
        };
        let boundary = "delune-boundary";
        let mut body = Vec::new();
        body.extend(part(boundary, "title", None, b"Twoism"));
        body.extend(part(boundary, "artist", None, b"Boards of Canada"));
        body.extend(part(boundary, "file", Some("01 - First.wav"), &wav()));
        body.extend(part(boundary, "file", Some("Album.zip"), &zip));
        body.extend(part(boundary, "file", Some("virus.exe"), b"no"));
        body.extend(format!("--{boundary}--\r\n").into_bytes());
        let request = axum::http::Request::post("/api/v1/uploads")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", format!("multipart/form-data; boundary={boundary}"))
            .body(Body::from(body))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
        let job: delune_core::api::DownloadJob = serde_json::from_slice(&bytes).unwrap();
        assert_eq!((job.title.as_str(), job.parent.as_deref()), ("Twoism", Some("Boards of Canada")));
        let mut names: Vec<&str> = job.files.iter().map(|f| f.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["01 - First.wav", "02 - Second.wav"], "zips unpack flat; other files are left out");
        assert_eq!(job.status, delune_core::api::JobStatus::Ready);

        // An upload with nothing usable says so.
        let mut empty = part(boundary, "file", Some("notes.txt"), b"hi");
        empty.extend(format!("--{boundary}--\r\n").into_bytes());
        let request = axum::http::Request::post("/api/v1/uploads")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", format!("multipart/form-data; boundary={boundary}"))
            .body(Body::from(empty))
            .unwrap();
        assert_eq!(router.oneshot(request).await.unwrap().status(), StatusCode::BAD_REQUEST);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn uploads_in_pieces_resume_and_finish() {
        let root = std::env::temp_dir().join(format!("delune-upload-pieces-{}", std::process::id()));
        let accounts =
            std::sync::Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("sam", false);
        let (other, _) = accounts.signed_in("kim", false);
        let app = AppState { accounts, data_dir: root.join("data"), ..AppState::default() };
        let router = crate::router(app.clone());
        let call = |method: &str, uri: String, token: &str, body: Vec<u8>, json: bool| {
            let mut request = axum::http::Request::builder()
                .method(method)
                .uri(uri)
                .header("authorization", format!("Bearer {token}"));
            if json {
                request = request.header("content-type", "application/json");
            }
            let request = request.body(Body::from(body)).unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default())
            }
        };

        let (status, session) = call("POST", "/api/v1/uploads/sessions".into(), &token, Vec::new(), false).await;
        assert_eq!(status, StatusCode::OK);
        let id = session["id"].as_str().unwrap().to_owned();
        let audio = wav();
        let (first, rest) = audio.split_at(1000);
        let url =
            |offset: usize| format!("/api/v1/uploads/sessions/{id}/files/0?name=01%20-%20First.wav&offset={offset}");

        let (status, got) = call("PUT", url(0), &token, first.to_vec(), false).await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(1000)));
        // A retry of the first piece is told where to carry on from.
        let (status, got) = call("PUT", url(0), &token, first.to_vec(), false).await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::CONFLICT, Some(1000)));
        // Someone else can't add to it.
        let (status, _) = call("PUT", url(1000), &other, rest.to_vec(), false).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, got) = call("PUT", url(1000), &token, rest.to_vec(), false).await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(audio.len() as u64)));
        // There's a limit to how many files one upload holds.
        let past = format!("/api/v1/uploads/sessions/{id}/files/{MAX_SESSION_FILES}?name=x.flac&offset=0");
        assert_eq!(call("PUT", past, &token, b"x".to_vec(), false).await.0, StatusCode::BAD_REQUEST);

        let finish = format!("/api/v1/uploads/sessions/{id}/finish");
        let body = br#"{"title":"Twoism","artist":"Boards of Canada"}"#.to_vec();
        let (status, job) = call("POST", finish.clone(), &token, body.clone(), true).await;
        assert_eq!(status, StatusCode::OK, "{job}");
        assert_eq!(job["title"], "Twoism");
        let id_of_job = job["id"].as_str().unwrap().to_owned();
        let mut ready = None;
        for _ in 0..100 {
            let found = app.downloads.list().into_iter().find(|j| j.id == id_of_job);
            if found.as_ref().is_some_and(|j| j.status != delune_core::api::JobStatus::Downloading) {
                ready = found;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let job = ready.expect("the upload was checked");
        assert_eq!(job.status, delune_core::api::JobStatus::Ready);
        assert_eq!(job.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["01 - First.wav"]);
        // A finished session is gone; finishing it again (the answer was lost) is the same job.
        let (status, again) = call("POST", finish.clone(), &token, body.clone(), true).await;
        assert_eq!((status, again["id"].as_str()), (StatusCode::OK, Some(id_of_job.as_str())));
        assert_eq!(call("POST", finish, &other, body, true).await.0, StatusCode::NOT_FOUND, "only to its owner");
        assert!(!sessions_dir(&app.data_dir).join(&id).exists());

        // Only the owner can give up on an upload; to anyone else it doesn't exist.
        let (_, session) = call("POST", "/api/v1/uploads/sessions".into(), &token, Vec::new(), false).await;
        let id = session["id"].as_str().unwrap().to_owned();
        let gone = format!("/api/v1/uploads/sessions/{id}");
        assert_eq!(call("DELETE", gone.clone(), &other, Vec::new(), false).await.0, StatusCode::NOT_FOUND);
        assert!(app.upload_sessions.lock().contains_key(&id), "someone else's delete had no effect");
        assert_eq!(call("DELETE", gone.clone(), &token, Vec::new(), false).await.0, StatusCode::NO_CONTENT);
        assert!(!app.upload_sessions.lock().contains_key(&id));
        assert_eq!(call("DELETE", gone, &token, Vec::new(), false).await.0, StatusCode::NOT_FOUND);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The phone queues every file at once: they arrive side by side and in any order, while
    /// each file's own pieces still go one after another, and together they keep to the limit.
    #[tokio::test]
    async fn files_arrive_side_by_side_within_the_limit() {
        let root = std::env::temp_dir().join(format!("delune-upload-side-{}", std::process::id()));
        let accounts =
            std::sync::Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("sam", false);
        let (other, _) = accounts.signed_in("kim", false);
        let app = AppState { accounts, data_dir: root.join("data"), ..AppState::default() };
        let router = crate::router(app.clone());
        let call = |method: &str, uri: String, token: &str, body: Vec<u8>| {
            let request = axum::http::Request::builder()
                .method(method)
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body))
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default())
            }
        };
        let (_, session) = call("POST", "/api/v1/uploads/sessions".into(), &token, Vec::new()).await;
        let id = session["id"].as_str().unwrap().to_owned();
        let url = |index: usize, name: &str, offset: usize| {
            format!("/api/v1/uploads/sessions/{id}/files/{index}?name={name}&offset={offset}")
        };

        // The second file lands before the first.
        let (status, got) = call("PUT", url(1, "02.wav", 0), &token, b"second".to_vec()).await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(6)));
        // Someone else still can't add to it, at any index.
        assert_eq!(call("PUT", url(0, "x.wav", 0), &other, b"x".to_vec()).await.0, StatusCode::NOT_FOUND);

        // While a piece of file 0 is arriving, file 0 waits but file 2 goes.
        app.upload_sessions.lock().get_mut(&id).unwrap().files[0].busy = true;
        let (status, got) = call("PUT", url(0, "01.wav", 0), &token, b"first".to_vec()).await;
        assert_eq!((status, got["code"].as_str()), (StatusCode::CONFLICT, Some("busy")));
        assert_eq!(call("PUT", url(2, "03.wav", 0), &token, b"third".to_vec()).await.0, StatusCode::OK);
        // Nor can the upload be given up on meanwhile.
        assert_eq!(
            call("DELETE", format!("/api/v1/uploads/sessions/{id}"), &token, Vec::new()).await.0,
            StatusCode::CONFLICT
        );
        app.upload_sessions.lock().get_mut(&id).unwrap().files[0].busy = false;
        let (status, got) = call("PUT", url(0, "01.wav", 0), &token, b"first".to_vec()).await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(5)));
        {
            let sessions = app.upload_sessions.lock();
            let names: Vec<(&str, u64)> = sessions[&id].files.iter().map(|p| (p.name.as_str(), p.received)).collect();
            assert_eq!(names, [("01.wav", 5), ("02.wav", 6), ("03.wav", 5)]);
            assert_eq!(sessions[&id].arriving, 0, "nothing is left counted as arriving");
            assert!(!sessions[&id].busy());
        }

        // Another piece on its way counts toward the limit: this one would pass it, so none of it is kept.
        app.upload_sessions.lock().get_mut(&id).unwrap().arriving = MAX_UPLOAD - 16 - 3;
        let (status, got) = call("PUT", url(3, "04.wav", 0), &token, b"fourth".to_vec()).await;
        assert_eq!((status, got["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too-big")));
        {
            let mut sessions = app.upload_sessions.lock();
            let session = sessions.get_mut(&id).unwrap();
            assert_eq!(session.files[3].received, 0);
            assert_eq!(session.arriving, MAX_UPLOAD - 16 - 3, "only its own bytes are let go");
            session.arriving = 0;
        }
        // Without it, the same piece fits.
        assert_eq!(call("PUT", url(3, "04.wav", 0), &token, b"fourth".to_vec()).await.0, StatusCode::OK);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Deezer and Navidrome in one: a two-track album "Moon Songs" by Test Artist, and
    /// a count of the scans asked for.
    async fn stand_in() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use axum::extract::{OriginalUri, State as Shared};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let scans = std::sync::Arc::new(AtomicUsize::new(0));
        let tracks = serde_json::json!([
            {"title": "First", "track_position": 1, "disk_number": 1, "duration": 1},
            {"title": "Second", "track_position": 2, "disk_number": 1, "duration": 1},
        ]);
        let answer = move |Shared(scans): Shared<std::sync::Arc<AtomicUsize>>, OriginalUri(uri): OriginalUri| {
            let tracks = tracks.clone();
            async move {
                let path = uri.path();
                let ok = |extra: serde_json::Value| {
                    let mut body = serde_json::json!({"status": "ok", "version": "1.16.1"});
                    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
                        body.extend(extra.clone());
                    }
                    Json(serde_json::json!({ "subsonic-response": body }))
                };
                if path.contains("startScan") {
                    scans.fetch_add(1, Ordering::SeqCst);
                    return ok(serde_json::json!({"scanStatus": {"scanning": true, "count": 0}}));
                }
                if path.contains("getScanStatus") {
                    return ok(serde_json::json!({"scanStatus": {"scanning": false, "count": 2}}));
                }
                if path.starts_with("/rest") {
                    return ok(serde_json::json!({}));
                }
                let album = serde_json::json!({
                    "id": 7, "title": "Moon Songs", "nb_tracks": 2, "artist": {"name": "Test Artist"},
                    "tracks": {"data": tracks},
                });
                Json(match path {
                    "/search/album" => serde_json::json!({"data": [album]}),
                    "/album/7" => album,
                    "/album/7/tracks" => serde_json::json!({"data": tracks}),
                    _ => serde_json::json!({"error": {"code": 800}}),
                })
            }
        };
        let router = axum::Router::new().fallback(answer).with_state(scans.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (url, scans)
    }

    /// `job` once the import that follows its check is done: on a busy machine that
    /// takes longer than a moment. Still waiting in Review after ten seconds, as it is.
    async fn after_import(app: &AppState, mut job: delune_core::api::DownloadJob) -> delune_core::api::DownloadJob {
        for _ in 0..400 {
            if job.status != delune_core::api::JobStatus::Ready {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
            job = app.downloads.get(&job.id).unwrap();
        }
        job
    }

    /// Who an upload goes straight into the library for, and that Navidrome is asked to
    /// pick it up when it does.
    #[tokio::test]
    async fn uploads_go_in_by_role_and_navidrome_rescans() {
        use delune_core::api::JobStatus;
        const WHOLE: &[&str] = &["01 - First.wav", "02 - Second.wav"];
        let root = std::env::temp_dir().join(format!("delune-upload-roles-{}", std::process::id()));
        let library = root.join("music");
        std::fs::create_dir_all(&library).unwrap();
        let (url, scans) = stand_in().await;
        let credentials = delune_navidrome::Credentials { username: "aidan".into(), password: "x".into() };
        let accounts = std::sync::Arc::new(crate::accounts::Accounts::in_memory(Some(url.clone())));
        accounts.signed_in("aidan", true);
        let (kim, _) = accounts.signed_in("kim", false);
        let (sam, _) = accounts.signed_in("sam", false);
        let mut trusted = accounts.person("kim").unwrap().permissions;
        trusted.skip_approval = true;
        accounts.set_person_permissions("kim", trusted);
        let db = std::sync::Arc::new(crate::store::Database::in_memory());
        let endpoints = crate::explore::sources::Endpoints {
            deezer: url.clone(),
            listenbrainz: url.clone(),
            listenbrainz_labs: url.clone(),
            musicbrainz: url.clone(),
        };
        let app = AppState {
            accounts,
            data_dir: root.join("data"),
            library: std::sync::Arc::new(crate::review::LibrarySettings {
                library_dir: Some(library.clone()),
                ..Default::default()
            }),
            navidrome: Some(delune_navidrome::Client::new(&url, credentials).unwrap()),
            explore: std::sync::Arc::new(crate::explore::Explore::with(&db, endpoints, None)),
            db,
            ..AppState::default()
        };
        let router = crate::router(app.clone());

        // Send two tracks the way the app does: a session, a piece per file, finish.
        let upload = |token: String, tracks: &'static [&'static str]| {
            let router = router.clone();
            let app = app.clone();
            async move {
                let call = |method: &str, uri: String, body: Vec<u8>, json: bool| {
                    let mut request = axum::http::Request::builder()
                        .method(method)
                        .uri(uri)
                        .header("authorization", format!("Bearer {token}"));
                    if json {
                        request = request.header("content-type", "application/json");
                    }
                    router.clone().oneshot(request.body(Body::from(body)).unwrap())
                };
                let response = call("POST", "/api/v1/uploads/sessions".into(), Vec::new(), false).await.unwrap();
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                let session: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                let id = session["id"].as_str().unwrap().to_owned();
                for (index, name) in tracks.iter().enumerate() {
                    let uri = format!(
                        "/api/v1/uploads/sessions/{id}/files/{index}?name={}&offset=0",
                        name.replace(' ', "%20")
                    );
                    assert_eq!(call("PUT", uri, wav(), false).await.unwrap().status(), StatusCode::OK);
                }
                let body = br#"{"title":"Moon Songs","artist":"Test Artist"}"#.to_vec();
                let response = call("POST", format!("/api/v1/uploads/sessions/{id}/finish"), body, true).await.unwrap();
                assert_eq!(response.status(), StatusCode::OK);
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                let job: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                let job = job["id"].as_str().unwrap().to_owned();
                // Settled: imported, or checked and waiting.
                for _ in 0..400 {
                    let found = app.downloads.list().into_iter().find(|j| j.id == job).unwrap();
                    let checked = matches!(
                        app.downloads.review(&job),
                        Some((_, delune_core::api::ReviewState::Ready | delune_core::api::ReviewState::Failed, _))
                    );
                    if found.status == JobStatus::Imported || (checked && found.status == JobStatus::Ready) {
                        // An import may still follow a finished check; give it a moment.
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        return (job.clone(), app.downloads.list().into_iter().find(|j| j.id == job).unwrap());
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                panic!("the upload was never checked");
            }
        };

        // A member's upload waits in Review, even when it's clean and whole.
        let (_, job) = upload(sam, WHOLE).await;
        assert_eq!(job.status, JobStatus::Ready, "a member's upload waits for review");

        // Someone who may import without approval: half an album isn't something
        // delune would share, so it waits too.
        let (half, job) = upload(kim.clone(), &["01 - First.wav"]).await;
        assert_eq!(job.status, JobStatus::Ready, "half an album waits for review");
        let blocked = app.downloads.review(&half).and_then(|(_, _, c)| c).unwrap().report;
        assert!(blocked.faults.iter().any(|f| f.starts_with("Missing")), "{:?}", blocked.faults);

        // The whole album goes straight in, and Navidrome is asked to find it.
        let job = after_import(&app, upload(kim, WHOLE).await.1).await;
        assert_eq!(job.status, JobStatus::Imported, "{:?}", app.downloads.review(&job.id).and_then(|r| r.2));
        assert!(library.join("Test Artist").exists());
        let mut asked = false;
        for _ in 0..200 {
            if scans.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                asked = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(asked, "Navidrome was asked to rescan");

        std::fs::remove_dir_all(root).unwrap();
    }
}
