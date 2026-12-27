//! Fetching from somewhere other than Soulseek, with a downloader you choose.
//!
//! delune doesn't get around anyone's copy protection or terms, so it has no
//! built-in downloaders for streaming services. Instead, people who manage delune
//! can point it at a downloader they already use and trust, and delune hands it a
//! link, then treats whatever lands in the staging folder like any other download:
//! checked, reviewed and imported.
//!
//! There are two ways to hand a link over:
//!
//! - **Command**: a program and its arguments, from settings, never from the
//!   request, run directly (no shell), so a pasted link can't turn into a command.
//!   Only the placeholders in [`PLACEHOLDERS`] are substituted, in one pass, each
//!   value staying inside the argument it was written in.
//! - **Webhook**: delune POSTs `{url, output, job_id, callback}` and the album's
//!   metadata to an address from settings, with an optional bearer secret. The
//!   downloader writes into `output` and then POSTs to `callback`, a single-use
//!   address that lapses with the job, with the body signed: HMAC-SHA256 with the
//!   secret (or, with no secret, the callback's own token), checked in constant
//!   time. Only then is the body read, strictly and by hand: `status=ok`, or
//!   `status=failed&error=…`, nothing else.
//!
//! With "Use as fallback" on, a Get best copy hunt that finds no usable copy hands
//! its album to the downloader once ([`crate::hunts`]), within a daily limit.
//!
//! Whoever can set this can run programs as the delune server or make it send
//! requests, which is why it needs the manage permission and is off by default.
//! Webhooks never go to link-local or cloud-metadata addresses, and plain http only
//! goes to this machine or the local network.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::hmac;
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use delune_core::api::{
    ApiError, DEFAULT_FALLBACK_PER_DAY, DownloadJob, ExternalDownloader, ExternalMode, ExternalSource,
    ExternalSourceUpdate, ExternalTest, Hunt, JobStatus, MAX_FALLBACK_PER_DAY,
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::oneshot;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::navidrome_keys::{load_secret_file, random_bytes};
use crate::store::Database;

/// How long a fetch may run before it's given up on. A webhook's callback address
/// lapses then too.
const TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// Lines of the program's output kept while it runs; the latest that says why is
/// shown when it fails ([`telling_line`]), and all of them are logged.
const KEEP_OUTPUT: usize = 20;
/// How long the Test button and the webhook's first answer may take.
const ASK_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest callback body delune reads.
pub const CALLBACK_LIMIT: usize = 16 * 1024;
/// The header a callback's signature comes in: `sha256=` and the HMAC in hex.
pub const SIGNATURE_HEADER: &str = "x-delune-signature";
const STORE_KEY: &str = "external";
const SECRET_FILE: &str = "external.secret";
/// Seals the webhook secret to this use.
const SEAL_AAD: &[u8] = b"external-webhook-secret";
const MAX_SECRET: usize = 512;
/// The longest name the apps show.
const MAX_NAME: usize = 40;
/// Fallback fetches started today, across restarts.
const FALLBACK_KEY: &str = "external-fallbacks";
/// The longest line of a program's output kept.
const LINE_LIMIT: usize = 300;
/// How long a "left no files" message may get.
const NOTE_LIMIT: usize = 200;
/// The longest `error` a callback may send.
pub const MAX_CALLBACK_ERROR: usize = 300;

/// What the command's arguments may hold; anything else in braces is left as written.
pub const PLACEHOLDERS: &[&str] = &[
    "url",
    "output",
    "kind",
    "artist",
    "album",
    "track",
    "title",
    "deezer_url",
    "deezer_id",
    "spotify_url",
    "upc",
    "isrc",
    "isrcs",
    "track_count",
];

/// What's saved: the settings, with the webhook secret sealed.
#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    enabled: bool,
    #[serde(default)]
    mode: ExternalMode,
    #[serde(default)]
    program: String,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    check_arguments: Vec<String>,
    #[serde(default)]
    webhook_url: String,
    /// Sealed with the key in `external.secret`, base64.
    #[serde(default)]
    secret: Option<String>,
    /// The name someone gave it.
    #[serde(default)]
    name: String,
    #[serde(default)]
    fallback: bool,
    #[serde(default = "per_day")]
    fallback_per_day: u32,
}

const fn per_day() -> u32 {
    DEFAULT_FALLBACK_PER_DAY
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: ExternalMode::default(),
            program: String::new(),
            arguments: Vec::new(),
            check_arguments: Vec::new(),
            webhook_url: String::new(),
            secret: None,
            name: String::new(),
            fallback: false,
            fallback_per_day: DEFAULT_FALLBACK_PER_DAY,
        }
    }
}

/// Fallback fetches started on one day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Used {
    /// Days since 1970, UTC.
    day: u64,
    count: u32,
}

/// What delune knows about the album, or the one song, being fetched. Every field
/// may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The album's id on Deezer.
    pub deezer_id: Option<u64>,
    pub upc: Option<String>,
    pub isrcs: Vec<String>,
    pub track_count: Option<usize>,
    /// One song, not the whole album: its title.
    pub track: Option<String>,
    /// That song's id on Deezer.
    pub deezer_track_id: Option<u64>,
    /// Its link on Spotify, when delune could find one ([`crate::spotify_links`]).
    pub spotify_url: Option<String>,
}

impl Metadata {
    /// Whether it's one song rather than an album.
    #[must_use]
    pub const fn is_track(&self) -> bool {
        self.deezer_track_id.is_some()
    }

    /// The link to hand over: the song's on Deezer when it's one song, never its
    /// album's (a downloader given the album's link fetches every track, or looks for
    /// an album that isn't the song), otherwise the album's.
    #[must_use]
    pub fn deezer_url(&self) -> Option<String> {
        match self.deezer_track_id {
            Some(id) => Some(format!("https://www.deezer.com/track/{id}")),
            None => self.deezer_id.map(|id| format!("https://www.deezer.com/album/{id}")),
        }
    }

    /// The song's ISRC, for one song.
    fn isrc(&self) -> Option<String> {
        self.isrcs.first().filter(|_| self.is_track()).cloned()
    }

    /// The song's title for one song, else the album's.
    fn title(&self) -> Option<String> {
        if self.is_track() { self.track.clone() } else { self.album.clone() }
    }

    /// What to look for on Spotify: the song by its ISRC, or the album by its barcode,
    /// and either by its title and artist.
    #[must_use]
    pub fn spotify_wanted(&self) -> crate::spotify_links::Wanted {
        crate::spotify_links::Wanted {
            track: self.is_track(),
            code: if self.is_track() { self.isrc() } else { self.upc.clone() },
            title: self.title(),
            artist: self.artist.clone(),
        }
    }

    /// A placeholder's value; empty when unknown.
    pub(crate) fn value(&self, key: &str) -> String {
        match key {
            "kind" => if self.is_track() { "track" } else { "album" }.to_owned(),
            "artist" => self.artist.clone().unwrap_or_default(),
            "album" => self.album.clone().unwrap_or_default(),
            "track" => self.track.clone().unwrap_or_default(),
            "title" => self.title().unwrap_or_default(),
            "deezer_url" => self.deezer_url().unwrap_or_default(),
            "deezer_id" => self.deezer_id.map(|id| id.to_string()).unwrap_or_default(),
            "spotify_url" => self.spotify_url.clone().unwrap_or_default(),
            "upc" => self.upc.clone().unwrap_or_default(),
            "isrc" => self.isrc().unwrap_or_default(),
            "isrcs" => self.isrcs.join(","),
            "track_count" => self.track_count.map(|n| n.to_string()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The fields a webhook gets.
    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": self.value("kind"),
            "artist": self.artist,
            "album": self.album,
            "track": self.track,
            "title": self.title(),
            "deezer_url": self.deezer_url(),
            "deezer_id": self.deezer_id,
            "spotify_url": self.spotify_url,
            "upc": self.upc,
            "isrc": self.isrc(),
            "isrcs": self.isrcs,
            "track_count": self.track_count,
        })
    }
}

/// `template` with each `{placeholder}` replaced, in one pass: a value that itself
/// looks like a placeholder stays as it is.
#[must_use]
pub fn fill(template: &str, value: impl Fn(&str) -> Option<String>) -> String {
    fill_keys(template, PLACEHOLDERS, value)
}

/// [`fill`], knowing only the placeholders in `keys`.
#[must_use]
pub fn fill_keys(template: &str, keys: &[&str], value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}').map(|close| (close, &after[..close])) {
            Some((close, key)) if keys.contains(&key) => {
                out.push_str(&value(key).unwrap_or_default());
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A webhook fetch waiting for its callback.
struct Waiting {
    token: String,
    /// Signs the callback: the secret, or the token when there is none.
    key: hmac::Key,
    expires: Instant,
    done: oneshot::Sender<Result<(), String>>,
}

pub struct External {
    store: Option<Arc<Database>>,
    cipher: LessSafeKey,
    saved: Mutex<Saved>,
    used: Mutex<Used>,
    waiting: Mutex<HashMap<String, Waiting>>,
    /// Hunts being handed over right now, so two taps never start two fetches.
    handing: Mutex<std::collections::HashSet<String>>,
    /// Finds Spotify links for downloaders that take nothing else.
    pub spotify: crate::spotify_links::SpotifyLinks,
}

impl std::fmt::Debug for External {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("External").finish_non_exhaustive()
    }
}

impl Default for External {
    fn default() -> Self {
        Self::with(None, &random_bytes::<32>(), crate::spotify_links::SpotifyLinks::default())
    }
}

/// Days since 1970, UTC.
fn today() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl External {
    /// Settings saved in `db`, the secret sealed with the key in `data_dir`.
    #[must_use]
    pub fn open(db: &Arc<Database>, data_dir: &Path) -> Self {
        let Some(key) = load_secret_file(data_dir, SECRET_FILE) else {
            tracing::warn!("couldn't keep a key for the webhook secret; it will need setting again after a restart");
            return Self::with(Some(db.clone()), &random_bytes::<32>(), crate::spotify_links::SpotifyLinks::from_env());
        };
        Self::with(Some(db.clone()), &key, crate::spotify_links::SpotifyLinks::from_env())
    }

    fn with(store: Option<Arc<Database>>, key: &[u8; 32], spotify: crate::spotify_links::SpotifyLinks) -> Self {
        let saved = store.as_ref().and_then(|db| db.load(STORE_KEY)).unwrap_or_default();
        let used = store.as_ref().and_then(|db| db.load(FALLBACK_KEY)).unwrap_or_default();
        let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("32 bytes is an AES-256 key"));
        Self {
            store,
            cipher,
            saved: Mutex::new(saved),
            used: Mutex::new(used),
            waiting: Mutex::default(),
            handing: Mutex::default(),
            spotify,
        }
    }

    /// The settings as the apps see them: the secret only as `secret_set`.
    #[must_use]
    pub fn settings(&self) -> ExternalSource {
        let saved = lock(&self.saved).clone();
        let secret_set = saved.secret.as_deref().and_then(|s| self.unseal(s)).is_some();
        ExternalSource {
            name: name_of(&saved.name, saved.mode, &saved.program, &saved.webhook_url),
            custom_name: saved.name,
            fallback: saved.fallback,
            fallback_per_day: saved.fallback_per_day,
            enabled: saved.enabled,
            mode: saved.mode,
            program: saved.program,
            arguments: saved.arguments,
            check_arguments: saved.check_arguments,
            webhook_url: saved.webhook_url,
            secret_set,
        }
    }

    /// The webhook secret, if one is saved and still opens.
    fn secret(&self) -> Option<String> {
        let sealed = lock(&self.saved).secret.clone()?;
        self.unseal(&sealed)
    }

    fn seal(&self, secret: &str) -> Option<String> {
        let nonce = random_bytes::<NONCE_LEN>();
        let mut data = secret.as_bytes().to_vec();
        self.cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(SEAL_AAD), &mut data)
            .ok()?;
        let mut out = nonce.to_vec();
        out.extend(data);
        Some(STANDARD.encode(out))
    }

    fn unseal(&self, sealed: &str) -> Option<String> {
        let bytes = STANDARD.decode(sealed).ok()?;
        let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut data = data.to_vec();
        let plain = self.cipher.open_in_place(nonce, Aad::from(SEAL_AAD), &mut data).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }

    fn set(&self, saved: Saved) {
        let mut current = lock(&self.saved);
        *current = saved;
        if let Some(db) = &self.store {
            db.save(STORE_KEY, &*current);
        }
    }

    /// Count one fallback fetch against today's limit: false when it's used up.
    pub fn take_fallback(&self) -> bool {
        self.take_fallback_on(today())
    }

    fn take_fallback_on(&self, day: u64) -> bool {
        let limit = lock(&self.saved).fallback_per_day;
        let mut used = lock(&self.used);
        if used.day != day {
            *used = Used { day, count: 0 };
        }
        if used.count >= limit {
            return false;
        }
        used.count += 1;
        if let Some(db) = &self.store {
            db.save(FALLBACK_KEY, &*used);
        }
        true
    }

    /// Wait for job `id`'s callback, which must carry `token` and be signed with `key`.
    fn expect_callback(
        self: &Arc<Self>,
        id: &str,
        token: String,
        key: hmac::Key,
    ) -> (oneshot::Receiver<Result<(), String>>, Forget) {
        let (done, receiver) = oneshot::channel();
        let expires = Instant::now() + TIMEOUT;
        lock(&self.waiting).insert(id.to_owned(), Waiting { token, key, expires, done });
        (receiver, Forget { external: self.clone(), id: id.to_owned() })
    }

    /// Check a callback for job `id` and, when it's genuine, hand over its result.
    fn answer(&self, id: &str, token: &str, signature: Option<&str>, body: &[u8]) -> Result<(), Refusal> {
        let mut waiting = lock(&self.waiting);
        waiting.retain(|_, w| w.expires > Instant::now());
        let Some(entry) = waiting.get(id) else { return Err(Refusal::Stale) };
        if aws_lc_rs::constant_time::verify_slices_are_equal(entry.token.as_bytes(), token.as_bytes()).is_err() {
            return Err(Refusal::Stale);
        }
        let tag = signature.and_then(|s| s.strip_prefix("sha256=")).and_then(|s| hex::decode(s.trim()).ok());
        if tag.is_none_or(|tag| hmac::verify(&entry.key, body, &tag).is_err()) {
            return Err(Refusal::BadSignature);
        }
        // Only a genuine callback's body is read, and only as exactly that form.
        let outcome = parse_callback(body)?;
        let entry = waiting.remove(id).expect("found above");
        let _ = entry.done.send(outcome);
        Ok(())
    }
}

