//! Where Explore's facts come from: someone's plays, similar artists from
//! ListenBrainz and Deezer, artist ids from MusicBrainz, and albums from Deezer.
//!
//! Every outside service gets its own client and pace (MusicBrainz and ListenBrainz
//! once a second, ListenBrainz also by its rate-limit headers; Deezer shares delune's
//! Deezer pace), sends a User-Agent naming delune and nothing about the person, and
//! answers are kept for a week in the database.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use delune_core::api::{ExploreReason, HuntTrack};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::rank::{AlbumOption, PlayedAlbum, Similar, by_rank, normalise};
use crate::AppState;
use crate::artwork::{names_match, normalize};

/// How long an outside answer is kept.
pub const KEEP_FOR: u64 = 7 * 24 * 60 * 60;
/// Similar artists asked of ListenBrainz per seed artist.
const LISTENBRAINZ_SIMILAR: &str =
    "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";
const USER_AGENT: &str = concat!("delune/", env!("CARGO_PKG_VERSION"), " ( https://github.com/PndaMan/delune )");

/// A list of plays: `Ok(None)` when this source can't see that person's plays.
pub type Plays<'a> = Pin<Box<dyn Future<Output = Result<Option<Vec<PlayedAlbum>>, String>> + Send + 'a>>;

/// Where someone's play counts come from. Subsonic only tells the signed-in user
/// their own, and delune keeps nobody's password, so which people a source can
/// serve depends on how it signs in.
pub trait PlaySource: Send + Sync + fmt::Debug {
    /// Whether this source can see `username`'s plays.
    fn serves(&self, username: &str) -> bool;
    /// Whether `username` signing in again would let this source see their plays.
    fn sign_in_helps(&self, _username: &str) -> bool {
        false
    }
    /// Why `username`'s Explore has to be built from the library.
    fn reason(&self, username: &str) -> ExploreReason {
        if self.serves(username) { ExploreReason::NoPlaysYet } else { ExploreReason::NoKey }
    }
    /// The last try at making `username` a key, or reading with it.
    fn attempt(&self, _username: &str) -> Option<crate::navidrome_keys::Attempt> {
        None
    }
    /// Everyone this source can see plays for, for the nightly rebuild.
    fn people(&self) -> Vec<String>;
    /// A Navidrome client signed in as `username`, for what only they may ask (such as
    /// songs like theirs). Its `Debug` hides the key.
    fn client_for(&self, _username: &str) -> Option<delune_navidrome::Client> {
        None
    }
    /// `username`'s played, starred and rated albums.
    fn albums_for<'a>(&'a self, username: &'a str) -> Plays<'a>;
}

/// The Navidrome account in delune's config: its own plays, and nobody else's.
#[derive(Debug, Clone)]
pub struct NavidromeAccount {
    pub client: delune_navidrome::Client,
    pub username: String,
}

/// Albums asked for per `getAlbumList2` page, and pages per list.
const PAGE: u32 = 500;
const PAGES: u32 = 2;

fn seconds(stamp: Option<&str>) -> Option<u64> {
    stamp?.parse::<jiff::Timestamp>().ok().and_then(|t| u64::try_from(t.as_second()).ok())
}

impl PlaySource for NavidromeAccount {
    fn serves(&self, username: &str) -> bool {
        self.username.eq_ignore_ascii_case(username)
    }

    fn reason(&self, username: &str) -> ExploreReason {
        if self.serves(username) { ExploreReason::OwnAccountNoPlays } else { ExploreReason::NoKey }
    }

    fn people(&self) -> Vec<String> {
        vec![self.username.clone()]
    }

    fn client_for(&self, username: &str) -> Option<delune_navidrome::Client> {
        self.serves(username).then(|| self.client.clone())
    }

    fn albums_for<'a>(&'a self, username: &'a str) -> Plays<'a> {
        Box::pin(async move {
            if !self.serves(username) {
                return Ok(None);
            }
            played(&self.client).await.map(Some).map_err(|e| e.to_string())
        })
    }
}

/// Everyone's plays: delune's own Navidrome account by its password, and anyone else
/// by the Navidrome API key delune made them when they signed in.
#[derive(Debug, Clone)]
pub struct NavidromePlays {
    pub url: String,
    pub keys: std::sync::Arc<crate::navidrome_keys::NavidromeKeys>,
    pub account: Option<NavidromeAccount>,
}

