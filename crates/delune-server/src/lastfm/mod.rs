//! Last.fm scrobbling: each person links their own Last.fm account once, and what
//! they play in Navidrome is scrobbled there.
//!
//! Off, and hidden in the apps, unless the server has a Last.fm API account:
//! - `DELUNE_LASTFM_KEY` and `DELUNE_LASTFM_SECRET`, or
//! - `DELUNE_LASTFM_KEY_FILE` and `DELUNE_LASTFM_SECRET_FILE`: files holding them.
//!
//! Linking is Last.fm's token flow. `connect` asks Last.fm for a token
//! (`auth.getToken`) and keeps it with a random state, bound to whoever asked. They
//! approve delune on last.fm, then their app calls `finish` with the state: delune
//! checks it's theirs and still fresh, swaps the token for a session key
//! (`auth.getSession`) and forgets the state. The session key is sealed with
//! AES-256-GCM (the username as associated data, so one person's can't be passed off
//! as another's) under a key in `<data dir>/lastfm.secret`. It never reaches a log,
//! a `Debug` output or a response.
//!
//! Plays come from Navidrome's now-playing list, read every [`POLL`]. A new song is
//! sent as now playing (`track.updateNowPlaying`), then scrobbled (`track.scrobble`)
//! once it has played for half its length or 4 minutes, whichever comes first, if
//! it's longer than 30 seconds.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use md5::{Digest as _, Md5};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::library_health::error;
use crate::navidrome_keys::{load_secret_file, random_bytes};
use crate::store::Database;

const STORE_KEY: &str = "lastfm";
const SECRET_FILE: &str = "lastfm.secret";
const API: &str = "https://ws.audioscrobbler.com/2.0/";
const AUTH_PAGE: &str = "https://www.last.fm/api/auth/";
/// How long someone has to approve delune on last.fm. Last.fm's tokens last an hour.
const PENDING_FOR: u64 = 10 * 60;
/// How often Navidrome's now-playing list is read.
pub const POLL: Duration = Duration::from_secs(15);
/// A song heard again within this of when it was first heard to start is the same play.
/// Navidrome counts in whole minutes.
const SAME_PLAY: u64 = 61;

/// `GET /api/v1/session/lastfm`: whether this server scrobbles to Last.fm, and the
/// account yours go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LastfmAccount {
    /// False when the server has no Last.fm API key: the apps hide Last.fm.
    pub enabled: bool,
    pub username: Option<String>,
}

/// `POST /api/v1/session/lastfm/connect`: open `url`, approve delune there, then send
/// `state` to `POST /api/v1/session/lastfm/finish`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LastfmConnect {
    pub url: String,
    pub state: String,
}

/// `POST /api/v1/session/lastfm/finish`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LastfmFinish {
    pub state: String,
}

impl std::fmt::Debug for LastfmConnect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LastfmConnect").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for LastfmFinish {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LastfmFinish").finish_non_exhaustive()
    }
}

/// An API request's signature, per Last.fm: every parameter but `format` and
/// `callback`, sorted by name, each name then value, then the secret; md5, in hex.
#[must_use]
pub fn sign(params: &[(&str, &str)], secret: &str) -> String {
    let mut sorted: Vec<&(&str, &str)> =
        params.iter().filter(|(name, _)| *name != "format" && *name != "callback").collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = Md5::new();
    for (name, value) in sorted {
        hasher.update(name.as_bytes());
        hasher.update(value.as_bytes());
    }
    hasher.update(secret.as_bytes());
    hasher.finalize().iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Whether a play counts as a scrobble, per Last.fm: the song is longer than 30
/// seconds and has played for half its length or 4 minutes, whichever comes first.
/// A song of unknown length never counts.
#[must_use]
pub fn counts(duration: Option<u64>, played: u64) -> bool {
    duration.is_some_and(|length| length > 30 && (played.saturating_mul(2) >= length || played >= 240))
}

/// Why a Last.fm call didn't work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Last.fm's error code: 9 is a revoked session, 14 a token not yet approved.
    Api(u64),
    Unreachable,
}