/// Stops waiting for a callback when the fetch ends, however it ends.
struct Forget {
    external: Arc<External>,
    id: String,
}

impl Drop for Forget {
    fn drop(&mut self) {
        lock(&self.external.waiting).remove(&self.id);
    }
}

/// Hunt `hunt` is being handed to the downloader, until this is dropped ([`External::claim`]).
#[derive(Debug)]
pub struct Claim {
    external: Arc<External>,
    hunt: String,
}

impl Drop for Claim {
    fn drop(&mut self) {
        lock(&self.external.handing).remove(&self.hunt);
    }
}

impl External {
    /// Hand hunt `hunt` over: `None` while it's being handed over already.
    #[must_use]
    pub fn claim(self: &Arc<Self>, hunt: &str) -> Option<Claim> {
        lock(&self.handing).insert(hunt.to_owned()).then(|| Claim { external: self.clone(), hunt: hunt.to_owned() })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    Stale,
    BadSignature,
    BadBody,
}

/// What a downloader POSTs to its callback address, as a fixed form:
/// `status=ok`, or `status=failed` with an optional `&error=…` (percent-encoded, `+`
/// for a space, at most [`MAX_CALLBACK_ERROR`] characters). Nothing else: no other
/// key, no key twice, no other status. Parsed by hand rather than by a general
/// deserializer, since the body comes from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallbackStatus {
    Ok,
    Failed,
}

/// The longest callback body taken: the status and a full-length error, every
/// character percent-encoded as up to four UTF-8 bytes.
const MAX_CALLBACK_BODY: usize = 64 + MAX_CALLBACK_ERROR * 12;

/// `text` percent-decoded, `+` as a space; `None` when it's malformed or not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = bytes.get(i + 1..i + 3)?;
                let hex = std::str::from_utf8(hex).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 2;
            }
            byte if byte.is_ascii_graphic() => out.push(byte),
            _ => return None,
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// The fetch's outcome, from a callback body already known to be genuine.
fn parse_callback(body: &[u8]) -> Result<Result<(), String>, Refusal> {
    if body.len() > MAX_CALLBACK_BODY {
        return Err(Refusal::BadBody);
    }
    let body = std::str::from_utf8(body).map_err(|_| Refusal::BadBody)?.trim();
    let mut status = None;
    let mut error = None;
    for pair in body.split('&') {
        let (key, value) = pair.split_once('=').ok_or(Refusal::BadBody)?;
        match key {
            "status" if status.is_none() => {
                status = Some(match value {
                    "ok" => CallbackStatus::Ok,
                    "failed" => CallbackStatus::Failed,
                    _ => return Err(Refusal::BadBody),
                });
            }
            "error" if error.is_none() => {
                let text = percent_decode(value).ok_or(Refusal::BadBody)?;
                if text.chars().count() > MAX_CALLBACK_ERROR {
                    return Err(Refusal::BadBody);
                }
                error = Some(text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>());
            }
            _ => return Err(Refusal::BadBody),
        }
    }
    let error = error.unwrap_or_default();
    match status.ok_or(Refusal::BadBody)? {
        CallbackStatus::Ok if !error.is_empty() => Err(Refusal::BadBody),
        CallbackStatus::Ok => Ok(Ok(())),
        CallbackStatus::Failed if error.trim().is_empty() => Ok(Err("The downloader said it failed.".to_owned())),
        CallbackStatus::Failed => Ok(Err(redacted(error.trim()))),
    }
}

/// The last part of a path, whichever way its slashes lean.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or_default()
}

/// What to call the downloader in the apps: the name someone gave it, or else the
/// program's file name or the webhook's host. Never a path.
fn name_of(custom: &str, mode: ExternalMode, program: &str, webhook_url: &str) -> String {
    let custom = file_name(custom.trim()).trim();
    if !custom.is_empty() {
        return custom.chars().take(MAX_NAME).collect();
    }
    match mode {
        ExternalMode::Command => file_name(program).to_owned(),
        ExternalMode::Webhook => {
            url::Url::parse(webhook_url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
        }
    }
}

/// Whether the downloader is switched on and has what it needs to run.
#[must_use]
pub fn ready(settings: &ExternalSource) -> bool {
    settings.enabled
        && match settings.mode {
            ExternalMode::Command => !settings.program.is_empty(),
            ExternalMode::Webhook => !settings.webhook_url.is_empty(),
        }
}

/// Words in an argument that suggest it carries a credential.
const SECRETISH: &[&str] = &["token", "secret", "key", "pass", "auth", "bearer", "cookie", "session", "sig", "cred"];

/// A web address as it may be logged: scheme and host only, since a path or query
/// can hold a token.
fn loggable_url(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    match url::Url::parse(text) {
        Ok(url) => format!("{}://{}/…", url.scheme(), url.host_str().unwrap_or_default()),
        Err(_) => "<address>".to_owned(),
    }
}

/// Arguments as they may be logged: anything that looks like a credential, the
/// value after a flag that names one, and web addresses past their host are hidden.
pub(crate) fn loggable_args(arguments: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(arguments.len());
    let mut hide_next = false;
    for argument in arguments {
        if std::mem::take(&mut hide_next) {
            out.push("<hidden>".to_owned());
            continue;
        }
        let lower = argument.to_ascii_lowercase();
        let secretish = SECRETISH.iter().any(|w| lower.contains(w));
        if let Some(scheme) = argument.find("://") {
            let start = argument[..scheme].rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |i| i + 1);
            out.push(format!("{}{}", &argument[..start], loggable_url(&argument[start..])));
        } else if secretish && let Some((flag, _)) = argument.split_once('=') {
            out.push(format!("{flag}=<hidden>"));
        } else if secretish && argument.starts_with('-') {
            out.push(argument.clone());
            hide_next = true;
        } else if secretish {
            out.push("<hidden>".to_owned());
        } else {
            out.push(argument.clone());
        }
    }
    out
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// What to fetch, and what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FetchRequest {
    /// The link. Left empty with `deezer_track_id`, which makes it.
    #[serde(default)]
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    /// One song on Deezer: delune hands over that song's link (never its album's),
    /// with its album, artist and ISRC. Takes the place of `url`.
    #[serde(default)]
    pub deezer_track_id: Option<u64>,
    /// The library album the song fills in. A song from Deezer whose album the library
    /// has fills that one in without it.
    #[serde(default)]
    pub target_album: Option<delune_core::api::TargetAlbum>,
}

/// `GET /api/v1/external`
#[utoipa::path(
    get,
    operation_id = "external_settings",
    path = "/api/v1/external",
    tag = "settings",
    responses(
        (status = 200, description = "OK", body = ExternalSource),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn settings(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change where delune fetches from") {
        return denied;
    }
    Json(app.external.settings()).into_response()
}

/// `PUT /api/v1/external`
#[utoipa::path(
    put,
    operation_id = "external_update",
    path = "/api/v1/external",
    tag = "settings",
    request_body = ExternalSourceUpdate,
    responses(
        (status = 200, description = "Saved", body = ExternalSource),
        (status = 400, description = "Bad settings", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(update): Json<ExternalSourceUpdate>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change where delune fetches from") {
        return denied;
    }
    if update.enabled
        && let Some(refused) = refuse_in_open_mode(&app)
    {
        return refused;
    }
    let tidy = |list: &[String]| -> Vec<String> {
        list.iter().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect()
    };
    let current = lock(&app.external.saved).clone();
    let name = update.name.as_deref().unwrap_or_default().trim().to_owned();
    if name.chars().count() > MAX_NAME || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return error(StatusCode::BAD_REQUEST, "bad-name", "Keep the name short, with no slashes.");
    }
    let fallback_per_day = update.fallback_per_day.unwrap_or(current.fallback_per_day);
    if fallback_per_day > MAX_FALLBACK_PER_DAY {
        return error(
            StatusCode::BAD_REQUEST,
            "bad-limit",
            &format!("At most {MAX_FALLBACK_PER_DAY} fallback fetches a day."),
        );
    }
    let mut saved = Saved {
        enabled: update.enabled,
        mode: update.mode,
        program: update.program.trim().to_owned(),
        arguments: tidy(&update.arguments),
        check_arguments: tidy(&update.check_arguments),
        webhook_url: update.webhook_url.trim().to_owned(),
        secret: current.secret,
        name,
        fallback: update.fallback,
        fallback_per_day,
    };
    if !saved.webhook_url.is_empty()
        && let Err(reason) = check_webhook_url(&saved.webhook_url)
    {
        return error(StatusCode::BAD_REQUEST, "bad-webhook", reason);
    }
    if saved.enabled {
        match saved.mode {
            ExternalMode::Command => {
                if saved.program.is_empty() {
                    return error(StatusCode::BAD_REQUEST, "no-program", "Name the program delune should run.");
                }
                if !saved.arguments.iter().any(|a| a.contains("{url}")) {
                    return error(StatusCode::BAD_REQUEST, "no-url", "One argument has to contain {url}.");
                }
                if !saved.arguments.iter().any(|a| a.contains("{output}")) {
                    return error(
                        StatusCode::BAD_REQUEST,
                        "no-output",
                        "One argument has to contain {output}, the folder to write to.",
                    );
                }
            }
            ExternalMode::Webhook if saved.webhook_url.is_empty() => {
                return error(StatusCode::BAD_REQUEST, "no-webhook", "Give the webhook's address.");
            }
            ExternalMode::Webhook => {}
        }
    }
    let secret_changed = update.secret.is_some();
    match update.secret.as_deref().map(str::trim) {
        None => {}
        Some("") => saved.secret = None,
        Some(secret) => {
            if secret.len() > MAX_SECRET || !secret.chars().all(|c| c.is_ascii_graphic()) {
                return error(
                    StatusCode::BAD_REQUEST,
                    "bad-secret",
                    "The secret can only have letters, digits and symbols, no spaces.",
                );
            }
            let Some(sealed) = app.external.seal(secret) else {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "not-saved", "Couldn't keep the secret safely.");
            };
            saved.secret = Some(sealed);
        }
    }
    // Never the secret itself: only that it changed.
    tracing::info!(
        by = %user.username,
        mode = ?saved.mode,
        program = %saved.program,
        webhook = %loggable_url(&saved.webhook_url),
        secret_changed,
        enabled = saved.enabled,
        fallback = saved.fallback,
        "outside downloader changed"
    );
    app.external.set(saved);
    crate::events::changed(&app, crate::events::Topic::External);
    Json(app.external.settings()).into_response()
}

/// Running programs needs sign-in: in open mode anyone who can reach delune is an admin.
fn refuse_in_open_mode(app: &AppState) -> Option<Response> {
    (app.accounts.mode() == delune_core::api::AuthMode::Open).then(|| {
        error(
            StatusCode::FORBIDDEN,
            "needs-sign-in",
            "The fetch command runs programs on this server, so it needs sign-in: connect Navidrome first.",
        )
    })
}