impl PlaySource for NavidromePlays {
    fn serves(&self, username: &str) -> bool {
        self.account.as_ref().is_some_and(|a| a.serves(username)) || self.keys.has(username)
    }

    fn sign_in_helps(&self, username: &str) -> bool {
        !self.serves(username) && self.keys.support() != crate::navidrome_keys::Support::No
    }

    fn attempt(&self, username: &str) -> Option<crate::navidrome_keys::Attempt> {
        self.keys.attempt(username)
    }

    fn reason(&self, username: &str) -> ExploreReason {
        if let Some(account) = self.account.as_ref().filter(|a| a.serves(username)) {
            return account.reason(username);
        }
        if self.keys.has(username) {
            return ExploreReason::NoPlaysYet;
        }
        if let Some(failure) = self.keys.failure(username) {
            return failure;
        }
        if self.keys.support() == crate::navidrome_keys::Support::No {
            ExploreReason::NavidromeTooOld
        } else {
            ExploreReason::NoKey
        }
    }

    fn people(&self) -> Vec<String> {
        let mut people = self.keys.people();
        if let Some(account) = &self.account
            && !people.iter().any(|p| account.serves(p))
        {
            people.push(account.username.clone());
        }
        people
    }

    fn client_for(&self, username: &str) -> Option<delune_navidrome::Client> {
        if let Some(account) = self.account.as_ref().filter(|a| a.serves(username)) {
            return account.client_for(username);
        }
        let key = self.keys.key(username)?;
        delune_navidrome::Client::with_api_key(&self.url, username, &key).ok()
    }

    fn albums_for<'a>(&'a self, username: &'a str) -> Plays<'a> {
        Box::pin(async move {
            if let Some(account) = self.account.as_ref().filter(|a| a.serves(username)) {
                return account.albums_for(username).await;
            }
            let Some(key) = self.keys.key(username) else { return Ok(None) };
            let client =
                delune_navidrome::Client::with_api_key(&self.url, username, &key).map_err(|e| e.to_string())?;
            match played(&client).await {
                Ok(albums) => Ok(Some(albums)),
                // Revoked in Navidrome: forget it, and they're asked to sign in again.
                Err(e) if e.is_invalid_api_key() || e.is_bad_credentials() => {
                    self.keys.remove(username);
                    let detail = format!("key-rejected-on-read: {}", crate::navidrome_keys::sanitize(&e));
                    self.keys.failed(username, ExploreReason::KeyRejectedOnRead, detail);
                    tracing::info!(%username, "their Navidrome API key stopped working");
                    Ok(None)
                }
                Err(e) => Err(e.to_string()),
            }
        })
    }
}

/// The signed-in user's played, starred and rated albums.
async fn played(client: &delune_navidrome::Client) -> Result<Vec<PlayedAlbum>, delune_navidrome::Error> {
    let mut out: Vec<PlayedAlbum> = Vec::new();
    for kind in ["frequent", "recent", "starred", "highest"] {
        for page in 0..PAGES {
            let albums = client.album_list(kind, page * PAGE, PAGE).await?;
            let short = albums.len() < usize::try_from(PAGE).unwrap_or(usize::MAX);
            for a in albums {
                if out.iter().any(|o| o.key == a.id) {
                    continue;
                }
                out.push(PlayedAlbum {
                    artist: a.artist.clone().unwrap_or_default(),
                    artist_id: a.artist_id.clone(),
                    album: a.name.clone(),
                    plays: a.play_count.map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
                    last_played: seconds(a.played.as_deref()),
                    starred: a.starred.is_some(),
                    rating: a.user_rating.unwrap_or(0),
                    cover: a.cover_art.clone(),
                    key: a.id,
                });
            }
            if short {
                break;
            }
        }
    }
    Ok(out)
}

/// Where each service lives. Tests point these at a stand-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub deezer: String,
    pub listenbrainz: String,
    pub listenbrainz_labs: String,
    pub musicbrainz: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            deezer: crate::music::DEEZER.to_owned(),
            listenbrainz: "https://api.listenbrainz.org".to_owned(),
            listenbrainz_labs: "https://labs.api.listenbrainz.org".to_owned(),
            musicbrainz: "https://musicbrainz.org".to_owned(),
        }
    }
}