/// Last.fm's API, with the server's key and secret. Neither is ever printed.
pub struct Api {
    base: String,
    key: String,
    secret: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("base", &self.base).finish_non_exhaustive()
    }
}

/// `name`, or the contents of the file `name_FILE` names, trimmed.
fn from_env(name: &str) -> Option<String> {
    let value = std::env::var(name).ok().or_else(|| {
        let path = std::env::var(format!("{name}_FILE")).ok()?;
        let read = std::fs::read_to_string(&path);
        if read.is_err() {
            tracing::warn!(%path, "couldn't read {name}_FILE; Last.fm is off");
        }
        read.ok()
    })?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

impl Api {
    #[must_use]
    pub fn new(base: &str, key: &str, secret: &str) -> Self {
        Self {
            base: base.to_owned(),
            key: key.to_owned(),
            secret: secret.to_owned(),
            http: crate::music::http_client(),
        }
    }

    /// From `DELUNE_LASTFM_KEY` and `DELUNE_LASTFM_SECRET`, or their `_FILE` forms.
    fn from_env() -> Option<Self> {
        let key = from_env("DELUNE_LASTFM_KEY");
        let secret = from_env("DELUNE_LASTFM_SECRET");
        let (key, secret) = match (key, secret) {
            (Some(key), Some(secret)) => (key, secret),
            (None, None) => return None,
            _ => {
                tracing::warn!("Last.fm needs both DELUNE_LASTFM_KEY and DELUNE_LASTFM_SECRET; it's off");
                return None;
            }
        };
        let plausible = |s: &str| s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric());
        if !plausible(&key) || !plausible(&secret) {
            tracing::warn!("the Last.fm key or secret doesn't look like one; Last.fm is off");
            return None;
        }
        Some(Self::new(API, &key, &secret))
    }

    /// Call `method`, signed. Writes go in a form body, so a session key is never in
    /// an address.
    async fn call(&self, method: &str, params: &[(&str, &str)], write: bool) -> Result<Value, Failure> {
        let mut all: Vec<(&str, &str)> = params.to_vec();
        all.push(("method", method));
        all.push(("api_key", &self.key));
        let signature = sign(&all, &self.secret);
        all.push(("api_sig", &signature));
        all.push(("format", "json"));
        let request = if write {
            let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(&all).finish();
            self.http.post(&self.base).header("content-type", "application/x-www-form-urlencoded").body(body)
        } else {
            self.http.get(&self.base).query(&all)
        };
        let response = request.send().await.map_err(|_| Failure::Unreachable)?;
        let status = response.status();
        let body: Value = response.json().await.map_err(|_| Failure::Unreachable)?;
        if let Some(code) = body.get("error").and_then(Value::as_u64) {
            return Err(Failure::Api(code));
        }
        if !status.is_success() {
            return Err(Failure::Unreachable);
        }
        Ok(body)
    }

    async fn token(&self) -> Result<String, Failure> {
        let body = self.call("auth.getToken", &[], false).await?;
        body.get("token").and_then(Value::as_str).map(str::to_owned).ok_or(Failure::Unreachable)
    }

    /// The account name and session key for an approved `token`.
    async fn session(&self, token: &str) -> Result<(String, String), Failure> {
        let body = self.call("auth.getSession", &[("token", token)], false).await?;
        let session = body.get("session").ok_or(Failure::Unreachable)?;
        let field = |name: &str| session.get(name).and_then(Value::as_str).map(str::to_owned);
        field("name").zip(field("key")).ok_or(Failure::Unreachable)
    }

    fn auth_url(&self, token: &str) -> String {
        url::Url::parse_with_params(AUTH_PAGE, [("api_key", self.key.as_str()), ("token", token)])
            .map(String::from)
            .unwrap_or_default()
    }

    async fn send(&self, session: &str, send: &Tell) -> Result<(), Failure> {
        let (method, track, at) = match send {
            Tell::NowPlaying(track) => ("track.updateNowPlaying", track, None),
            Tell::Scrobble(track, at) => ("track.scrobble", track, Some(at.to_string())),
        };
        let duration = track.duration.map(|d| d.to_string());
        let mut params = vec![("artist", track.artist.as_str()), ("track", track.title.as_str()), ("sk", session)];
        if let Some(album) = &track.album {
            params.push(("album", album));
        }
        if let Some(duration) = &duration {
            params.push(("duration", duration));
        }
        if let Some(at) = &at {
            params.push(("timestamp", at));
        }
        self.call(method, &params, true).await.map(|_| ())
    }
}