/// `POST /api/v1/external/fetch`: hand a link to the downloader, then review what it got.
#[utoipa::path(
    post,
    operation_id = "external_fetch",
    path = "/api/v1/external/fetch",
    tag = "downloads",
    request_body = FetchRequest,
    responses(
        (status = 201, description = "Fetching", body = delune_core::api::DownloadJob),
        (status = 400, description = "Not a web address", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 409, description = "No downloader is set up, or the song is on its way", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn fetch(
    State(app): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(request): Json<FetchRequest>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "fetch with the command") {
        return denied;
    }
    if let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    let settings = app.external.settings();
    if !ready(&settings) {
        return error(
            StatusCode::CONFLICT,
            "no-command",
            "No downloader is set up. Add one under Settings if you have one you trust.",
        );
    }
    let meta = match request.deezer_track_id {
        Some(id) => track_metadata(&app, id, &request).await,
        None => Metadata {
            artist: request.artist.as_deref().map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned),
            album: Some(request.title.trim().to_owned()),
            ..Metadata::default()
        },
    };
    let url = match meta.deezer_url().filter(|_| meta.is_track()) {
        Some(link) => link,
        None => request.url.trim().to_owned(),
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(char::is_whitespace) {
        return error(StatusCode::BAD_REQUEST, "bad-url", "That doesn't look like a web address.");
    }
    let title = request.title.trim();
    if title.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no-title", "Say what this is, so it can be reviewed.");
    }
    let callback_base = match settings.mode {
        ExternalMode::Command => String::new(),
        ExternalMode::Webhook => match callback_base(&app, &headers) {
            Some(base) => base,
            None => {
                return error(
                    StatusCode::CONFLICT,
                    "no-address",
                    "Set delune's address under Server, so the downloader can call back.",
                );
            }
        },
    };
    if let Some(refused) = crate::quotas::refuse(&app, &user.username, true) {
        return refused;
    }
    // A song goes into its album, when the library has that album.
    let album_of_song = match (&meta.artist, &meta.album) {
        (Some(artist), Some(album)) if meta.is_track() && user.permissions.download => {
            let asked = delune_core::api::TargetAlbum { artist: artist.clone(), album: album.clone() };
            crate::library::in_library(&app, &asked).await
        }
        _ => None,
    };
    let target = match crate::library::check_target(&app, &user, request.target_album.clone()).await {
        Ok(target) => target.or(album_of_song),
        Err(refused) => return *refused,
    };

    // A song an album lacks may be on its way already, with the rest of them.
    let mut _one = None;
    if request.target_album.is_some()
        && let (Some(target), Some(song)) = (&target, request.deezer_track_id)
    {
        _one = Some(app.gaps.hold().await);
        if let Some(reason) = crate::gaps::already_coming(&app, target, song).await {
            return error(StatusCode::CONFLICT, "on-its-way", reason);
        }
    }

    let (job, cancelled) =
        crate::downloads::begin_external(&app, &settings.name, title, request.artist.as_deref(), &user.username);
    let job = crate::downloads::aim(&app, &job.id, target).unwrap_or(job);
    tracing::info!(id = %job.id, by = %user.username, downloader = %settings.name, mode = ?settings.mode, track = meta.is_track(), "fetching with an outside downloader");
    spawn(&app, settings, &job, cancelled, url, meta, callback_base);
    (StatusCode::CREATED, Json(job)).into_response()
}

/// Whether `user` may hand things to the outside downloader, and it's set up.
pub(crate) fn may_fetch(app: &AppState, user: &CurrentUser) -> bool {
    shown_to(app, user).is_some_and(|downloader| downloader.ready)
}

/// Fetch one song from Deezer for a library album, on `username`'s behalf: what the
/// album lacks ([`crate::gaps`]), once whoever asked was allowed to. `base` is where a
/// webhook reaches delune ([`callback_base`]).
///
/// # Errors
/// Why it didn't start, in a line.
pub(crate) async fn fetch_missing(
    app: &AppState,
    username: &str,
    song: &crate::explore::sources::ListedSong,
    target: &delune_core::api::TargetAlbum,
    base: Option<&str>,
) -> Result<DownloadJob, String> {
    let settings = app.external.settings();
    if !ready(&settings) || app.accounts.mode() == delune_core::api::AuthMode::Open {
        return Err("No downloader is set up.".to_owned());
    }
    let Some(id) = song.deezer_id else { return Err("It isn't on Deezer.".to_owned()) };
    let request = FetchRequest {
        url: String::new(),
        title: song.title.clone(),
        artist: song.artist.clone().or_else(|| Some(target.artist.clone())),
        deezer_track_id: Some(id),
        target_album: Some(target.clone()),
    };
    let meta = track_metadata(app, id, &request).await;
    let url = meta.deezer_url().unwrap_or_default();
    let callback_base = match settings.mode {
        ExternalMode::Command => String::new(),
        ExternalMode::Webhook => {
            base.ok_or("Set delune's address under Server, so the downloader can call back.")?.to_owned()
        }
    };
    let (job, cancelled) =
        crate::downloads::begin_external(app, &settings.name, &request.title, request.artist.as_deref(), username);
    let job = crate::downloads::aim(app, &job.id, request.target_album).unwrap_or(job);
    tracing::info!(id = %job.id, by = %username, downloader = %settings.name, "fetching a song an album lacks");
    spawn(app, settings, &job, cancelled, url, meta, callback_base);
    Ok(job)
}

/// What's known about Deezer's song `id`: what the request says, and what Deezer
/// adds when it answers (its album, the album's id and the song's ISRC).
async fn track_metadata(app: &AppState, id: u64, request: &FetchRequest) -> Metadata {
    let found = crate::music::deezer(app, &format!("/track/{id}"), &[]).await;
    track_metadata_from(id, request, found.as_ref())
}

/// [`track_metadata`], from Deezer's answer `found`, if any.
fn track_metadata_from(id: u64, request: &FetchRequest, found: Option<&serde_json::Value>) -> Metadata {
    let text = |pointer: &str| {
        found
            .and_then(|f| f.pointer(pointer))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let asked = |value: Option<&str>| value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    let isrc = text("/isrc").filter(|i| i.len() == 12 && i.bytes().all(|b| b.is_ascii_alphanumeric()));
    Metadata {
        artist: asked(request.artist.as_deref()).or_else(|| text("/artist/name").map(str::to_owned)),
        album: text("/album/title").map(str::to_owned),
        deezer_id: found.and_then(|f| f.pointer("/album/id")).and_then(serde_json::Value::as_u64),
        upc: None,
        isrcs: isrc.map(|i| vec![i.to_owned()]).unwrap_or_default(),
        track_count: Some(1),
        track: asked(Some(&request.title)).or_else(|| text("/title").map(str::to_owned)),
        deezer_track_id: Some(id),
        spotify_url: None,
    }
}

/// Run the fetch for `job` in the background; what it leaves goes on to review.
fn spawn(
    app: &AppState,
    settings: ExternalSource,
    job: &DownloadJob,
    cancelled: tokio::sync::watch::Receiver<bool>,
    url: String,
    meta: Metadata,
    callback_base: String,
) {
    let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
    let (app, id) = (app.clone(), job.id.clone());
    tokio::spawn(async move {
        let meta = with_spotify_link(&app.external.spotify, &settings, &url, meta).await;
        match settings.mode {
            ExternalMode::Command => {
                let work = run_trying(&settings, &url, &staging, &meta, app.external.spotify.configured());
                crate::downloads::run_fetch(&app, &id, cancelled, work).await;
            }
            ExternalMode::Webhook => {
                let hook = Hook {
                    external: app.external.clone(),
                    webhook_url: settings.webhook_url.clone(),
                    secret: app.external.secret(),
                    callback_base,
                };
                let work = hook.run(&id, &url, &staging, &meta);
                crate::downloads::run_fetch(&app, &id, cancelled, work).await;
            }
        }
    });
}

/// Why a hunt's fallback fetch didn't start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotStarted {
    /// Not switched on, not set up, or open mode: nothing is said about it.
    Off,
    /// Something worth showing on the hunt.
    Refused(String),
}

/// Whether hunt `hunt` should fall back to the outside downloader by itself now: it's
/// switched on as a fallback, it hasn't been tried for this hunt yet (by itself or by
/// hand), a fetch may start ([`fetch_refusal`]), and the hunt found nothing usable.
/// Copies on offer that someone may pick (`pickable`) are left to them: they can still
/// choose "Fetch with" by hand.
#[must_use]
pub fn fallback_wanted(settings: &ExternalSource, open_mode: bool, hunt: &Hunt, pickable: bool) -> bool {
    use delune_core::api::HuntStatus;
    settings.fallback
        && !hunt.fallback_tried
        && fetch_refusal(settings, open_mode, hunt).is_none()
        && match hunt.status {
            HuntStatus::Watching => true,
            HuntStatus::NeedsPick => !pickable,
            _ => false,
        }
}

/// Why hunt `hunt` can't be handed to the outside downloader now, with the status
/// and code to answer with: none set up, open mode, a copy on its way or found, or no
/// album on Deezer to hand over. `None` when it can. A fetch that missed may be tried
/// again by hand (within the daily limit); the fallback only ever goes once
/// ([`fallback_wanted`]).
#[must_use]
pub fn fetch_refusal(
    settings: &ExternalSource,
    open_mode: bool,
    hunt: &Hunt,
) -> Option<(StatusCode, &'static str, String)> {
    use delune_core::api::HuntStatus;
    if !ready(settings) || open_mode {
        return Some((StatusCode::CONFLICT, "no-command", "No downloader is set up.".to_owned()));
    }
    let waiting = matches!(hunt.status, HuntStatus::Watching | HuntStatus::NeedsPick)
        || (hunt.status == HuntStatus::Searching && !hunt.looking_up);
    if hunt.download_id.is_some() || !waiting {
        return Some((StatusCode::CONFLICT, "busy", "It's already downloading, or found a copy.".to_owned()));
    }
    // One after an album's missing songs hands those over, not the album.
    if hunt.deezer_id.is_none() && !hunt.only_missing {
        return Some((
            StatusCode::CONFLICT,
            "not-on-deezer",
            "It isn't on Deezer, so there's nothing to hand over.".to_owned(),
        ));
    }
    None
}

/// The outside downloader as `user` sees it on `/session`: only for people who may
/// fetch with it, and only once one is switched on.
#[must_use]
pub fn shown_to(app: &AppState, user: &CurrentUser) -> Option<ExternalDownloader> {
    if !user.permissions.settings {
        return None;
    }
    let settings = app.external.settings();
    let open_mode = app.accounts.mode() == delune_core::api::AuthMode::Open;
    settings.enabled.then(|| ExternalDownloader { ready: ready(&settings) && !open_mode, name: settings.name })
}

/// Start a hunt's fallback fetch, tied to the hunt so it checks and speaks for the
/// job. The caller has already checked [`fallback_wanted`] and the daily limit.
///
/// # Errors
/// When there's no way to hand it over.
pub fn start_fallback(app: &AppState, hunt: &Hunt, meta: Metadata) -> Result<DownloadJob, NotStarted> {
    let settings = app.external.settings();
    if !ready(&settings) {
        return Err(NotStarted::Off);
    }
    let Some(url) = meta.deezer_url() else { return Err(NotStarted::Off) };
    let callback_base = match settings.mode {
        ExternalMode::Command => String::new(),
        ExternalMode::Webhook => match crate::server_settings::public_url(app) {
            Some(base) => base.trim_end_matches('/').to_owned(),
            None => return Err(NotStarted::Refused("Set delune's address under Server, so it can call back.".into())),
        },
    };
    let (job, cancelled) = crate::downloads::begin_fetch(
        app,
        &settings.name,
        &hunt.album,
        Some(&hunt.artist),
        &hunt.requested_by,
        Some(hunt.id.clone()),
    );
    tracing::info!(id = %job.id, hunt = %hunt.id, downloader = %settings.name, mode = ?settings.mode, "falling back to the outside downloader");
    spawn(app, settings, &job, cancelled, url, meta, callback_base);
    Ok(job)
}

/// Where a webhook downloader reaches delune: its public address, or the one this
/// request came to.
pub(crate) fn callback_base(app: &AppState, headers: &HeaderMap) -> Option<String> {
    if let Some(url) = crate::server_settings::public_url(app) {
        return Some(url.trim_end_matches('/').to_owned());
    }
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok())?;
    if host.is_empty() || host.contains(['/', '@', '?', '#', ' ']) {
        return None;
    }
    let https =
        headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|p| p.eq_ignore_ascii_case("https"));
    Some(format!("{}://{host}", if https { "https" } else { "http" }))
}

/// A webhook fetch: what it needs once the request that started it is gone.
struct Hook {
    external: Arc<External>,
    webhook_url: String,
    secret: Option<String>,
    callback_base: String,
}