/// Keeps requests to one host apart.
#[derive(Debug)]
struct Pace {
    gap: Duration,
    next: tokio::sync::Mutex<Instant>,
}

impl Pace {
    fn new(gap: Duration) -> Self {
        Self { gap, next: tokio::sync::Mutex::new(Instant::now()) }
    }

    /// Wait for this host's next turn.
    async fn turn(&self) {
        let mut next = self.next.lock().await;
        let now = Instant::now();
        if *next > now {
            tokio::time::sleep(*next - now).await;
        }
        *next = Instant::now() + self.gap;
    }

    /// Ask nothing more of this host for `wait`.
    async fn hold(&self, wait: Duration) {
        let mut next = self.next.lock().await;
        *next = (*next).max(Instant::now() + wait);
    }
}

/// One client and pace per outside host.
#[derive(Debug)]
pub struct Services {
    pub endpoints: Endpoints,
    listenbrainz: reqwest::Client,
    musicbrainz: reqwest::Client,
    listenbrainz_pace: Pace,
    musicbrainz_pace: Pace,
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

impl Default for Services {
    fn default() -> Self {
        Self::new(Endpoints::default())
    }
}

/// Couldn't ask: the answer isn't kept, so the next build asks again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreachable;

impl Services {
    #[must_use]
    pub fn new(endpoints: Endpoints) -> Self {
        let gap = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(1) };
        Self {
            endpoints,
            listenbrainz: client(),
            musicbrainz: client(),
            listenbrainz_pace: Pace::new(gap),
            musicbrainz_pace: Pace::new(gap),
        }
    }

    async fn listenbrainz_json(&self, url: &str) -> Result<Value, Unreachable> {
        for _ in 0..2 {
            self.listenbrainz_pace.turn().await;
            let response = self.listenbrainz.get(url).send().await.map_err(|_| Unreachable)?;
            let header = |name: &str| {
                response.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok())
            };
            let (remaining, reset_in) = (header("x-ratelimit-remaining"), header("x-ratelimit-reset-in"));
            if remaining == Some(0) || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                self.listenbrainz_pace.hold(Duration::from_secs(reset_in.unwrap_or(10).min(120))).await;
            }
            if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                continue;
            }
            if !response.status().is_success() {
                return Err(Unreachable);
            }
            return response.json().await.map_err(|_| Unreachable);
        }
        Err(Unreachable)
    }

    /// Whether ListenBrainz answers at all, for the services page. Any answer short of a
    /// server error counts: no token is sent, so it may well say no.
    pub(crate) async fn listenbrainz_answers(&self) -> Result<(), Unreachable> {
        self.listenbrainz_pace.turn().await;
        let url = format!("{}/1/validate-token", self.endpoints.listenbrainz);
        let response = self.listenbrainz.get(url).send().await.map_err(|_| Unreachable)?;
        if response.status().is_server_error() { Err(Unreachable) } else { Ok(()) }
    }

    /// Whose ListenBrainz account `token` is: `Ok(None)` when ListenBrainz says the
    /// token isn't valid. The token goes in a header and nowhere else.
    pub(crate) async fn listenbrainz_owner(&self, token: &str) -> Result<Option<String>, Unreachable> {
        self.listenbrainz_pace.turn().await;
        let url = format!("{}/1/validate-token", self.endpoints.listenbrainz);
        let response = self
            .listenbrainz
            .get(url)
            .header(reqwest::header::AUTHORIZATION, format!("Token {token}"))
            .send()
            .await
            .map_err(|_| Unreachable)?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED
            || response.status() == reqwest::StatusCode::BAD_REQUEST
        {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(Unreachable);
        }
        let body: Value = response.json().await.map_err(|_| Unreachable)?;
        let valid = body.get("valid").and_then(Value::as_bool).unwrap_or(false);
        Ok(body.get("user_name").and_then(Value::as_str).filter(|_| valid).map(str::to_owned))
    }

    /// The albums `user` listened to most in the last three months, by ListenBrainz.
    /// Listens are public there, so nothing but the name is needed.
    pub(crate) async fn listenbrainz_albums(&self, user: &str, now: u64) -> Result<Vec<PlayedAlbum>, Unreachable> {
        let encoded: String = url::form_urlencoded::byte_serialize(user.as_bytes()).collect();
        let url =
            format!("{}/1/stats/user/{encoded}/release-groups?range=quarter&count=100", self.endpoints.listenbrainz);
        let body = self.listenbrainz_json(&url).await?;
        let groups = body.pointer("/payload/release_groups").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(groups
            .iter()
            .filter_map(|g| {
                let artist = g.get("artist_name").and_then(Value::as_str)?.trim();
                let album = g.get("release_group_name").and_then(Value::as_str)?.trim();
                let plays = g.get("listen_count").and_then(Value::as_u64).unwrap_or(0);
                if artist.is_empty() || album.is_empty() || plays == 0 {
                    return None;
                }
                let id = g.get("release_group_mbid").and_then(Value::as_str).unwrap_or(album);
                Some(PlayedAlbum {
                    key: format!("lb:{id}"),
                    artist: artist.to_owned(),
                    artist_id: None,
                    album: album.to_owned(),
                    plays: u32::try_from(plays).unwrap_or(u32::MAX),
                    // Somewhere in the three months: the middle of them.
                    last_played: Some(now.saturating_sub(45 * 24 * 60 * 60)),
                    starred: false,
                    rating: 0,
                    cover: None,
                })
            })
            .collect())
    }

    pub(crate) async fn musicbrainz_json(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Unreachable> {
        self.musicbrainz_pace.turn().await;
        let url = format!("{}{path}", self.endpoints.musicbrainz);
        let response = self.musicbrainz.get(url).query(query).send().await.map_err(|_| Unreachable)?;
        if response.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            // MusicBrainz's answer to going too fast.
            self.musicbrainz_pace.hold(Duration::from_secs(5)).await;
        }
        if !response.status().is_success() {
            return Err(Unreachable);
        }
        response.json().await.map_err(|_| Unreachable)
    }
}

