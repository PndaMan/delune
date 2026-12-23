//! Finding an album's or a song's link on Spotify, for downloaders that only take
//! Spotify links (SpotiFLAC's argument parser refuses anything but
//! `open.spotify.com` and `spotify:` links).
//!
//! Spotify's Web API needs an app's client id and secret, from
//! `DELUNE_SPOTIFY_CLIENT_ID` and `DELUNE_SPOTIFY_CLIENT_SECRET` (or `_FILE`
//! variants). Without them nothing is ever sent and no link is found. A song is
//! looked up by its ISRC, an album by its barcode (UPC); when that misses, by its
//! title and artist, taken only when both match exactly.
//!
//! Every lookup is bounded in time ([`LOOKUP_TIMEOUT`]), requests are kept
//! [`GAP`] apart (a lookup that would wait longer than [`PATIENCE`] for its turn
//! is skipped), and answers are kept: found for a week, not found for an hour.
//! Requests carry a plain `delune/<version>` User-Agent and nothing about who
//! runs it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

/// Where an app's token comes from.
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
/// Where searches go.
const SEARCH_URL: &str = "https://api.spotify.com/v1/search";
/// The longest a whole lookup (token and searches) may take.
pub const LOOKUP_TIMEOUT: Duration = Duration::from_secs(8);
/// How far apart requests to Spotify are kept.
pub const GAP: Duration = Duration::from_millis(250);
/// How long a lookup waits for its turn before giving up.
pub const PATIENCE: Duration = Duration::from_secs(2);
/// How long a found link is kept.
const KEEP_FOUND: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How long "not on Spotify" is kept.
const KEEP_MISSING: Duration = Duration::from_secs(60 * 60);
/// The most answers kept.
const KEEP_AT_MOST: usize = 2_000;

/// What to look up: one song, or an album.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// A song (by ISRC), not an album (by UPC).
    pub track: bool,
    /// The song's ISRC, or the album's UPC.
    pub code: Option<String>,
    /// The song's or album's title.
    pub title: Option<String>,
    pub artist: Option<String>,
}

impl Wanted {
    /// What answers are kept under: the code when there is one, else title and artist.
    fn key(&self) -> Option<String> {
        let kind = if self.track { "track" } else { "album" };
        if let Some(code) = &self.code {
            return Some(format!("{kind}:code:{}", code.to_ascii_uppercase()));
        }
        let (title, artist) = (self.title.as_deref()?, self.artist.as_deref()?);
        Some(format!("{kind}:name:{}\u{1f}{}", fold(title), fold(artist)))
    }
}

/// A kept answer: the link, or `None` when Spotify hasn't got it.
struct Kept(Option<String>);

/// An app's credentials.
#[derive(Clone)]
struct Credentials {
    id: String,
    secret: String,
}

pub struct SpotifyLinks {
    credentials: Option<Credentials>,
    /// A fake Spotify standing in, in tests. Credentials and tokens otherwise only
    /// ever go to [`TOKEN_URL`] and [`SEARCH_URL`], over https.
    #[cfg(test)]
    fake: Option<String>,
    http: reqwest::Client,
    token: tokio::sync::Mutex<Option<(String, Instant)>>,
    kept: Mutex<HashMap<String, (Option<String>, Instant)>>,
    next: Mutex<Option<Instant>>,
}

impl std::fmt::Debug for SpotifyLinks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpotifyLinks").field("configured", &self.credentials.is_some()).finish_non_exhaustive()
    }
}