/// Someone's linked account: its name, and the session key, sealed.
#[derive(Clone, Serialize, Deserialize)]
struct Link {
    name: String,
    key: String,
}

/// A `connect` waiting for its `finish`.
struct Pending {
    username: String,
    token: String,
    /// Unix seconds.
    made: u64,
    /// When Last.fm was last asked about it.
    asked: Option<std::time::Instant>,
}

/// A song as Last.fm wants it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<u64>,
}

/// One look at what someone is playing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// Navidrome's id for the song.
    pub song: String,
    pub track: Track,
    /// When it started, Unix seconds, as near as Navidrome's whole minutes tell.
    pub started: u64,
}

/// What to tell Last.fm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tell {
    NowPlaying(Track),
    /// The song, and when it started.
    Scrobble(Track, u64),
}

/// The play someone is in the middle of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    song: String,
    started: u64,
    scrobbled: bool,
}

/// Move someone's play on, given what they're playing `now`, and say what to tell
/// Last.fm. A new play is sent as now playing; it's scrobbled once, when it counts.
pub fn step(playing: &mut Option<Playing>, heard: Option<Heard>, now: u64) -> Vec<Tell> {
    let Some(heard) = heard else {
        *playing = None;
        return Vec::new();
    };
    let mut sends = Vec::new();
    let current = match playing {
        Some(p) if p.song == heard.song && heard.started < p.started + SAME_PLAY => {
            // Navidrome rounds down to minutes, so the earliest start heard is nearest.
            p.started = p.started.min(heard.started);
            p
        }
        _ => {
            sends.push(Tell::NowPlaying(heard.track.clone()));
            playing.insert(Playing { song: heard.song, started: heard.started, scrobbled: false })
        }
    };
    if !current.scrobbled && counts(heard.track.duration, now.saturating_sub(current.started)) {
        current.scrobbled = true;
        sends.push(Tell::Scrobble(heard.track, current.started));
    }
    sends
}

/// What Navidrome says someone is playing, if it's enough to scrobble.
fn heard(entry: &delune_navidrome::NowPlaying, now: u64) -> Option<Heard> {
    let artist = entry.song.artist.as_deref().map(str::trim).filter(|a| !a.is_empty())?;
    let title = entry.song.title.trim();
    if title.is_empty() {
        return None;
    }
    Some(Heard {
        song: entry.song.id.clone(),
        track: Track {
            artist: artist.to_owned(),
            title: title.to_owned(),
            album: entry.song.album.as_deref().map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned),
            duration: entry.song.duration.map(u64::from),
        },
        started: now.saturating_sub(entry.minutes_ago.saturating_mul(60)),
    })
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everyone's Last.fm links, and the scrobbler's state.
pub struct Lastfm {
    api: Option<Api>,
    store: Option<Arc<Database>>,
    cipher: LessSafeKey,
    links: Mutex<BTreeMap<String, Link>>,
    pending: Mutex<HashMap<String, Pending>>,
    playing: Mutex<HashMap<String, Playing>>,
    /// The least time between asking Last.fm about one `connect`.
    ask_every: Duration,
}

impl std::fmt::Debug for Lastfm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lastfm").field("api", &self.api).finish_non_exhaustive()
    }
}

impl Default for Lastfm {
    fn default() -> Self {
        Self::with(None, &random_bytes::<32>(), None)
    }
}

impl Lastfm {
    /// Links saved in `db`, sealed with the secret in `data_dir`; on when the server
    /// has a Last.fm key.
    #[must_use]
    pub fn open(db: &Arc<Database>, data_dir: &Path) -> Self {
        let Some(api) = Api::from_env() else { return Self::default() };
        let Some(secret) = load_secret_file(data_dir, SECRET_FILE) else {
            tracing::warn!("couldn't keep a secret for Last.fm links; Last.fm is off");
            return Self::default();
        };
        tracing::info!("Last.fm scrobbling is on");
        Self::with(Some(db.clone()), &secret, Some(api))
    }