/// An answer kept for a week, or asked for now and kept.
async fn kept<T, F, Fut>(app: &AppState, key: &str, ask: F) -> Result<T, Unreachable>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, Unreachable>>,
{
    if let Some(found) = app.db.looked_up::<T>(key, KEEP_FOR) {
        return Ok(found);
    }
    let found = ask().await?;
    app.db.remember_lookup(key, &found);
    Ok(found)
}

async fn deezer(app: &AppState, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, Unreachable> {
    crate::music::deezer_at(app, &app.explore.services.endpoints.deezer, path, query).await.map_err(|_| Unreachable)
}

fn number(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// An artist's MusicBrainz id, by name, when MusicBrainz is sure.
pub async fn musicbrainz_artist(app: &AppState, name: &str) -> Result<Option<String>, Unreachable> {
    let key = format!("mb-artist:{}", normalize(name));
    kept(app, &key, || async {
        let query = format!("artist:\"{}\"", name.replace('"', ""));
        let found = app
            .explore
            .services
            .musicbrainz_json("/ws/2/artist", &[("query", &query), ("fmt", "json"), ("limit", "5")])
            .await?;
        Ok(read_musicbrainz_artist(&found, name))
    })
    .await
}

fn read_musicbrainz_artist(found: &Value, name: &str) -> Option<String> {
    let wanted = normalize(name);
    found.get("artists")?.as_array()?.iter().find_map(|a| {
        let sure = number(a, "score").unwrap_or(0) >= 90;
        let same = text(a, "name").is_some_and(|n| names_match(&normalize(&n), &wanted));
        (sure && same).then(|| text(a, "id")).flatten()
    })
}

/// Artists ListenBrainz finds in the same listening sessions, normalised.
pub async fn listenbrainz_similar(app: &AppState, mbid: &str) -> Result<Vec<Similar>, Unreachable> {
    let key = format!("lb-similar:{mbid}");
    let raw: Vec<(String, Option<String>, f64)> = kept(app, &key, || async {
        let url = format!(
            "{}/similar-artists/json?artist_mbids={}&algorithm={LISTENBRAINZ_SIMILAR}",
            app.explore.services.endpoints.listenbrainz_labs,
            urlencode(mbid)
        );
        let found = app.explore.services.listenbrainz_json(&url).await?;
        Ok(read_listenbrainz_similar(&found))
    })
    .await?;
    let scores = normalise(&raw.iter().map(|(_, _, s)| *s).collect::<Vec<_>>());
    Ok(raw
        .into_iter()
        .zip(scores)
        .map(|((name, mbid, _), similarity)| Similar { name, similarity, deezer_id: None, mbid, fans: None })
        .collect())
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// ListenBrainz Labs answers either a plain list of artists or datasets with a
/// `data` list; take whichever came.
fn read_listenbrainz_similar(found: &Value) -> Vec<(String, Option<String>, f64)> {
    let Some(items) = found.as_array() else { return Vec::new() };
    let rows: Vec<&Value> = if items.iter().any(|i| i.get("name").is_some()) {
        items.iter().collect()
    } else {
        items.iter().filter_map(|i| i.get("data")?.as_array()).flatten().collect()
    };
    rows.into_iter()
        .filter_map(|r| {
            let name = text(r, "name")?;
            let score = r.get("score").and_then(Value::as_f64)?;
            Some((name, text(r, "artist_mbid"), score))
        })
        .collect()
}

/// An artist on Deezer, by name: the best known exact match, and their fans.
pub async fn deezer_artist(app: &AppState, name: &str) -> Result<Option<(u64, Option<u64>)>, Unreachable> {
    let key = format!("dz-artist:{}", normalize(name));
    kept(app, &key, || async {
        let found = deezer(app, "/search/artist", &[("q", name), ("limit", "25")]).await?;
        Ok(found.as_ref().and_then(|f| read_deezer_artist(f, name)))
    })
    .await
}

fn read_deezer_artist(found: &Value, name: &str) -> Option<(u64, Option<u64>)> {
    let wanted = normalize(name);
    found
        .get("data")?
        .as_array()?
        .iter()
        .filter(|a| text(a, "name").is_some_and(|n| names_match(&normalize(&n), &wanted)))
        .max_by_key(|a| number(a, "nb_fan").unwrap_or(0))
        .and_then(|a| Some((number(a, "id")?, number(a, "nb_fan"))))
}

/// Deezer's related artists, best first, scored by position.
pub async fn deezer_related(app: &AppState, id: u64) -> Result<Vec<Similar>, Unreachable> {
    let key = format!("dz-related:{id}");
    let raw: Vec<(String, u64, Option<u64>)> = kept(app, &key, || async {
        let found = deezer(app, &format!("/artist/{id}/related"), &[("limit", "50")]).await?;
        let items = found.as_ref().and_then(|f| f.get("data")?.as_array().cloned()).unwrap_or_default();
        Ok(items.iter().filter_map(|a| Some((text(a, "name")?, number(a, "id")?, number(a, "nb_fan")))).collect())
    })
    .await?;
    let scores = by_rank(raw.len());
    Ok(raw
        .into_iter()
        .zip(scores)
        .map(|((name, id, fans), similarity)| Similar { name, similarity, deezer_id: Some(id), mbid: None, fans })
        .collect())
}

/// An artist's albums on Deezer (every kind; [`super::rank::studio`] sorts them).
pub async fn deezer_albums(app: &AppState, id: u64, artist: &str) -> Result<Vec<AlbumOption>, Unreachable> {
    let key = format!("dz-albums:{id}");
    kept(app, &key, || async {
        let found = deezer(app, &format!("/artist/{id}/albums"), &[("limit", "100")]).await?;
        let items = found.as_ref().and_then(|f| f.get("data")?.as_array().cloned()).unwrap_or_default();
        Ok(items.iter().filter_map(|a| read_album_option(a, artist)).collect())
    })
    .await
}

fn year_of(date: Option<String>) -> Option<u16> {
    date.and_then(|d| d.get(..4).and_then(|y| y.parse().ok())).filter(|y| (1000..3000).contains(y))
}

fn read_album_option(a: &Value, artist: &str) -> Option<AlbumOption> {
    Some(AlbumOption {
        deezer_id: number(a, "id")?,
        artist: a.pointer("/artist/name").and_then(Value::as_str).map_or_else(|| artist.to_owned(), str::to_owned),
        title: text(a, "title")?,
        year: year_of(text(a, "release_date")),
        cover: text(a, "cover_xl").or_else(|| text(a, "cover_big")),
        record_type: text(a, "record_type").unwrap_or_else(|| "album".into()),
        fans: number(a, "fans"),
    })
}

/// How long a Deezer list (a chart, a genre's new releases) is kept: a day.
const LIST_KEEP: u64 = 24 * 60 * 60;

/// Albums on one of Deezer's lists, like `/chart/0/albums` or `/editorial/116/releases`,
/// `limit` from `index`. Kept for a day.
pub async fn deezer_album_list(
    app: &AppState,
    path: &str,
    index: usize,
    limit: usize,
) -> Result<Vec<AlbumOption>, Unreachable> {
    let key = format!("dz-list:{path}:{index}:{limit}");
    if let Some(found) = app.db.looked_up::<Vec<AlbumOption>>(&key, LIST_KEEP) {
        return Ok(found);
    }
    let (index, limit) = (index.to_string(), limit.to_string());
    let found = deezer(app, path, &[("index", index.as_str()), ("limit", limit.as_str())]).await?;
    let items = found.as_ref().and_then(|f| f.get("data")?.as_array().cloned()).unwrap_or_default();
    let albums: Vec<AlbumOption> = items.iter().filter_map(|a| read_album_option(a, "")).collect();
    app.db.remember_lookup(&key, &albums);
    Ok(albums)
}

/// What Deezer says about one album: tracks, length and kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct AlbumFacts {
    pub tracks: Option<u32>,
    pub duration_secs: Option<u32>,
    pub record_type: Option<String>,
    pub year: Option<u16>,
}

/// One album's facts, `None` when Deezer has no such album.
pub async fn deezer_album(app: &AppState, id: u64) -> Result<Option<AlbumFacts>, Unreachable> {
    kept(app, &format!("dz-album:{id}"), || async {
        let found = deezer(app, &format!("/album/{id}"), &[]).await?;
        Ok(found.map(|a| AlbumFacts {
            tracks: number(&a, "nb_tracks").and_then(|n| u32::try_from(n).ok()),
            duration_secs: number(&a, "duration").and_then(|n| u32::try_from(n).ok()),
            record_type: text(&a, "record_type"),
            year: year_of(text(&a, "release_date")),
        }))
    })
    .await
}

/// An album's songs on Deezer, with discs and lengths: what a hunt checks copies
/// against, too.
pub async fn deezer_songs(app: &AppState, id: u64) -> Result<Vec<HuntTrack>, Unreachable> {
    kept(app, &format!("dz-songs:{id}"), || async {
        let found = deezer(app, &format!("/album/{id}/tracks"), &[("limit", "500")]).await?;
        let items = found.as_ref().and_then(|f| f.get("data")?.as_array().cloned()).unwrap_or_default();
        let small = |t: &Value, key: &str| number(t, key).and_then(|n| u32::try_from(n).ok());
        Ok(items
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                Some(HuntTrack {
                    disc: small(t, "disk_number").unwrap_or(1),
                    position: small(t, "track_position").unwrap_or_else(|| u32::try_from(i + 1).unwrap_or(1)),
                    title: text(t, "title")?,
                    duration_secs: small(t, "duration"),
                })
            })
            .collect())
    })
    .await
}