impl Hook {
    /// Hand the link over, then wait for the signed callback.
    async fn run(self, id: &str, url: &str, staging: &Path, meta: &Metadata) -> Result<Option<Ending>, String> {
        if let Err(e) = tokio::fs::create_dir_all(staging).await {
            return Err(format!("Couldn't make a folder to download into: {e}"));
        }
        let token = hex::encode(random_bytes::<32>());
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_deref().unwrap_or(&token).as_bytes());
        let callback = format!("{}/api/v1/external/callback/{id}/{token}", self.callback_base);
        let (answer, _forget) = self.external.expect_callback(id, token, key);
        let mut payload = serde_json::json!({
            "url": url,
            "output": staging.display().to_string(),
            "job_id": id,
            "callback": callback,
        });
        if let (Some(payload), serde_json::Value::Object(fields)) = (payload.as_object_mut(), meta.json()) {
            payload.extend(fields);
        }
        let status = post(&self.webhook_url, self.secret.as_deref(), &payload).await?;
        tracing::info!(%id, webhook = %loggable_url(&self.webhook_url), status = status.as_u16(), staging = %staging.display(), "handed the fetch to the webhook");
        if !status.is_success() {
            return Err(format!("The webhook answered {}.", status.as_u16()));
        }
        match tokio::time::timeout(TIMEOUT, answer).await {
            Ok(Ok(outcome)) => outcome.map(|()| Some(Ending { track: meta.is_track(), ..Ending::default() })),
            Ok(Err(_)) => Err("The downloader never called back.".to_owned()),
            Err(_) => Err("The downloader took longer than an hour; gave up.".to_owned()),
        }
    }
}

/// POST `body` to the webhook, refusing addresses it may not reach.
async fn post(webhook_url: &str, secret: Option<&str>, body: &serde_json::Value) -> Result<StatusCode, String> {
    let url = check_webhook_url(webhook_url).map_err(str::to_owned)?;
    let client = client_for(&url).await?;
    let mut request = client.post(url).json(body);
    if let Some(secret) = secret {
        request = request.bearer_auth(secret);
    }
    match request.send().await {
        Ok(response) => Ok(response.status()),
        Err(e) if e.is_timeout() => Err(format!("No answer in {} s.", ASK_TIMEOUT.as_secs())),
        Err(e) if e.is_connect() => Err("Couldn't connect.".to_owned()),
        Err(e) => Err(format!("Failed: {}", e.without_url())),
    }
}

/// A client that only reaches the addresses `url` resolves to now, once they're
/// checked, and follows no redirects: a DNS answer or a redirect can't move it onto
/// a forbidden address.
async fn client_for(url: &url::Url) -> Result<reqwest::Client, String> {
    let https = url.scheme() == "https";
    let builder = reqwest::Client::builder()
        .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(ASK_TIMEOUT);
    let builder = match url.host() {
        Some(url::Host::Ipv4(ip)) => {
            may_reach(IpAddr::V4(ip), https).map_err(str::to_owned)?;
            builder
        }
        Some(url::Host::Ipv6(ip)) => {
            may_reach(IpAddr::V6(ip), https).map_err(str::to_owned)?;
            builder
        }
        Some(url::Host::Domain(name)) => {
            let port = url.port_or_known_default().unwrap_or(443);
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((name, port)).await.map_err(|_| format!("Couldn't find {name}."))?.collect();
            if addrs.is_empty() {
                return Err(format!("Couldn't find {name}."));
            }
            for addr in &addrs {
                may_reach(addr.ip(), https).map_err(str::to_owned)?;
            }
            builder.resolve_to_addrs(name, &addrs)
        }
        None => return Err("That address has no host.".to_owned()),
    };
    builder.build().map_err(|e| format!("Couldn't get ready to send: {e}"))
}

/// Whether a webhook address is acceptable as written. Host names are checked again
/// when sent to, once they're resolved.
fn check_webhook_url(text: &str) -> Result<url::Url, &'static str> {
    let url = url::Url::parse(text).map_err(|_| "That isn't a web address.")?;
    let https = match url.scheme() {
        "https" => true,
        "http" => false,
        _ => return Err("The webhook has to be an https address."),
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Put the secret in the secret field, not the address.");
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => may_reach(IpAddr::V4(ip), https)?,
        Some(url::Host::Ipv6(ip)) => may_reach(IpAddr::V6(ip), https)?,
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            if matches!(name.as_str(), "metadata" | "metadata.google.internal" | "instance-data")
                || name.ends_with(".internal") && name.starts_with("metadata")
            {
                return Err("delune doesn't send to cloud metadata addresses.");
            }
        }
        None => return Err("That isn't a web address."),
    }
    Ok(url)
}

/// Whether delune may send a webhook to `ip`: never link-local or metadata addresses,
/// and plain http only to this machine or the local network.
fn may_reach(ip: IpAddr, https: bool) -> Result<(), &'static str> {
    let ip = canonical(ip);
    if forbidden(ip) {
        return Err("delune doesn't send to link-local or cloud metadata addresses.");
    }
    if !https && !local(ip) {
        return Err("Plain http only goes to this machine or the local network; use https.");
    }
    Ok(())
}

/// An IPv4 address written as IPv6 (`::ffff:a.b.c.d`), as IPv4.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Addresses no webhook goes to: link-local (where cloud metadata services live),
/// the metadata addresses themselves, and ones that aren't a single host.
fn forbidden(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => forbidden_v4(v4),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            v6.is_unspecified()
                || v6.is_multicast()
                // fe80::/10, link-local.
                || (s[0] & 0xffc0) == 0xfe80
                // AWS's metadata service over IPv6.
                || v6 == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
                // NAT64 (64:ff9b::/96) to a forbidden IPv4 address.
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
                    && forbidden_v4(Ipv4Addr::from_bits(u32::from(s[6]) << 16 | u32::from(s[7]))))
        }
    }
}

fn forbidden_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_link_local() // 169.254.0.0/16: AWS, GCP, Azure, DigitalOcean… metadata
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || o[0] == 0
        // Alibaba Cloud's metadata service.
        || v4 == Ipv4Addr::new(100, 100, 100, 200)
        // 192.0.0.0/24, IETF assignments, which hold Oracle Cloud's 192.0.0.192.
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
}

/// This machine or the local network: loopback, private ranges, carrier-grade NAT
/// (Tailscale), and IPv6 unique-local addresses.
fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// `POST /api/v1/external/callback/{id}/{token}`: a webhook downloader says it's
/// done. Not signed in: the single-use token in the address and the signature over
/// the body (`x-delune-signature: sha256=<hex>`) prove who it is.
#[utoipa::path(
    post,
    operation_id = "external_callback",
    path = "/api/v1/external/callback/{id}/{token}",
    tag = "downloads",
    security(()),
    params(
        ("id" = String, Path, description = "The job"),
        ("token" = String, Path, description = "The job's callback token"),
    ),
    request_body(content = String, description = "`status=ok`, or `status=failed&error=…` (percent-encoded, at most 300 characters); nothing else"),
    responses(
        (status = 204, description = "Taken"),
        (status = 400, description = "Not a callback", body = delune_core::api::ApiError),
        (status = 401, description = "Bad signature, or a stale or unknown token", body = delune_core::api::ApiError),
        (status = 413, description = "Too big"),
    ),
)]
pub async fn callback(
    State(app): State<AppState>,
    UrlPath((id, token)): UrlPath<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let signature = headers.get(SIGNATURE_HEADER).and_then(|v| v.to_str().ok());
    match app.external.answer(&id, &token, signature, &body) {
        Ok(()) => {
            tracing::info!(%id, "outside downloader called back");
            StatusCode::NO_CONTENT.into_response()
        }
        Err(Refusal::Stale) => {
            tracing::warn!(%id, "refused a callback with a stale or unknown token");
            error(StatusCode::UNAUTHORIZED, "stale-token", "That callback address has lapsed.")
        }
        Err(Refusal::BadSignature) => {
            tracing::warn!(%id, "refused a callback with a bad signature");
            error(StatusCode::UNAUTHORIZED, "bad-signature", "The signature doesn't match.")
        }
        Err(Refusal::BadBody) => {
            error(StatusCode::BAD_REQUEST, "bad-callback", "Send status=ok, or status=failed&error=…, nothing else.")
        }
    }
}

/// `POST /api/v1/external/test`: try the saved downloader without fetching anything.
#[utoipa::path(
    post,
    operation_id = "external_test",
    path = "/api/v1/external/test",
    tag = "settings",
    responses(
        (status = 200, description = "How it went", body = ExternalTest),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn test(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "test the downloader") {
        return denied;
    }
    if let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    let settings = app.external.settings();
    let result = match settings.mode {
        ExternalMode::Command => test_command(&settings).await,
        ExternalMode::Webhook => test_webhook(&settings.webhook_url, app.external.secret().as_deref()).await,
    };
    Json(result).into_response()
}

fn tested(ok: bool, line: impl Into<String>) -> ExternalTest {
    let line: String = line.into();
    ExternalTest { ok, line: line.chars().take(120).collect() }
}

async fn test_webhook(webhook_url: &str, secret: Option<&str>) -> ExternalTest {
    if webhook_url.is_empty() {
        return tested(false, "No address");
    }
    let started = Instant::now();
    match post(webhook_url, secret, &serde_json::json!({ "test": true })).await {
        Ok(status) => {
            tested(status.is_success(), format!("{} in {} ms", status.as_u16(), started.elapsed().as_millis()))
        }
        Err(reason) => tested(false, reason),
    }
}

async fn test_command(settings: &ExternalSource) -> ExternalTest {
    if settings.program.is_empty() {
        return tested(false, "No program");
    }
    let Some(path) = find_program(&settings.program) else {
        return tested(false, format!("{} isn't installed where delune can see it.", settings.program));
    };
    if settings.check_arguments.is_empty() {
        return tested(true, path.display().to_string());
    }
    let run = tokio::process::Command::new(&path)
        .args(&settings.check_arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(ASK_TIMEOUT, run).await {
        Ok(Ok(output)) => {
            let text = String::from_utf8_lossy(if output.stdout.is_empty() { &output.stderr } else { &output.stdout })
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or_default()
                .to_owned();
            if output.status.success() {
                tested(true, if text.is_empty() { path.display().to_string() } else { text })
            } else {
                tested(false, format!("{} stopped ({}). {text}", settings.name, output.status))
            }
        }
        Ok(Err(e)) => tested(false, format!("Couldn't run {}: {e}", settings.name)),
        Err(_) => tested(false, format!("{} didn't finish in {} s.", settings.name, ASK_TIMEOUT.as_secs())),
    }
}

/// Where `program` is: a path as given, or the first match on `PATH`.
pub(crate) fn find_program(program: &str) -> Option<PathBuf> {
    let runnable = |path: &Path| {
        let Ok(meta) = std::fs::metadata(path) else { return false };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            meta.is_file()
        }
    };
    if program.contains(std::path::MAIN_SEPARATOR) || program.contains('/') {
        let path = PathBuf::from(program);
        return runnable(&path).then_some(path);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(program)).find(|p| runnable(p))
}

/// How a fetch that worked ended, for when it left nothing behind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ending {
    /// Such as `exit 0`; none for a webhook.
    pub exit: Option<String>,
    /// The latest line it printed, on either stream, that says why it didn't work
    /// (`telling_line`): never a timing, progress or summary line, and with
    /// anything secret hidden.
    pub said: Option<String>,
    /// It was one song, not an album.
    pub track: bool,
}

/// What a hunt says when `name`'s fetch didn't get it, from its job's `error`: the
/// downloader's own last line when it printed one ("spotty: No results for this
/// track"), what went wrong when that's known (not installed, timed out, its webhook's
/// error), and "Not found with `name`" only when it said nothing.
///
/// `last_line` is the job's own copy of what the downloader printed last, used when
/// `error` only says it got nothing.
#[must_use]
pub fn missed_line(name: &str, error: Option<&str>, last_line: Option<&str>) -> String {
    let error = error.map(str::trim).filter(|e| !e.is_empty());
    let Some(error) = error else { return format!("Not found with {name}") };
    // Jobs saved before the line was chosen may hold any line, so it's checked again.
    let telling = |line: Option<&str>| line.map(str::trim).filter(|l| says_why(l)).map(redacted);
    if let Some((before, said)) = error.split_once(LAST_LINE) {
        return match telling(Some(said)) {
            Some(said) => format!("{name}: {said}"),
            None => before.to_owned(),
        };
    }
    if error.ends_with(GOT_NOTHING) {
        return match telling(last_line) {
            Some(said) => format!("{name}: {said}"),
            None => format!("{name} {GOT_NOTHING}"),
        };
    }
    if error.ends_with(LEFT_NOTHING) || error == NO_MUSIC {
        return format!("Not found with {name}");
    }
    error.to_owned()
}