    /// With this store, sealing secret and API (none: Last.fm is off).
    #[must_use]
    pub(crate) fn with(store: Option<Arc<Database>>, secret: &[u8; 32], api: Option<Api>) -> Self {
        let links = store.as_ref().and_then(|db| db.load(STORE_KEY)).unwrap_or_default();
        let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, secret).expect("32 bytes is an AES-256 key"));
        Self {
            api,
            store,
            cipher,
            links: Mutex::new(links),
            pending: Mutex::default(),
            playing: Mutex::default(),
            ask_every: Duration::from_secs(2),
        }
    }

    /// Ask Last.fm about a `connect` as often as this (tests).
    #[must_use]
    pub fn asking_every(mut self, every: Duration) -> Self {
        self.ask_every = every;
        self
    }

    /// Whether Last.fm takes the server's key, for the services page: asks for a sign-in
    /// token, which changes nothing.
    pub(crate) async fn check(&self) -> Result<(), String> {
        let Some(api) = &self.api else { return Err("Not set up".into()) };
        match api.token().await {
            Ok(_) => Ok(()),
            Err(Failure::Api(10 | 26)) => Err("Last.fm refused the server's key".into()),
            Err(Failure::Api(code)) => Err(format!("Last.fm said no (error {code})")),
            Err(Failure::Unreachable) => Err("Last.fm didn't answer".into()),
        }
    }

    /// Whether the server scrobbles to Last.fm at all.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.api.is_some()
    }

    fn seal(&self, username: &str, key: &str) -> Option<String> {
        let nonce = random_bytes::<NONCE_LEN>();
        let mut data = key.as_bytes().to_vec();
        self.cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(username.as_bytes()), &mut data)
            .ok()?;
        let mut out = nonce.to_vec();
        out.extend(data);
        Some(STANDARD.encode(out))
    }

    fn unseal(&self, username: &str, sealed: &str) -> Option<String> {
        let bytes = STANDARD.decode(sealed).ok()?;
        let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut data = data.to_vec();
        let plain = self.cipher.open_in_place(nonce, Aad::from(username.as_bytes()), &mut data).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }

    fn save(&self, links: &BTreeMap<String, Link>) {
        if let Some(db) = &self.store {
            db.save(STORE_KEY, links);
        }
    }

    /// The Last.fm account `username` linked, if any.
    #[must_use]
    pub fn linked(&self, username: &str) -> Option<String> {
        lock(&self.links).get(username).map(|l| l.name.clone())
    }

    /// `username`'s session key, if delune holds one that still opens.
    fn key(&self, username: &str) -> Option<String> {
        let sealed = lock(&self.links).get(username).map(|l| l.key.clone())?;
        self.unseal(username, &sealed)
    }

    fn set(&self, username: &str, name: &str, key: &str) -> bool {
        let Some(sealed) = self.seal(username, key) else { return false };
        let mut links = lock(&self.links);
        links.insert(username.to_owned(), Link { name: name.to_owned(), key: sealed });
        self.save(&links);
        true
    }

    /// Forget `username`'s link, and any `connect` of theirs.
    pub fn forget(&self, username: &str) {
        lock(&self.pending).retain(|_, p| p.username != username);
        lock(&self.playing).remove(username);
        let mut links = lock(&self.links);
        if links.remove(username).is_some() {
            self.save(&links);
        }
    }

    /// Everyone with a link.
    fn people(&self) -> Vec<String> {
        lock(&self.links).keys().cloned().collect()
    }

    /// Keep a `connect` for `username`, replacing any earlier one of theirs. Returns
    /// its state.
    fn pend(&self, username: &str, token: String) -> String {
        let state = hex::encode(random_bytes::<32>());
        let now = now();
        let mut pending = lock(&self.pending);
        pending.retain(|_, p| p.username != username && now < p.made + PENDING_FOR);
        pending.insert(state.clone(), Pending { username: username.to_owned(), token, made: now, asked: None });
        state
    }

    /// The token to ask Last.fm about for `username`'s `state`: `Err(true)` to wait a
    /// moment, `Err(false)` when it isn't theirs or has expired.
    fn turn(&self, username: &str, state: &str) -> Result<String, bool> {
        let now_secs = now();
        let mut pending = lock(&self.pending);
        pending.retain(|_, p| now_secs < p.made + PENDING_FOR);
        let Some(p) = pending.get_mut(state).filter(|p| p.username == username) else { return Err(false) };
        let at = std::time::Instant::now();
        if p.asked.is_some_and(|asked| at.duration_since(asked) < self.ask_every) {
            return Err(true);
        }
        p.asked = Some(at);
        Ok(p.token.clone())
    }

    fn done(&self, state: &str) {
        lock(&self.pending).remove(state);
    }

    fn account(&self, username: &str) -> LastfmAccount {
        LastfmAccount { enabled: self.enabled(), username: self.enabled().then(|| self.linked(username)).flatten() }
    }

    /// What's stored, for tests checking no session key is readable in it.
    #[cfg(test)]
    pub(crate) fn stored_json(&self) -> String {
        serde_json::to_string(&*lock(&self.links)).unwrap_or_default()
    }

    /// Put `from`'s sealed link under `to` (tests: a sealed key can't change hands).
    #[cfg(test)]
    pub(crate) fn move_link_for_tests(&self, from: &str, to: &str) {
        let mut links = lock(&self.links);
        if let Some(link) = links.remove(from) {
            links.insert(to.to_owned(), link);
        }
    }

    #[cfg(test)]
    pub(crate) fn key_for_tests(&self, username: &str) -> Option<String> {
        self.key(username)
    }
}