/// One listing of an album on Deezer, with its songs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Listing {
    pub songs: Vec<ListedSong>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ListedSong {
    pub disc: u32,
    pub position: u32,
    pub title: String,
    pub artist: Option<String>,
    pub duration_secs: Option<u32>,
    pub deezer_id: Option<u64>,
}

/// Listings of one album read, at most: the likeliest, when Deezer has it many times over.
const LISTINGS: usize = 4;

fn listings_key(artist: &str, album: &str) -> String {
    format!("dz-listings:{}|{}", artist.trim().to_lowercase(), album.trim().to_lowercase())
}

/// [`deezer_listings`], when they're kept from the last time. Asks nobody.
#[must_use]
pub fn kept_listings(app: &AppState, artist: &str, album: &str) -> Option<Vec<Listing>> {
    app.db.looked_up(&listings_key(artist, album), KEEP_FOR)
}

/// Keep `listings` as if Deezer had answered them, for tests.
#[cfg(test)]
pub fn keep_listings(app: &AppState, artist: &str, album: &str, listings: &[Listing]) {
    app.db.remember_lookup(&listings_key(artist, album), listings);
}

/// Every listing of an album on Deezer with its songs, the likeliest first; none when
/// Deezer doesn't have it.
pub async fn deezer_listings(app: &AppState, artist: &str, album: &str) -> Result<Vec<Listing>, Unreachable> {
    kept(app, &listings_key(artist, album), || async {
        let editions = crate::music::editions(app, Some(artist).filter(|a| !a.is_empty()), album);
        let mut listings: Vec<Listing> = Vec::new();
        for edition in editions.await.map_err(|_| Unreachable)?.iter().take(LISTINGS) {
            let Some(id) = number(edition, "id") else { continue };
            let found = deezer(app, &format!("/album/{id}/tracks"), &[("limit", "500")]).await?;
            let items = found.as_ref().and_then(|f| f.get("data")?.as_array().cloned()).unwrap_or_default();
            let small = |t: &Value, key: &str| number(t, key).and_then(|n| u32::try_from(n).ok());
            let songs: Vec<ListedSong> = items
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    Some(ListedSong {
                        disc: small(t, "disk_number").unwrap_or(1),
                        position: small(t, "track_position").unwrap_or_else(|| u32::try_from(i + 1).unwrap_or(1)),
                        title: text(t, "title")?,
                        artist: t.pointer("/artist/name").and_then(Value::as_str).map(str::to_owned),
                        duration_secs: small(t, "duration"),
                        deezer_id: number(t, "id"),
                    })
                })
                .collect();
            if !songs.is_empty() {
                listings.push(Listing { songs });
            }
        }
        Ok(listings)
    })
    .await
}