/// How [`left_nothing`] and [`stopped`] bring in the program's last line.
const LAST_LINE: &str = " Last line: ";
/// How fetches that left nothing were explained before (kept for jobs saved then).
const LEFT_NOTHING: &str = "but left no files.";
/// How [`left_nothing`] ends when the downloader didn't say it found nothing.
const GOT_NOTHING: &str = "didn't get anything.";
/// A fetch that said nothing about how it ended and left nothing.
pub const NO_MUSIC: &str = "The command didn't leave any music behind.";

/// What to say when `name` finished but left no files, once and in plain words:
/// "SpotiFLAC couldn't find this song." when the line it said why in says it found
/// nothing, else that it didn't get anything. The line itself goes on the job
/// separately (`last_line`), never repeated in here.
#[must_use]
pub fn left_nothing(name: &str, ending: &Ending) -> String {
    let what = if ending.track { "song" } else { "album" };
    if ending.said.as_deref().is_some_and(says_not_found) {
        return format!("{name} couldn't find this {what}.");
    }
    format!("{name} {GOT_NOTHING}")
}

/// Whether a downloader's last line says it found nothing to fetch.
fn says_not_found(line: &str) -> bool {
    let line = line.to_lowercase();
    [
        "no tracks found",
        "no results",
        "not found",
        "nothing found",
        "couldn't find",
        "could not find",
        "unable to find",
        "no match",
        "not available",
    ]
    .iter()
    .any(|phrase| line.contains(phrase))
}

/// What to say when `name` failed (`status`, such as `exit 1`): the line it said why
/// in (`telling_line`), more often than not ("No results", "Track not available").
#[must_use]
pub fn stopped(name: &str, status: &str, said: Option<&str>) -> String {
    with_last_line(format!("{name} stopped ({status})."), said)
}

/// Words that say a line is about something that went wrong.
const ERROR_WORDS: &[&str] = &[
    "error",
    "fail",
    "not found",
    "no results",
    "no tracks",
    "nothing found",
    "no match",
    "not available",
    "unavailable",
    "couldn't",
    "could not",
    "can't",
    "cannot",
    "unable",
    "denied",
    "invalid",
    "unsupported",
    "not supported",
    "refused",
    "rejected",
    "forbidden",
    "unauthori",
    "not allowed",
    "exception",
    "panic",
    "fatal",
    "timed out",
    "timeout",
    "rate limit",
    "too many requests",
    "expired",
    "missing",
    "no such",
    "blocked",
    "quota",
    "abort",
];

/// Words a timing or summary line starts with.
const NOISE_STARTS: &[&str] = &[
    "elapsed",
    "time",
    "took",
    "total",
    "done",
    "finished",
    "complete",
    "completed",
    "summary",
    "progress",
    "speed",
    "eta",
    "remaining",
];
/// Words a progress line starts with, when a count ("3/12") follows.
const PROGRESS_STARTS: &[&str] = &["downloading", "downloaded", "processing", "fetching", "track", "tracks"];

/// Whether `line` says why a downloader didn't work: it reads like an error and isn't
/// a timing, progress or summary line ("Elapsed time for this download loop: 5s",
/// "42%", "Downloading 3/12", "Done", "Total: 0 failed", "1.2 MB/s", "-----").
fn says_why(line: &str) -> bool {
    let lower = line.trim().to_lowercase();
    if lower.is_empty() || is_noise(&lower) {
        return false;
    }
    ERROR_WORDS.iter().any(|w| lower.contains(w)) || has_http_failure(&lower)
}

/// A timing, progress or summary line (`lower` is lowercased).
fn is_noise(lower: &str) -> bool {
    let first = lower.trim_start_matches(|c: char| !c.is_alphanumeric());
    let first_word: String = first.chars().take_while(|c| c.is_alphabetic()).collect();
    if NOISE_STARTS.contains(&first_word.as_str()) {
        return true;
    }
    // Bare counters, fractions and separators.
    if !lower.chars().any(char::is_alphabetic) {
        return true;
    }
    let words: Vec<&str> =
        lower.split(|c: char| !(c.is_alphanumeric() || "%/.".contains(c))).filter(|w| !w.is_empty()).collect();
    let numeric = |w: &str| {
        let w = w.trim_end_matches('%');
        w.starts_with(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || c == '.')
    };
    // A percentage or a speed ("12.5%", "3.4 mb/s", "800kb/s").
    let speed = |w: &str| {
        let unit = w.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        ["b/s", "kb/s", "mb/s", "gb/s", "kib/s", "mib/s", "gib/s"].contains(&unit)
    };
    if words.iter().any(|w| (w.len() > 1 && w.ends_with('%') && numeric(w)) || speed(w)) {
        return true;
    }
    let count = |w: &str| w.split_once('/').is_some_and(|(a, b)| numeric(a) && numeric(b));
    if PROGRESS_STARTS.contains(&first_word.as_str()) && words.iter().any(|w| count(w)) {
        return true;
    }
    // A tally that counts no errors ("0 failed", "errors: 0").
    let counted = |w: &str| w.starts_with("fail") || w.starts_with("error");
    words.windows(2).any(|pair| (pair[0] == "0" && counted(pair[1])) || (counted(pair[0]) && pair[1] == "0"))
}

/// An HTTP status of 400 or more named as one ("HTTP 403", "status 429", "code: 500").
fn has_http_failure(lower: &str) -> bool {
    ["http", "status", "code", "response"].iter().any(|label| {
        lower.match_indices(label).any(|(at, _)| {
            let rest = lower[at + label.len()..].trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
            let rest = ["1.1 ", "1.0 ", "2 "].iter().find_map(|v| rest.strip_prefix(v)).map_or(rest, str::trim_start);
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.len() == 3 && matches!(digits.as_bytes()[0], b'4' | b'5')
        })
    })
}

/// The latest of `lines` (oldest first) that says why the downloader didn't work, with
/// anything secret hidden; none when no line does. Only this one line ever reaches the
/// apps.
pub(crate) fn telling_line<'a>(lines: impl DoubleEndedIterator<Item = &'a String>) -> Option<String> {
    lines.rev().find(|l| says_why(l)).map(|l| redacted(l))
}

/// Words after which the next word is a credential.
const SECRET_BEFORE: &[&str] = &["bearer", "basic", "authorization"];

/// `line` with anything that looks like a credential hidden: web addresses past their
/// host (a path or query can hold a token), values named like a secret
/// (`token=…`, `Bearer …`) and long random-looking words.
pub(crate) fn redacted(line: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut hide_next = false;
    for word in line.split_whitespace() {
        if std::mem::take(&mut hide_next) {
            out.push("<hidden>".to_owned());
            continue;
        }
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        let lower = bare.to_ascii_lowercase();
        if let Some(scheme) = word.find("://") {
            let start = word[..scheme].rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |i| i + 1);
            let end = word.trim_end_matches(['.', ',', ';', ':', ')', '\'', '"']).len().max(scheme + 3);
            out.push(format!("{}{}{}", &word[..start], loggable_url(&word[start..end]), &word[end..]));
        } else if let Some((key, _)) = word.split_once(['=', ':']).filter(|(k, v)| {
            let k = k.to_ascii_lowercase();
            !v.is_empty() && SECRETISH.iter().any(|w| k.contains(w))
        }) {
            out.push(format!("{key}{}<hidden>", &word[key.len()..=key.len()]));
        } else if SECRET_BEFORE.contains(&lower.as_str())
            || (word.ends_with(':') && SECRETISH.iter().any(|w| lower.contains(w)))
        {
            out.push(word.to_owned());
            hide_next = true;
        } else if looks_random(bare) {
            out.push("<hidden>".to_owned());
        } else {
            out.push(word.to_owned());
        }
    }
    out.join(" ")
}

/// A long word of letters and digits mixed, like a token or a key.
fn looks_random(word: &str) -> bool {
    word.chars().count() >= 20
        && word.chars().all(|c| c.is_ascii_alphanumeric() || "-_+/=.".contains(c))
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_alphabetic())
}

/// `note`, then the program's last line, kept to [`NOTE_LIMIT`].
fn with_last_line(mut note: String, last_line: Option<&str>) -> String {
    if let Some(line) = last_line {
        note.push_str(LAST_LINE);
        note.push_str(line);
    }
    if note.chars().count() > NOTE_LIMIT {
        note = note.chars().take(NOTE_LIMIT - 1).collect::<String>() + "…";
    }
    note
}

/// The last lines a program printed, on stdout and stderr together.
#[derive(Default)]
struct Tail(std::collections::VecDeque<String>);

impl Tail {
    fn push(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.0.len() == KEEP_OUTPUT {
            self.0.pop_front();
        }
        self.0.push_back(line.chars().take(LINE_LIMIT).collect());
    }
}

/// Read `stream` to its end, keeping its last lines in `tail`. A line is ended by
/// `\n` or `\r` (progress bars), and only its first [`LINE_LIMIT`] characters are
/// kept, so a program that never ends a line can't fill memory.
async fn drain(mut stream: impl AsyncRead + Unpin, tail: &Mutex<Tail>) {
    let mut buffer = vec![0u8; 8 * 1024];
    let mut line: Vec<u8> = Vec::new();
    loop {
        let read = match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        for &byte in &buffer[..read] {
            if byte == b'\n' || byte == b'\r' {
                lock(tail).push(&String::from_utf8_lossy(&line));
                line.clear();
            } else if line.len() < LINE_LIMIT * 4 {
                line.push(byte);
            }
        }
    }
    lock(tail).push(&String::from_utf8_lossy(&line));
}

/// The command's arguments with the link, folder and album's details filled in.
/// Each value lands inside the argument it was written in; none can add an argument.
fn arguments_for(settings: &ExternalSource, url: &str, staging: &Path, meta: &Metadata) -> Vec<String> {
    let output = staging.display().to_string();
    let value = |key: &str| {
        Some(match key {
            "url" => url.to_owned(),
            "output" => output.clone(),
            _ => meta.value(key),
        })
    };
    settings.arguments.iter().map(|a| fill(a, value)).collect()
}

/// Whether `link` is already a Spotify link.
fn is_spotify(link: &str) -> bool {
    link.starts_with("https://open.spotify.com/") || link.starts_with("spotify:")
}

/// Whether the downloader is one that only takes Spotify links: SpotiFLAC, by its
/// name or its program's, whose argument parser refuses anything else and then
/// exits 0 saying "No tracks found to download.".
fn takes_only_spotify(settings: &ExternalSource) -> bool {
    [settings.name.as_str(), file_name(&settings.program)].iter().any(|n| n.to_lowercase().contains("spotiflac"))
}

/// `meta` with its Spotify link, when the downloader may use one: its arguments
/// name `{spotify_url}` or `{url}` (which may become it), or it's a webhook. Only for
/// what delune found on Deezer, never for a link someone pasted.
async fn with_spotify_link(
    links: &crate::spotify_links::SpotifyLinks,
    settings: &ExternalSource,
    url: &str,
    mut meta: Metadata,
) -> Metadata {
    let wants = match settings.mode {
        ExternalMode::Webhook => true,
        ExternalMode::Command => settings.arguments.iter().any(|a| a.contains("{url}") || a.contains("{spotify_url}")),
    };
    if wants && meta.spotify_url.is_none() && meta.deezer_url().is_some() && !is_spotify(url) {
        meta.spotify_url = links.find(&meta.spotify_wanted()).await;
        if meta.spotify_url.is_none() && takes_only_spotify(settings) && !links.configured() {
            tracing::warn!(
                "the downloader only takes Spotify links; set DELUNE_SPOTIFY_CLIENT_ID and DELUNE_SPOTIFY_CLIENT_SECRET so delune can find them"
            );
        }
    }
    meta
}

/// The links to try as `{url}`, in order: the one given (Deezer's, or what was
/// pasted), then the Spotify link if there is one, for a downloader that left
/// nothing with the first. A downloader that only takes Spotify links gets only that.
///
/// # Errors
/// When it only takes Spotify links and there's none.
fn links_to_try(
    settings: &ExternalSource,
    url: &str,
    meta: &Metadata,
    configured: bool,
) -> Result<Vec<String>, String> {
    if is_spotify(url) {
        return Ok(vec![url.to_owned()]);
    }
    let spotify = meta.spotify_url.clone().filter(|s| s != url);
    if takes_only_spotify(settings) {
        let name = shown_name(settings);
        let what = if meta.is_track() { "song" } else { "album" };
        return match spotify {
            Some(link) => Ok(vec![link]),
            None if !configured => {
                Err(format!("{name} needs a Spotify link, and delune has no Spotify keys to find one."))
            }
            None => Err(format!("{name} needs a Spotify link, and this {what} isn't on Spotify.")),
        };
    }
    let uses_url = settings.arguments.iter().any(|a| a.contains("{url}"));
    Ok(std::iter::once(url.to_owned()).chain(spotify.filter(|_| uses_url)).collect())
}