/// Forget `username`'s link, when they're removed.
pub fn forget(app: &AppState, username: &str) {
    app.lastfm.forget(username);
}

fn off() -> Response {
    error(StatusCode::NOT_FOUND, "off", "This server doesn't scrobble to Last.fm.")
}

fn unreachable() -> Response {
    error(StatusCode::BAD_GATEWAY, "unreachable", "Couldn't reach Last.fm. Try again in a bit.")
}

/// `GET /api/v1/session/lastfm`: your linked Last.fm account.
#[utoipa::path(
    get,
    operation_id = "lastfm_account",
    path = "/api/v1/session/lastfm",
    tag = "session",
    responses((status = 200, description = "Your link", body = LastfmAccount)),
)]
pub async fn account(State(app): State<AppState>, user: CurrentUser) -> Json<LastfmAccount> {
    Json(app.lastfm.account(&user.username))
}

/// `POST /api/v1/session/lastfm/connect`: start linking your Last.fm account.
#[utoipa::path(
    post,
    operation_id = "lastfm_connect",
    path = "/api/v1/session/lastfm/connect",
    tag = "session",
    responses(
        (status = 200, description = "Open the address, then finish", body = LastfmConnect),
        (status = 404, description = "This server doesn't scrobble to Last.fm", body = delune_core::api::ApiError),
        (status = 502, description = "Last.fm couldn't be asked", body = delune_core::api::ApiError),
    ),
)]
pub async fn connect(State(app): State<AppState>, user: CurrentUser) -> Response {
    let Some(api) = &app.lastfm.api else { return off() };
    match api.token().await {
        Ok(token) => {
            let url = api.auth_url(&token);
            let state = app.lastfm.pend(&user.username, token);
            Json(LastfmConnect { url, state }).into_response()
        }
        Err(_) => unreachable(),
    }
}