/// A Deezer album's barcode and its tracks' ISRCs, when Deezer has them. Values
/// that aren't plain codes are left out.
pub async fn deezer_codes(app: &AppState, id: u64) -> (Option<String>, Vec<String>) {
    let found = kept(app, &format!("dz-codes:{id}"), || async {
        let album = deezer(app, &format!("/album/{id}"), &[]).await?;
        let tracks = deezer(app, &format!("/album/{id}/tracks"), &[("limit", "500")]).await?;
        let upc = album.as_ref().and_then(|a| text(a, "upc")).filter(|u| valid_upc(u));
        let isrcs: Vec<String> = tracks
            .as_ref()
            .and_then(|t| t.get("data")?.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|t| text(t, "isrc"))
            .filter(|i| valid_isrc(i))
            .collect();
        Ok((upc, isrcs))
    })
    .await;
    found.unwrap_or_default()
}

/// 8 to 14 digits.
fn valid_upc(upc: &str) -> bool {
    (8..=14).contains(&upc.len()) && upc.bytes().all(|b| b.is_ascii_digit())
}

/// 12 letters and digits.
fn valid_isrc(isrc: &str) -> bool {
    isrc.len() == 12 && isrc.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_listenbrainz_either_way() {
        let plain = json!([
            {"artist_mbid": "m1", "name": "Kode9", "score": 120},
            {"artist_mbid": "m2", "name": "Zomby", "score": 60}
        ]);
        let wrapped = json!([{"type": "dataset", "columns": []}, {"data": plain.clone()}]);
        let expected =
            vec![("Kode9".to_owned(), Some("m1".to_owned()), 120.0), ("Zomby".to_owned(), Some("m2".to_owned()), 60.0)];
        assert_eq!(read_listenbrainz_similar(&plain), expected);
        assert_eq!(read_listenbrainz_similar(&wrapped), expected);
        assert!(read_listenbrainz_similar(&json!({})).is_empty());
    }

    #[test]
    fn musicbrainz_must_be_sure_and_the_same_name() {
        let found = json!({"artists": [
            {"id": "x", "name": "Burial Hex", "score": 100},
            {"id": "y", "name": "Burial", "score": 95}
        ]});
        assert_eq!(read_musicbrainz_artist(&found, "Burial").as_deref(), Some("y"));
        let unsure = json!({"artists": [{"id": "y", "name": "Burial", "score": 60}]});
        assert_eq!(read_musicbrainz_artist(&unsure, "Burial"), None);
    }

    #[test]
    fn deezer_takes_the_best_known_namesake() {
        let found = json!({"data": [
            {"id": 1, "name": "Burial", "nb_fan": 10},
            {"id": 2, "name": "Burial", "nb_fan": 500_000},
            {"id": 3, "name": "Burial Hex", "nb_fan": 900_000}
        ]});
        assert_eq!(read_deezer_artist(&found, "burial"), Some((2, Some(500_000))));
    }

    #[test]
    fn user_agent_names_delune_and_nobody_else() {
        assert!(USER_AGENT.starts_with("delune/"));
        assert!(USER_AGENT.ends_with("( https://github.com/PndaMan/delune )"));
    }
}