impl Default for SpotifyLinks {
    /// One that never asks Spotify.
    fn default() -> Self {
        Self::new(None)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SpotifyLinks {
    /// With the credentials in the environment, if both are set.
    #[must_use]
    pub fn from_env() -> Self {
        let id = crate::lastfm::from_env("DELUNE_SPOTIFY_CLIENT_ID");
        let secret = crate::lastfm::from_env("DELUNE_SPOTIFY_CLIENT_SECRET");
        let credentials = match (id, secret) {
            (Some(id), Some(secret)) => Some(Credentials { id, secret }),
            (None, None) => None,
            _ => {
                tracing::warn!(
                    "only one of DELUNE_SPOTIFY_CLIENT_ID and DELUNE_SPOTIFY_CLIENT_SECRET is set; Spotify links are off"
                );
                None
            }
        };
        Self::new(credentials)
    }

    /// Against a fake Spotify at `base`, with `credentials` (id, secret).
    #[cfg(test)]
    fn at(credentials: (String, String), base: &str) -> Self {
        let mut links = Self::new(Some(Credentials { id: credentials.0, secret: credentials.1 }));
        links.fake = Some(base.trim_end_matches('/').to_owned());
        links
    }

    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn token_url(&self) -> String {
        #[cfg(test)]
        if let Some(base) = &self.fake {
            return format!("{base}/api/token");
        }
        TOKEN_URL.to_owned()
    }

    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn search_url(&self) -> String {
        #[cfg(test)]
        if let Some(base) = &self.fake {
            return format!("{base}/v1/search");
        }
        SEARCH_URL.to_owned()
    }

    fn new(credentials: Option<Credentials>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(LOOKUP_TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            credentials,
            #[cfg(test)]
            fake: None,
            http,
            token: tokio::sync::Mutex::new(None),
            kept: Mutex::default(),
            next: Mutex::default(),
        }
    }

    /// Whether it can ask Spotify at all.
    #[must_use]
    pub fn configured(&self) -> bool {
        self.credentials.is_some()
    }

    /// Keep `link` as the answer for `wanted`, as if Spotify had said so.
    pub fn remember(&self, wanted: &Wanted, link: Option<&str>) {
        if let Some(key) = wanted.key() {
            self.keep(key, link.map(str::to_owned));
        }
    }

    fn keep(&self, key: String, link: Option<String>) {
        let mut kept = lock(&self.kept);
        if kept.len() >= KEEP_AT_MOST {
            let now = Instant::now();
            kept.retain(|_, (_, until)| *until > now);
            if kept.len() >= KEEP_AT_MOST {
                kept.clear();
            }
        }
        let until = Instant::now() + if link.is_some() { KEEP_FOUND } else { KEEP_MISSING };
        kept.insert(key, (link, until));
    }

    /// The answer kept for `key`, found or not, unless it has lapsed.
    fn kept(&self, key: &str) -> Option<Kept> {
        let kept = lock(&self.kept);
        kept.get(key).filter(|(_, until)| *until > Instant::now()).map(|(link, _)| Kept(link.clone()))
    }

    /// `wanted`'s link on Spotify, such as `https://open.spotify.com/track/…`: kept,
    /// or looked up within [`LOOKUP_TIMEOUT`]. `None` when it isn't there, Spotify
    /// can't be asked, or it took too long.
    pub async fn find(&self, wanted: &Wanted) -> Option<String> {
        let key = wanted.key()?;
        if let Some(Kept(answer)) = self.kept(&key) {
            return answer;
        }
        let credentials = self.credentials.clone()?;
        match tokio::time::timeout(LOOKUP_TIMEOUT, self.look_up(&credentials, wanted)).await {
            Ok(Ok(link)) => {
                self.keep(key, link.clone());
                link
            }
            Ok(Err(why)) => {
                tracing::info!(%why, "couldn't ask Spotify for a link");
                None
            }
            Err(_) => {
                tracing::info!("Spotify didn't answer in time");
                None
            }
        }
    }

    /// Wait for a turn to ask, unless it's further off than [`PATIENCE`].
    async fn turn(&self) -> Result<(), &'static str> {
        let wait = {
            let mut next = lock(&self.next);
            let now = Instant::now();
            let at = next.map_or(now, |n| n.max(now));
            if at - now > PATIENCE {
                return Err("too many lookups at once");
            }
            *next = Some(at + GAP);
            at - now
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
        Ok(())
    }

    /// A token for the app, kept until shortly before it lapses.
    async fn token(&self, credentials: &Credentials) -> Result<String, String> {
        let mut token = self.token.lock().await;
        if let Some((value, until)) = token.as_ref()
            && *until > Instant::now()
        {
            return Ok(value.clone());
        }
        self.turn().await?;
        let response = self
            .http
            .post(self.token_url())
            .basic_auth(&credentials.id, Some(&credentials.secret))
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body("grant_type=client_credentials")
            .send()
            .await
            .map_err(|e| format!("token request failed: {}", e.without_url()))?;
        if !response.status().is_success() {
            return Err(format!("token request answered {}", response.status().as_u16()));
        }
        let body: Value = response.json().await.map_err(|_| "token answer wasn't JSON".to_owned())?;
        let value = body.get("access_token").and_then(Value::as_str).ok_or("no token in the answer")?.to_owned();
        let lasts = body.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
        *token = Some((value.clone(), Instant::now() + Duration::from_secs(lasts.saturating_sub(60).max(30))));
        Ok(value)
    }

    async fn look_up(&self, credentials: &Credentials, wanted: &Wanted) -> Result<Option<String>, String> {
        let kind = if wanted.track { "track" } else { "album" };
        if let Some(code) = &wanted.code {
            let field = if wanted.track { "isrc" } else { "upc" };
            let found = self.search(credentials, kind, &format!("{field}:{code}")).await?;
            if let Some(link) = found.first().and_then(|item| link_of(item, kind)) {
                return Ok(Some(link));
            }
        }
        let (Some(title), Some(artist)) = (wanted.title.as_deref(), wanted.artist.as_deref()) else {
            return Ok(None);
        };
        let query = format!("{kind}:\"{}\" artist:\"{}\"", title.replace('"', ""), artist.replace('"', ""));
        let found = self.search(credentials, kind, &query).await?;
        Ok(found.iter().find(|item| same(item, title, artist)).and_then(|item| link_of(item, kind)))
    }

    /// Spotify's first few `kind`s (`track` or `album`) for `query`.
    async fn search(&self, credentials: &Credentials, kind: &str, query: &str) -> Result<Vec<Value>, String> {
        let token = self.token(credentials).await?;
        self.turn().await?;
        let response = self
            .http
            .get(self.search_url())
            .bearer_auth(&token)
            .query(&[("q", query), ("type", kind), ("limit", "5")])
            .send()
            .await
            .map_err(|e| format!("search failed: {}", e.without_url()))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            *self.token.lock().await = None;
        }
        if !response.status().is_success() {
            return Err(format!("search answered {}", response.status().as_u16()));
        }
        let body: Value = response.json().await.map_err(|_| "search answer wasn't JSON".to_owned())?;
        Ok(body.pointer(&format!("/{kind}s/items")).and_then(Value::as_array).cloned().unwrap_or_default())
    }
}

/// An item's link, rebuilt from its id so nothing but an `open.spotify.com` link of
/// the right kind can come out of an answer.
fn link_of(item: &Value, kind: &str) -> Option<String> {
    let id = item.get("id").and_then(Value::as_str)?;
    (!id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| format!("https://open.spotify.com/{kind}/{id}"))
}

/// Lowercased, with only letters and digits, for comparing names.
fn fold(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether `item` is `title` by `artist` (one of its artists).
fn same(item: &Value, title: &str, artist: &str) -> bool {
    let named = item.get("name").and_then(Value::as_str).is_some_and(|n| fold(n) == fold(title));
    let by = item.get("artists").and_then(Value::as_array).is_some_and(|a| {
        a.iter().filter_map(|x| x.get("name").and_then(Value::as_str)).any(|n| fold(n) == fold(artist))
    });
    named && by
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_spotify_link_comes_out_of_an_answer() {
        assert_eq!(
            link_of(&serde_json::json!({"id": "4uLU6hMCjMI75M1A2tKUQC"}), "track").as_deref(),
            Some("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC")
        );
        assert_eq!(link_of(&serde_json::json!({"id": "../../x"}), "track"), None);
        assert_eq!(link_of(&serde_json::json!({"id": "a b"}), "album"), None);
        assert_eq!(link_of(&serde_json::json!({}), "album"), None);
    }

    #[test]
    fn a_name_match_has_to_be_exact() {
        let item = serde_json::json!({"name": "7 Tune", "artists": [{"name": "Esmeralda Road"}]});
        assert!(same(&item, "7 tune", "ESMERALDA ROAD"));
        assert!(!same(&item, "7 Tune (Remix)", "Esmeralda Road"));
        assert!(!same(&item, "7 Tune", "Someone Else"));
    }

    #[tokio::test]
    async fn without_credentials_nothing_is_asked_and_kept_answers_are_used() {
        let links = SpotifyLinks::default();
        assert!(!links.configured());
        let song = Wanted { track: true, code: Some("DEG932500444".into()), ..Wanted::default() };
        assert_eq!(links.find(&song).await, None);
        links.remember(&song, Some("https://open.spotify.com/track/abc"));
        let lower = Wanted { code: Some("deg932500444".into()), ..song.clone() };
        assert_eq!(links.find(&lower).await.as_deref(), Some("https://open.spotify.com/track/abc"));
        // An album with the same code is something else.
        assert_eq!(links.find(&Wanted { track: false, ..song }).await, None);
        // Nothing to look it up by.
        assert_eq!(links.find(&Wanted::default()).await, None);
    }

    #[tokio::test]
    async fn too_many_lookups_at_once_are_turned_away() {
        let links = SpotifyLinks::default();
        assert!(links.turn().await.is_ok());
        // The next turn is further off than anyone waits.
        let later = Instant::now() + PATIENCE + GAP;
        *lock(&links.next) = Some(later);
        assert!(links.turn().await.is_err());
    }

    /// A fake Spotify that knows one song by its ISRC and one album by its name.
    #[tokio::test]
    async fn looks_a_song_up_by_isrc_and_an_album_by_name() {
        use axum::{Json, Router, extract::Query, routing::get, routing::post};
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = asked.clone();
        let app = Router::new()
            .route("/api/token", post(|| async { Json(serde_json::json!({"access_token": "t", "expires_in": 3600})) }))
            .route(
                "/v1/search",
                get(move |Query(q): Query<HashMap<String, String>>| {
                    let counter = counter.clone();
                    async move {
                        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let items = match (q.get("type").map(String::as_str), q.get("q").map(String::as_str)) {
                            (Some("track"), Some("isrc:DEG932500444")) => serde_json::json!([{"id": "sevenTune1"}]),
                            (Some("album"), Some(text)) if text.starts_with("album:") => serde_json::json!([
                                {"id": "wrong1", "name": "Discovery (Live)", "artists": [{"name": "Daft Punk"}]},
                                {"id": "right1", "name": "Discovery", "artists": [{"name": "Daft Punk"}]},
                            ]),
                            _ => serde_json::json!([]),
                        };
                        let mut body = serde_json::Map::new();
                        let kind = format!("{}s", q.get("type").cloned().unwrap_or_default());
                        body.insert(kind, serde_json::json!({ "items": items }));
                        Json(Value::Object(body))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let links = SpotifyLinks::at(("id".into(), "secret".into()), &base);
        let song = Wanted { track: true, code: Some("DEG932500444".into()), ..Wanted::default() };
        assert_eq!(links.find(&song).await.as_deref(), Some("https://open.spotify.com/track/sevenTune1"));
        // Kept: not asked again.
        let before = asked.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(links.find(&song).await.as_deref(), Some("https://open.spotify.com/track/sevenTune1"));
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), before);

        let album = Wanted {
            track: false,
            code: Some("000000000000".into()),
            title: Some("Discovery".into()),
            artist: Some("Daft Punk".into()),
        };
        assert_eq!(links.find(&album).await.as_deref(), Some("https://open.spotify.com/album/right1"));
        let missing = Wanted { track: true, code: Some("XXX000000000".into()), ..Wanted::default() };
        assert_eq!(links.find(&missing).await, None);
    }
}