/// `POST /api/v1/session/lastfm/finish`: once you've approved delune on last.fm.
/// 202 while Last.fm is still waiting for you.
#[utoipa::path(
    post,
    operation_id = "lastfm_finish",
    path = "/api/v1/session/lastfm/finish",
    tag = "session",
    request_body = LastfmFinish,
    responses(
        (status = 200, description = "Linked", body = LastfmAccount),
        (status = 202, description = "Not approved on last.fm yet", body = LastfmAccount),
        (status = 400, description = "Not your sign-in, or it expired", body = delune_core::api::ApiError),
        (status = 404, description = "This server doesn't scrobble to Last.fm", body = delune_core::api::ApiError),
        (status = 410, description = "Last.fm let the sign-in lapse", body = delune_core::api::ApiError),
        (status = 502, description = "Last.fm couldn't be asked", body = delune_core::api::ApiError),
    ),
)]
pub async fn finish(State(app): State<AppState>, user: CurrentUser, Json(body): Json<LastfmFinish>) -> Response {
    let Some(api) = &app.lastfm.api else { return off() };
    let state = body.state.trim();
    let waiting = || (StatusCode::ACCEPTED, Json(app.lastfm.account(&user.username))).into_response();
    let token = match app.lastfm.turn(&user.username, state) {
        Ok(token) => token,
        Err(true) => return waiting(),
        Err(false) => {
            return error(StatusCode::BAD_REQUEST, "bad-state", "That Last.fm sign-in has expired. Connect again.");
        }
    };
    match api.session(&token).await {
        Ok((name, key)) => {
            app.lastfm.done(state);
            if !app.lastfm.set(&user.username, &name, &key) {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "not-saved", "Couldn't keep the Last.fm link.");
            }
            lock(&app.lastfm.playing).remove(&user.username);
            tracing::info!(username = %user.username, "linked a Last.fm account");
            Json(app.lastfm.account(&user.username)).into_response()
        }
        Err(Failure::Api(14)) => waiting(),
        Err(Failure::Api(_)) => {
            app.lastfm.done(state);
            error(StatusCode::GONE, "expired", "That Last.fm sign-in has expired. Connect again.")
        }
        Err(Failure::Unreachable) => unreachable(),
    }
}

/// `DELETE /api/v1/session/lastfm`: unlink yours.
#[utoipa::path(
    delete,
    operation_id = "lastfm_unlink",
    path = "/api/v1/session/lastfm",
    tag = "session",
    responses((status = 200, description = "Unlinked", body = LastfmAccount)),
)]
pub async fn unlink(State(app): State<AppState>, user: CurrentUser) -> Json<LastfmAccount> {
    app.lastfm.forget(&user.username);
    Json(app.lastfm.account(&user.username))
}

/// Read what everyone with a link is playing, and tell Last.fm.
pub async fn tick(app: &AppState) {
    let (Some(api), Some(navidrome)) = (&app.lastfm.api, &app.navidrome) else { return };
    let people = app.lastfm.people();
    if people.is_empty() {
        return;
    }
    let entries = match navidrome.now_playing().await {
        Ok(entries) => entries,
        Err(error) => {
            tracing::debug!(%error, "couldn't read what's playing for Last.fm");
            return;
        }
    };
    let now = now();
    for username in people {
        let heard = entries
            .iter()
            .filter(|e| e.username.eq_ignore_ascii_case(&username))
            .min_by_key(|e| e.minutes_ago)
            .and_then(|e| heard(e, now));
        let sends = {
            let mut playing = lock(&app.lastfm.playing);
            let mut current = playing.remove(&username);
            let sends = step(&mut current, heard, now);
            if let Some(current) = current {
                playing.insert(username.clone(), current);
            }
            sends
        };
        if sends.is_empty() {
            continue;
        }
        let Some(key) = app.lastfm.key(&username) else { continue };
        for send in &sends {
            match api.send(&key, send).await {
                Ok(()) => {}
                Err(Failure::Api(9)) => {
                    tracing::info!(%username, "Last.fm no longer accepts their link; unlinked");
                    app.lastfm.forget(&username);
                    break;
                }
                Err(failure) => tracing::debug!(%username, ?failure, "Last.fm didn't take a play"),
            }
        }
    }
}

/// Start scrobbling. Call once at startup.
pub fn start(app: &AppState) {
    if !app.lastfm.enabled() || app.navidrome.is_none() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(POLL);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            tick(&app).await;
        }
    });
}

#[cfg(test)]
mod tests;