/// What the apps call the downloader: its name, or its program's file name.
fn shown_name(settings: &ExternalSource) -> String {
    if settings.name.is_empty() { file_name(&settings.program).to_owned() } else { settings.name.clone() }
}

/// Whether anything is in `folder`, at any depth.
pub(crate) fn has_files(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else { return false };
    entries.filter_map(Result::ok).any(|e| {
        let path = e.path();
        if path.is_dir() { has_files(&path) } else { true }
    })
}

/// Run the command with each of [`links_to_try`] as `{url}` in turn, moving on only
/// when one finished (exit 0) and left nothing; how the last one ended otherwise.
#[cfg(test)]
async fn run(settings: &ExternalSource, url: &str, staging: &Path, meta: &Metadata) -> Result<Option<Ending>, String> {
    run_trying(settings, url, staging, meta, true).await
}

/// [`run`], told whether Spotify links can be looked up at all (`configured`).
async fn run_trying(
    settings: &ExternalSource,
    url: &str,
    staging: &Path,
    meta: &Metadata,
    configured: bool,
) -> Result<Option<Ending>, String> {
    let links = links_to_try(settings, url, meta, configured)?;
    let mut ended = Ok(None);
    for (n, link) in links.iter().enumerate() {
        ended = run_once(settings, link, staging, meta).await;
        let left_nothing = matches!(ended, Ok(Some(_))) && !has_files(staging);
        if !left_nothing || n + 1 == links.len() {
            break;
        }
        tracing::info!(next = %loggable_url(&links[n + 1]), "the downloader left nothing; trying the next link");
    }
    ended
}

/// Run the command once with `url`, returning how it ended, or what went wrong if
/// anything did.
async fn run_once(
    settings: &ExternalSource,
    url: &str,
    staging: &Path,
    meta: &Metadata,
) -> Result<Option<Ending>, String> {
    if let Err(e) = tokio::fs::create_dir_all(staging).await {
        return Err(format!("Couldn't make a folder to download into: {e}"));
    }
    let arguments = arguments_for(settings, url, staging, meta);
    let name = shown_name(settings);
    let mut child = match tokio::process::Command::new(&settings.program)
        .args(&arguments)
        .current_dir(staging)
        .stdin(Stdio::null())
        // Both streams are read as they come, so a full pipe can't stall the program.
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{name} isn't installed where delune can see it."));
        }
        Err(e) => return Err(format!("Couldn't run {name}: {e}")),
    };

    // Keep the last few lines of output; what happened is usually explained there.
    let tail = Mutex::new(Tail::default());
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let wait = async {
        tokio::join!(drain(stdout, &tail), drain(stderr, &tail));
        child.wait().await
    };
    let waited = tokio::time::timeout(TIMEOUT, wait).await;
    let tail = tail.into_inner().unwrap_or_else(PoisonError::into_inner);
    let status = match &waited {
        Ok(Ok(status)) => status.code().map_or_else(|| status.to_string(), |code| format!("exit {code}")),
        Ok(Err(_)) => "unknown".to_owned(),
        Err(_) => "timed out".to_owned(),
    };
    // Once per fetch, with anything that looks like a credential hidden.
    tracing::info!(
        program = %settings.program,
        args = ?loggable_args(&arguments),
        %status,
        staging = %staging.display(),
        "fetch command finished"
    );
    // Everything it printed last, for working out what happened; only one chosen line
    // ever reaches the apps.
    if !tail.0.is_empty() {
        let printed: Vec<String> = tail.0.iter().map(|l| redacted(l)).collect();
        tracing::info!(program = %settings.program, tail = ?printed, "fetch command output");
    }
    match waited {
        Ok(Ok(exit)) if exit.success() => {
            Ok(Some(Ending { exit: Some(status), said: telling_line(tail.0.iter()), track: meta.is_track() }))
        }
        Ok(Ok(_)) => Err(stopped(&name, &status, telling_line(tail.0.iter()).as_deref())),
        Ok(Err(e)) => Err(format!("Couldn't wait for {name}: {e}")),
        Err(_) => Err(format!("{name} took longer than an hour; gave up.")),
    }
}

/// Whether a finished fetch left anything worth reviewing.
#[must_use]
pub fn status_of(files: usize, outcome: &Result<(), String>) -> JobStatus {
    match (files, outcome) {
        (0, _) | (_, Err(_)) => JobStatus::Failed,
        _ => JobStatus::Ready,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(program: &str, arguments: &[&str]) -> ExternalSource {
        ExternalSource {
            enabled: true,
            program: program.into(),
            arguments: arguments.iter().map(|a| (*a).to_owned()).collect(),
            ..ExternalSource::default()
        }
    }

    #[tokio::test]
    async fn runs_the_command_with_the_link_and_folder_filled_in() {
        let dir = std::env::temp_dir().join(format!("delune-external-{}", std::process::id()));
        let settings =
            command("sh", &["-c", "printf %s \"$1\" > \"$2/what-it-got.txt\"", "delune", "{url}", "{output}"]);
        let none = Metadata::default();
        run(&settings, "https://example.com/song", &dir, &none).await.unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("what-it-got.txt")).unwrap(), "https://example.com/song");

        // A link can't become a command: arguments are passed as arguments.
        let sneaky = "https://example.com/x;touch%20/tmp/delune-should-not-exist";
        run(&settings, sneaky, &dir, &none).await.unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("what-it-got.txt")).unwrap(), sneaky);
        assert!(!Path::new("/tmp/delune-should-not-exist").exists());

        let failing = run(
            &command("sh", &["-c", "echo 'error: nope' >&2; exit 3", "delune", "{url}", "{output}"]),
            "https://x/y",
            &dir,
            &none,
        )
        .await;
        assert!(failing.unwrap_err().contains("nope"));
        let missing = run(&command("delune-not-a-program", &["{url}", "{output}"]), "https://x/y", &dir, &none).await;
        assert!(missing.unwrap_err().contains("isn't installed"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("delune-external-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[tokio::test]
    async fn placeholders_are_filled_in_as_separate_arguments_that_cant_inject() {
        let dir = scratch("placeholders");
        let settings = command(
            "sh",
            &[
                "-c",
                "for a in \"$@\"; do printf '%s\\n' \"$a\"; done > \"$1\"/args.txt",
                "delune",
                "{output}",
                "{artist}",
                "--album={album}",
                "{deezer_url}",
                "{deezer_id}",
                "{upc}",
                "{isrcs}",
                "{track_count}",
                "{unknown}",
            ],
        );
        let meta = Metadata {
            artist: Some("Bad\"; touch /tmp/delune-injected; echo \"".into()),
            album: Some("$(touch /tmp/delune-injected) {output}".into()),
            deezer_id: Some(302_127),
            upc: Some("724384960650".into()),
            isrcs: vec!["GBAYE0000351".into(), "GBAYE0000352".into()],
            track_count: Some(12),
            ..Metadata::default()
        };
        run(&settings, "https://example.com/a", &dir, &meta).await.unwrap();
        let got = std::fs::read_to_string(dir.join("args.txt")).unwrap();
        let got: Vec<&str> = got.lines().collect();
        assert_eq!(
            got[1..],
            [
                "Bad\"; touch /tmp/delune-injected; echo \"",
                // A value that looks like a placeholder is left as it is.
                "--album=$(touch /tmp/delune-injected) {output}",
                "https://www.deezer.com/album/302127",
                "302127",
                "724384960650",
                "GBAYE0000351,GBAYE0000352",
                "12",
                "{unknown}",
            ]
        );
        assert!(!Path::new("/tmp/delune-injected").exists());
        // Unknown details are empty, never left as braces.
        assert_eq!(fill("{upc}|{isrcs}", |k| Some(Metadata::default().value(k))), "|");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_command_that_leaves_nothing_says_how_it_ended() {
        let dir = scratch("nothing");
        // Many downloaders only ever print to stdout.
        let settings = command("sh", &["-c", "echo starting; echo 'No results for this album'", "delune", "{url}"]);
        let ending = run(&settings, "https://x/y", &dir, &Metadata::default()).await.unwrap().unwrap();
        assert_eq!(ending.exit.as_deref(), Some("exit 0"));
        assert_eq!(ending.said.as_deref(), Some("No results for this album"));
        // Said once, in plain words; the line itself is kept apart.
        assert_eq!(left_nothing("tool", &ending), "tool couldn't find this album.");
        let song = Ending { track: true, ..ending.clone() };
        assert_eq!(left_nothing("SpotiFLAC", &song), "SpotiFLAC couldn't find this song.");
        let odd = Ending { exit: Some("exit 0".into()), said: None, track: false };
        assert_eq!(left_nothing("tool", &odd), "tool didn't get anything.");

        // Lots of output on both streams, and a line that never ends, don't stall it.
        let noisy = command(
            "sh",
            &[
                "-c",
                "head -c 2000000 /dev/zero | tr '\\0' b; echo; seq 1 50000 >&2; \
                 { printf 'error '; head -c 2000000 /dev/zero | tr '\\0' a; echo; } >&2; echo done",
            ],
        );
        let ending = run(&noisy, "https://x/y", &dir, &Metadata::default()).await.unwrap().unwrap();
        assert!(ending.said.is_some_and(|l| l.starts_with("error a") && l.chars().count() <= LINE_LIMIT));

        let failing = command("sh", &["-c", "echo 'error: only on stdout'; exit 2"]);
        let reason = run(&failing, "https://x/y", &dir, &Metadata::default()).await.unwrap_err();
        assert!(reason.contains("exit 2") && reason.contains("only on stdout"), "{reason}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_name_shown_is_never_a_path() {
        let command = ExternalMode::Command;
        assert_eq!(name_of("", command, "/opt/tools/bin/fetch-album", ""), "fetch-album");
        assert_eq!(name_of("", command, r"C:\Tools\fetch.exe", ""), "fetch.exe");
        assert_eq!(name_of("", command, "fetch-album", ""), "fetch-album");
        assert_eq!(name_of("  My tool ", command, "/opt/tools/bin/fetch-album", ""), "My tool");
        assert_eq!(name_of("/home/me/secret/tool", command, "x", ""), "tool");
        assert_eq!(name_of("", ExternalMode::Webhook, "", "https://hooks.example.com/a/b?t=1"), "hooks.example.com");
        let external = External::default();
        external.set(Saved { program: "/usr/local/bin/getter".into(), ..Saved::default() });
        let shown = external.settings();
        assert_eq!(shown.name, "getter");
        assert!(!shown.name.contains('/'));
    }

    #[test]
    fn logs_never_hold_tokens() {
        let args: Vec<String> =
            ["--token", "abc123", "--api-key=xyz", "https://h.example.com/a?sig=s3", "plain", "sessionid"]
                .map(str::to_owned)
                .to_vec();
        let logged = loggable_args(&args).join(" ");
        for secret in ["abc123", "xyz", "s3", "sessionid"] {
            assert!(!logged.contains(secret), "{logged}");
        }
        assert!(logged.contains("plain") && logged.contains("h.example.com"), "{logged}");
        assert_eq!(loggable_url("https://hooks.example.com/T0/B0/XXXX"), "https://hooks.example.com/…");
    }

    #[test]
    fn the_fallback_has_a_daily_limit() {
        let external = External::default();
        external.set(Saved { fallback_per_day: 2, ..Saved::default() });
        assert!(external.take_fallback_on(100));
        assert!(external.take_fallback_on(100));
        assert!(!external.take_fallback_on(100), "the third today is refused");
        assert!(!external.take_fallback_on(100), "and stays refused");
        assert!(external.take_fallback_on(101), "a new day starts again");
        external.set(Saved { fallback_per_day: 0, ..Saved::default() });
        assert!(!external.take_fallback_on(102));
    }

    #[test]
    fn the_fallback_fires_only_when_on_and_the_hunt_found_nothing() {
        use delune_core::api::HuntStatus;
        let on = ExternalSource { fallback: true, ..command("tool", &["{url}", "{output}"]) };
        let hunt: Hunt = serde_json::from_value(serde_json::json!({
            "id": "h", "artist": "A", "album": "B", "year": null, "cover": null, "tracks": [],
            "requested_by": "sam", "created_at": 0, "status": "watching", "min_quality": "lossless",
            "attempts": [], "options": [], "download_id": null, "playlist": null, "message": null,
            "last_searched": null, "deezer_id": 7
        }))
        .unwrap();
        assert!(fallback_wanted(&on, false, &hunt, true));
        let pick = Hunt { status: HuntStatus::NeedsPick, ..hunt.clone() };
        assert!(!fallback_wanted(&on, false, &pick, true), "copies someone may pick are left to them");
        assert!(fallback_wanted(&on, false, &pick, false), "but nobody can pick them");
        assert!(
            !fallback_wanted(&ExternalSource { fallback: false, ..on.clone() }, false, &hunt, false),
            "off by default"
        );
        assert!(!fallback_wanted(&ExternalSource { enabled: false, ..on.clone() }, false, &hunt, false));
        assert!(!fallback_wanted(&on, true, &hunt, false), "never in open mode");
        for status in [HuntStatus::Searching, HuntStatus::Downloading, HuntStatus::Review, HuntStatus::Done] {
            assert!(
                !fallback_wanted(&on, false, &Hunt { status, ..hunt.clone() }, false),
                "{status:?}: not when it found one"
            );
        }
        assert!(!fallback_wanted(&on, false, &Hunt { fallback_tried: true, ..hunt.clone() }, false), "once per hunt");
        assert!(!fallback_wanted(&on, false, &Hunt { download_id: Some("j".into()), ..hunt.clone() }, false));
        assert!(!fallback_wanted(&on, false, &Hunt { deezer_id: None, ..hunt }, false));
    }

    #[test]
    fn fetching_by_hand_needs_no_fallback_switch_but_the_same_limits() {
        use delune_core::api::HuntStatus;
        let set_up = command("tool", &["{url}", "{output}"]);
        let hunt: Hunt = serde_json::from_value(serde_json::json!({
            "id": "h", "artist": "A", "album": "B", "year": null, "cover": null, "tracks": [],
            "requested_by": "sam", "created_at": 0, "status": "needs-pick", "min_quality": "lossless",
            "attempts": [], "options": [], "download_id": null, "playlist": null, "message": null,
            "last_searched": null, "deezer_id": 7
        }))
        .unwrap();
        assert_eq!(fetch_refusal(&set_up, false, &hunt), None, "a pick list doesn't stop a fetch by hand");
        assert_eq!(fetch_refusal(&set_up, false, &Hunt { status: HuntStatus::Searching, ..hunt.clone() }), None);
        let code = |h: &Hunt, open: bool, s: &ExternalSource| fetch_refusal(s, open, h).map(|(_, code, _)| code);
        assert_eq!(code(&hunt, true, &set_up), Some("no-command"), "never in open mode");
        assert_eq!(code(&hunt, false, &ExternalSource { enabled: false, ..set_up.clone() }), Some("no-command"));
        // A fetch that missed may go again by hand; only the fallback is once per hunt.
        assert_eq!(code(&Hunt { fallback_tried: true, ..hunt.clone() }, false, &set_up), None);
        assert_eq!(code(&Hunt { download_id: Some("j".into()), ..hunt.clone() }, false, &set_up), Some("busy"));
        assert_eq!(code(&Hunt { status: HuntStatus::Review, ..hunt.clone() }, false, &set_up), Some("busy"));
        assert_eq!(
            code(&Hunt { status: HuntStatus::Searching, looking_up: true, ..hunt.clone() }, false, &set_up),
            Some("busy")
        );
        assert_eq!(code(&Hunt { deezer_id: None, ..hunt }, false, &set_up), Some("not-on-deezer"));
    }

    /// One song is handed over as the song's link, never its album's, and an album as
    /// the album's; the arguments say which it is.
    #[test]
    fn a_song_gets_the_songs_link_and_an_album_the_albums() {
        let settings = command("tool", &["--kind={kind}", "{url}", "{output}", "{deezer_url}", "{track}", "{isrcs}"]);
        let staging = Path::new("/staging/j1");
        let album = Metadata {
            artist: Some("Daft Punk".into()),
            album: Some("Discovery".into()),
            deezer_id: Some(302_127),
            track_count: Some(14),
            ..Metadata::default()
        };
        let link = album.deezer_url().unwrap();
        assert_eq!(link, "https://www.deezer.com/album/302127");
        assert_eq!(
            arguments_for(&settings, &link, staging, &album),
            ["--kind=album", link.as_str(), "/staging/j1", link.as_str(), "", ""]
        );

        let request = FetchRequest {
            url: String::new(),
            title: "One More Time".into(),
            artist: Some("Daft Punk".into()),
            deezer_track_id: Some(3_135_553),
            target_album: None,
        };
        let deezer = serde_json::json!({
            "id": 3_135_553, "title": "One More Time", "isrc": "GBDUW0000053",
            "artist": { "name": "Daft Punk" }, "album": { "id": 302_127, "title": "Discovery" }
        });
        let song = track_metadata_from(3_135_553, &request, Some(&deezer));
        assert!(song.is_track());
        assert_eq!((song.album.as_deref(), song.deezer_id), (Some("Discovery"), Some(302_127)));
        let link = song.deezer_url().unwrap();
        assert_eq!(link, "https://www.deezer.com/track/3135553", "the song's link, not its album's");
        assert_eq!(
            arguments_for(&settings, &link, staging, &song),
            ["--kind=track", link.as_str(), "/staging/j1", link.as_str(), "One More Time", "GBDUW0000053"]
        );
        assert_eq!(song.json()["kind"], "track");

        // Deezer didn't answer: still the song's link, with what the request said.
        let offline = track_metadata_from(3_135_553, &request, None);
        assert_eq!(offline.deezer_url().as_deref(), Some("https://www.deezer.com/track/3135553"));
        assert_eq!((offline.track.as_deref(), offline.artist.as_deref()), (Some("One More Time"), Some("Daft Punk")));
        assert!(offline.isrcs.is_empty() && offline.album.is_none());
    }

    /// A fetch that missed says what the downloader said, and "Not found" only when it
    /// said nothing.
    #[tokio::test]
    async fn a_missed_fetch_says_what_the_downloader_said() {
        let dir = scratch("missed");
        let said = ExternalSource {
            name: "tool".into(),
            ..command("sh", &["-c", "echo searching >&2; echo 'Track not found on any service' >&2; exit 1"])
        };
        let error = run(&said, "https://www.deezer.com/track/1", &dir, &Metadata::default()).await.unwrap_err();
        assert_eq!(error, "tool stopped (exit 1). Last line: Track not found on any service");
        assert_eq!(missed_line("tool", Some(&error), None), "tool: Track not found on any service");

        let ending = Ending { exit: Some("exit 0".into()), said: Some("No results".into()), track: false };
        let said = left_nothing("tool", &ending);
        assert_eq!(missed_line("tool", Some(&said), Some("No results")), "tool couldn't find this album.");
        let odd = Ending { said: Some("Rate limited".into()), ..ending };
        assert_eq!(missed_line("tool", Some(&left_nothing("tool", &odd)), Some("Rate limited")), "tool: Rate limited");

        let silent = Ending { exit: Some("exit 0".into()), said: None, track: false };
        assert_eq!(missed_line("tool", Some(&left_nothing("tool", &silent)), None), "tool didn't get anything.");
        // Jobs saved before still read the same.
        let old = "tool finished (exit 0) but left no files.";
        assert_eq!(missed_line("tool", Some(old), None), "Not found with tool");
        assert_eq!(missed_line("tool", Some(NO_MUSIC), None), "Not found with tool");
        assert_eq!(missed_line("tool", None, None), "Not found with tool");
        assert_eq!(missed_line("tool", Some("  "), None), "Not found with tool");
        assert_eq!(missed_line("tool", Some("tool stopped (exit 2)."), None), "tool stopped (exit 2).");
        assert_eq!(
            missed_line("tool", Some("tool isn't installed where delune can see it."), None),
            "tool isn't installed where delune can see it."
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// Timing, progress and summary lines are never the reason; the latest line that
    /// reads like an error is, with anything secret hidden.
    #[tokio::test]
    async fn the_reason_is_the_line_that_says_why() {
        let lines = |l: &[&str]| l.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
        let timing = lines(&["Elapsed time for this download loop: 5s"]);
        assert_eq!(telling_line(timing.iter()), None);
        let ending = Ending { exit: Some("exit 0".into()), said: telling_line(timing.iter()), track: true };
        let error = left_nothing("SpotiFLAC", &ending);
        assert_eq!(missed_line("SpotiFLAC", Some(&error), ending.said.as_deref()), "SpotiFLAC didn't get anything.");
        // Hunts saved with the timing line still read plainly.
        assert_eq!(
            missed_line("SpotiFLAC", Some(&error), Some("Elapsed time for this download loop: 5s")),
            "SpotiFLAC didn't get anything."
        );
        let old = "SpotiFLAC stopped (exit 1). Last line: Elapsed time for this download loop: 5s";
        assert_eq!(missed_line("SpotiFLAC", Some(old), None), "SpotiFLAC stopped (exit 1).");

        for noise in [
            "Elapsed time for this download loop: 5s",
            "42%",
            " 37.5% of 9.81MiB at 1.2MiB/s ETA 00:04",
            "Downloading 3/12",
            "Done",
            "Done.",
            "Finished",
            "Total: 0 failed",
            "Total time: 12.3s",
            "Errors: 0",
            "3.4 MB/s",
            "12",
            "3/12",
            "--------",
            "=====",
            "Searching Tidal",
            "HTTP/1.1 200 OK",
            "Traceback (most recent call last):",
        ] {
            assert!(!says_why(noise), "{noise}");
        }
        for error in [
            "Error: track not found",
            "Failed to download: HTTP 403",
            "HTTP/1.1 404",
            "Response 503 from the server",
            "Status code: 429",
            "Unable to log in",
            "Access denied",
            "Invalid URL",
            "Unsupported link",
            "Connection refused",
            "403 Forbidden",
            "requests.exceptions.HTTPError: 500 Server Error",
            "KeyError: 'id'",
            "Rate limited",
            "Downloading failed: no stream",
        ] {
            assert!(says_why(error), "{error}");
        }

        // An earlier real error wins over a later timing line.
        let tail =
            lines(&["Searching", "Error: no stream for this track", "Done", "Elapsed time for this download loop: 5s"]);
        assert_eq!(telling_line(tail.iter()).as_deref(), Some("Error: no stream for this track"));
        let dir = scratch("telling");
        let said = ExternalSource {
            name: "Getter".into(),
            ..command(
                "sh",
                &["-c", "echo 'Error: no stream for this track' >&2; echo 'Elapsed time for this download loop: 5s'"],
            )
        };
        let ending = run(&said, "https://www.deezer.com/track/1", &dir, &Metadata::default()).await.unwrap().unwrap();
        assert_eq!(ending.said.as_deref(), Some("Error: no stream for this track"));
        let error = left_nothing("Getter", &ending);
        assert_eq!(
            missed_line("Getter", Some(&error), ending.said.as_deref()),
            "Getter: Error: no stream for this track"
        );

        // Nothing secret reaches the apps.
        let leaky = lines(&[
            "Error 401 for https://api.example.com/v1/track/9?access_token=s3cretT0ken&sig=abc: Bearer eyJhbGciOi.payload token=hunter2 key: k3y9",
            "Elapsed time: 1s",
        ]);
        let shown = telling_line(leaky.iter()).unwrap();
        for secret in ["s3cretT0ken", "abc", "v1/track", "eyJhbGciOi", "hunter2", "k3y9"] {
            assert!(!shown.contains(secret), "{shown}");
        }
        assert!(shown.starts_with("Error 401 for https://api.example.com/…"), "{shown}");
        assert_eq!(redacted("Failed: ghp_0123456789abcdefABCDEF0123 rejected"), "Failed: <hidden> rejected");
        assert_eq!(redacted("Spotify token expired"), "Spotify token expired");
        let failed = run(
            &ExternalSource {
                name: "tool".into(),
                ..command("sh", &["-c", "echo 'denied: https://h.example.com/a?token=zz9'; exit 3"])
            },
            "https://x/y",
            &dir,
            &Metadata::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(failed, "tool stopped (exit 3). Last line: denied: https://h.example.com/…");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_fetch_that_got_nothing_counts_as_failed() {
        assert_eq!(status_of(3, &Ok(())), JobStatus::Ready);
        assert_eq!(status_of(0, &Ok(())), JobStatus::Failed);
        assert_eq!(status_of(3, &Err("stopped".into())), JobStatus::Failed);
    }

    #[test]
    fn webhooks_never_reach_metadata_or_link_local_addresses() {
        for bad in [
            "http://169.254.169.254/latest/meta-data/",
            "https://169.254.169.254/",
            "https://169.254.1.1/",
            "https://[fd00:ec2::254]/",
            "https://[fe80::1]/",
            "https://[::ffff:169.254.169.254]/",
            "https://[64:ff9b::a9fe:a9fe]/",
            "https://100.100.100.200/",
            "https://192.0.0.192/",
            "https://0.0.0.0/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "file:///etc/passwd",
            "https://user:pass@example.com/",
        ] {
            assert!(check_webhook_url(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn plain_http_only_goes_to_this_machine_or_the_local_network() {
        for good in [
            "https://hooks.example.com/delune",
            "http://127.0.0.1:8080/hook",
            "http://[::1]/hook",
            "http://192.168.1.20/hook",
            "http://10.0.0.5/hook",
            "http://100.101.102.103/hook",
            "http://[fd12:3456::1]/hook",
            "http://localhost:9000/hook",
        ] {
            assert!(check_webhook_url(good).is_ok(), "{good} should be allowed");
        }
        for bad in ["http://8.8.8.8/hook", "http://[2001:db8::1]/hook"] {
            assert!(check_webhook_url(bad).is_err(), "{bad} should need https");
        }
    }

    #[tokio::test]
    async fn host_names_are_checked_once_resolved() {
        // localhost resolves to loopback, which plain http may reach.
        assert!(client_for(&url::Url::parse("http://localhost:9/").unwrap()).await.is_ok());
        // An address is held to the rules however it's written.
        let err = client_for(&url::Url::parse("http://[::ffff:a9fe:a9fe]/").unwrap()).await.unwrap_err();
        assert!(err.contains("metadata"), "{err}");
    }

    fn sign(key: &[u8], body: &[u8]) -> String {
        format!("sha256={}", hex::encode(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), body).as_ref()))
    }

    #[test]
    fn callbacks_need_the_token_and_a_good_signature() {
        let external = Arc::new(External::default());
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"s3cret");
        let (mut answer, forget) = external.expect_callback("job1", "tok".into(), key);
        let body = b"status=ok";
        assert_eq!(external.answer("job1", "nope", Some(&sign(b"s3cret", body)), body), Err(Refusal::Stale));
        assert_eq!(external.answer("job2", "tok", Some(&sign(b"s3cret", body)), body), Err(Refusal::Stale));
        assert_eq!(external.answer("job1", "tok", Some(&sign(b"wrong", body)), body), Err(Refusal::BadSignature));
        assert_eq!(external.answer("job1", "tok", None, body), Err(Refusal::BadSignature));
        assert_eq!(external.answer("job1", "tok", Some("sha256=zz"), body), Err(Refusal::BadSignature));
        assert!(answer.try_recv().is_err(), "nothing refused got through");
        external.answer("job1", "tok", Some(&sign(b"s3cret", body)), body).unwrap();
        assert_eq!(answer.try_recv().unwrap(), Ok(()));
        // Single use: the same callback again is stale.
        assert_eq!(external.answer("job1", "tok", Some(&sign(b"s3cret", body)), body), Err(Refusal::Stale));
        drop(forget);

        // A fetch that ended takes its callback address with it.
        let (_answer, forget) = external.expect_callback("job3", "tok".into(), hmac::Key::new(hmac::HMAC_SHA256, b"k"));
        drop(forget);
        assert_eq!(external.answer("job3", "tok", Some(&sign(b"k", body)), body), Err(Refusal::Stale));
    }

    #[test]
    fn callback_bodies_are_read_strictly_and_only_once_genuine() {
        let external = Arc::new(External::default());
        let (mut answer, _forget) =
            external.expect_callback("job", "tok".into(), hmac::Key::new(hmac::HMAC_SHA256, b"k"));
        let long = format!("status=failed&error={}", "x".repeat(MAX_CALLBACK_ERROR + 1));
        for bad in [
            "status=ok&extra=1",
            "status=ok&status=failed",
            "status=failed&error=a&error=b",
            r#"{"status": "ok"}"#,
            "status=done",
            "status=OK",
            "status",
            "error=no+status",
            "status=ok&error=but+it+failed",
            "status=failed&error=%zz",
            "status=failed&error=%FF",
            "status=failed&error=raw space",
            "",
            long.as_str(),
            "x".repeat(MAX_CALLBACK_BODY + 1).as_str(),
        ] {
            // The token and signature come first: unsigned, it's refused as unsigned.
            assert_eq!(external.answer("job", "tok", None, bad.as_bytes()), Err(Refusal::BadSignature), "{bad}");
            let signed = sign(b"k", bad.as_bytes());
            assert_eq!(external.answer("job", "tok", Some(&signed), bad.as_bytes()), Err(Refusal::BadBody), "{bad}");
        }
        assert!(answer.try_recv().is_err(), "nothing refused got through");
        let failed = format!("status=failed&error={}", "%C3%A9".repeat(MAX_CALLBACK_ERROR));
        external.answer("job", "tok", Some(&sign(b"k", failed.as_bytes())), failed.as_bytes()).unwrap();
        assert_eq!(answer.try_recv().unwrap(), Err("é".repeat(MAX_CALLBACK_ERROR)));
        assert_eq!(parse_callback(b"status=failed&error=No+match%3A+B%26W"), Ok(Err("No match: B&W".to_owned())));
        assert_eq!(parse_callback(b"error=&status=failed"), Ok(Err("The downloader said it failed.".to_owned())));
        assert_eq!(parse_callback(b"status=ok\n"), Ok(Ok(())));
    }

    #[test]
    fn the_secret_is_sealed_and_never_shown() {
        let external = External::default();
        let sealed = external.seal("hunter2-secret").unwrap();
        assert!(!sealed.contains("hunter2"));
        external.set(Saved { secret: Some(sealed), ..Saved::default() });
        assert_eq!(external.secret().as_deref(), Some("hunter2-secret"));
        let shown = serde_json::to_string(&external.settings()).unwrap();
        assert!(shown.contains(r#""secret_set":true"#) && !shown.contains("hunter2"), "{shown}");
    }

    #[tokio::test]
    async fn the_test_button_finds_the_program_and_runs_the_check() {
        let mut settings = command("sh", &[]);
        let found = test_command(&settings).await;
        assert!(found.ok && found.line.ends_with("/sh"), "{found:?}");
        settings.check_arguments = vec!["-c".into(), "echo tool 1.2".into()];
        settings.name = "sh".into();
        assert_eq!(test_command(&settings).await, ExternalTest { ok: true, line: "tool 1.2".into() });
        let missing = test_command(&command("delune-not-a-program", &[])).await;
        assert!(!missing.ok && missing.line.contains("isn't installed"), "{missing:?}");
    }

    /// A song from Deezer with its ISRC and the Spotify link delune found.
    fn seven_tune() -> Metadata {
        Metadata {
            artist: Some("Esmeralda Road".into()),
            album: Some("7 Tune".into()),
            deezer_id: Some(1_070_417_542),
            isrcs: vec!["DEG932500444".into()],
            track_count: Some(1),
            track: Some("7 Tune".into()),
            deezer_track_id: Some(4_265_033_552),
            spotify_url: Some("https://open.spotify.com/track/sevenTune1".into()),
            upc: None,
        }
    }

    #[test]
    fn the_new_placeholders_say_what_spotify_needs() {
        let settings = command("tool", &["{spotify_url}", "{isrc}", "{title}", "{upc}", "{url}"]);
        let song = seven_tune();
        let link = song.deezer_url().unwrap();
        assert_eq!(
            arguments_for(&settings, &link, Path::new("/s"), &song),
            ["https://open.spotify.com/track/sevenTune1", "DEG932500444", "7 Tune", "", link.as_str()]
        );
        let album = Metadata {
            upc: Some("196874754092".into()),
            deezer_track_id: None,
            track: None,
            spotify_url: None,
            ..song.clone()
        };
        let link = album.deezer_url().unwrap();
        // An album has no one ISRC, and its title is the album's.
        assert_eq!(
            arguments_for(&settings, &link, Path::new("/s"), &album),
            ["", "", "7 Tune", "196874754092", link.as_str()]
        );
        assert_eq!(
            album.spotify_wanted(),
            crate::spotify_links::Wanted {
                track: false,
                code: Some("196874754092".into()),
                title: Some("7 Tune".into()),
                artist: Some("Esmeralda Road".into()),
            }
        );
        assert_eq!(song.spotify_wanted().code.as_deref(), Some("DEG932500444"));
        assert_eq!(song.json()["spotify_url"], "https://open.spotify.com/track/sevenTune1");
    }

    /// A fake SpotiFLAC: like the real one, it takes only Spotify links, says "No
    /// tracks found to download." and exits 0 for anything else.
    const ONLY_SPOTIFY: &str = r#"case "$1" in https://open.spotify.com/*) printf %s "$1" > "$2/got.flac";; *) echo 'Invalid URL: ERROR: url is not supported'; echo 'No tracks found to download.';; esac; printf '%s\n' "$1" >> "$2/../tried.txt""#;

    #[tokio::test]
    async fn an_empty_exit_0_moves_on_to_the_spotify_link() {
        let root = scratch("forms");
        let dir = root.join("job");
        let settings = ExternalSource {
            name: "Getter".into(),
            ..command("sh", &["-c", ONLY_SPOTIFY, "tool", "{url}", "{output}"])
        };
        let song = seven_tune();
        let deezer = song.deezer_url().unwrap();
        let ending = run(&settings, &deezer, &dir, &song).await.unwrap().unwrap();
        assert_eq!(ending.exit.as_deref(), Some("exit 0"));
        assert_eq!(std::fs::read_to_string(dir.join("got.flac")).unwrap(), "https://open.spotify.com/track/sevenTune1");
        let tried = std::fs::read_to_string(root.join("tried.txt")).unwrap();
        assert_eq!(tried.lines().collect::<Vec<_>>(), [deezer.as_str(), "https://open.spotify.com/track/sevenTune1"]);

        // No Spotify link: one try, and it says plainly that it found nothing.
        let _ = std::fs::remove_dir_all(&root);
        let unknown = Metadata { spotify_url: None, ..song.clone() };
        let ending = run(&settings, &deezer, &dir, &unknown).await.unwrap().unwrap();
        assert_eq!(ending.said.as_deref(), Some("No tracks found to download."));
        assert_eq!(left_nothing("Getter", &ending), "Getter couldn't find this song.");
        assert_eq!(std::fs::read_to_string(root.join("tried.txt")).unwrap().lines().count(), 1);

        // A downloader that got something with the first link isn't run again.
        let _ = std::fs::remove_dir_all(&root);
        let any =
            command("sh", &["-c", r#"touch "$2/a.flac"; echo "$1" >> "$2/../tried.txt""#, "tool", "{url}", "{output}"]);
        run(&any, &deezer, &dir, &song).await.unwrap();
        assert_eq!(std::fs::read_to_string(root.join("tried.txt")).unwrap().lines().count(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn spotiflac_gets_only_the_spotify_link() {
        let root = scratch("spotiflac");
        let dir = root.join("job");
        let settings = ExternalSource {
            name: "SpotiFLAC".into(),
            ..command("sh", &["-c", ONLY_SPOTIFY, "tool", "{url}", "{output}"])
        };
        assert!(takes_only_spotify(&settings));
        assert!(takes_only_spotify(&command("/opt/venv/bin/spotiflac", &[])));
        assert!(!takes_only_spotify(&command("yt-dlp", &[])));
        let song = seven_tune();
        let deezer = song.deezer_url().unwrap();
        run(&settings, &deezer, &dir, &song).await.unwrap();
        let tried = std::fs::read_to_string(root.join("tried.txt")).unwrap();
        assert_eq!(tried.lines().collect::<Vec<_>>(), ["https://open.spotify.com/track/sevenTune1"]);

        // Without one it isn't run at all, and says why once.
        let unknown = Metadata { spotify_url: None, ..song };
        let no_keys = run_trying(&settings, &deezer, &dir, &unknown, false).await.unwrap_err();
        assert_eq!(no_keys, "SpotiFLAC needs a Spotify link, and delune has no Spotify keys to find one.");
        let missing = run_trying(&settings, &deezer, &dir, &unknown, true).await.unwrap_err();
        assert_eq!(missing, "SpotiFLAC needs a Spotify link, and this song isn't on Spotify.");
        // A pasted Spotify link goes as it is.
        let pasted = "https://open.spotify.com/album/abc";
        assert_eq!(links_to_try(&settings, pasted, &Metadata::default(), false).unwrap(), [pasted]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_hostile_title_stays_one_argument_in_every_placeholder() {
        let dir = scratch("hostile");
        let settings = command(
            "sh",
            &[
                "-c",
                r#"for a in "$@"; do printf '%s\n' "$a"; done > "$0"/args.txt"#,
                "{output}",
                "{title}",
                "--t={track}",
                "{spotify_url}",
                "{isrc}",
            ],
        );
        let evil = "x\"; touch /tmp/delune-injected-title; echo \"$(id) `id` {output} {url}\n--evil";
        let meta = Metadata {
            track: Some(evil.into()),
            artist: Some("$(touch /tmp/delune-injected-title)".into()),
            spotify_url: Some("https://open.spotify.com/track/a;touch /tmp/delune-injected-title".into()),
            ..seven_tune()
        };
        let link = meta.deezer_url().unwrap();
        run(&settings, &link, &dir, &meta).await.unwrap();
        let got = std::fs::read_to_string(dir.join("args.txt")).unwrap();
        let expected = format!(
            "{evil}\n--t={evil}\nhttps://open.spotify.com/track/a;touch /tmp/delune-injected-title\nDEG932500444\n"
        );
        assert_eq!(got, expected);
        assert!(!Path::new("/tmp/delune-injected-title").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
