//! Album artwork for search results.
//!
//! Soulseek results are folders, and folder names are messy: `(1997) Homogenic
//! [FLAC]`, `CD1 - Kid A`, `Boards of Canada - Geogaddi (2002) {Japanese}`. To show a
//! cover next to each result we clean the name, look the album up on Deezer (free,
//! no key), and only accept a match when both artist and title agree — a missing
//! cover is fine, a wrong one isn't.
//!
//! Images are served through [`image`] so the browser loads them same-origin (which
//! lets the web UI sample colours from them) and so the proxy can refuse any host
//! that isn't a known image CDN.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use url::Url;

use crate::AppState;

/// Hosts the image proxy will fetch from.
const ALLOWED_IMAGE_HOSTS: &[&str] = &["cdn-images.dzcdn.net", "e-cdns-images.dzcdn.net"];
const MAX_IMAGE_BYTES: usize = 2 << 20;
const MAX_CACHED_LOOKUPS: usize = 2_000;
const MAX_CACHED_IMAGE_BYTES: usize = 96 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Artwork {
    pub artist: String,
    pub album: String,
    /// ~250px, for result rows. Same-origin proxy URL.
    pub thumb: String,
    /// ~1000px, for detail views. Same-origin proxy URL.
    pub cover: String,
}

/// Why Deezer gave no answer. Not cached, so the lookup runs again next time.
#[derive(Debug)]
pub(crate) enum Unavailable {
    Network,
    /// Deezer said no, usually "quota exceeded": it says so in a 200 with an `error`.
    Refused,
}

impl From<reqwest::Error> for Unavailable {
    fn from(_: reqwest::Error) -> Self {
        Self::Network
    }
}

/// A Deezer reply as `T`. Deezer reports errors, including quota errors, in a 200
/// with an `error` field and no `data`, which would otherwise read as "nothing found".
fn deezer_body<T: serde::de::DeserializeOwned>(body: serde_json::Value) -> Result<T, Unavailable> {
    if body.get("error").is_some() {
        return Err(Unavailable::Refused);
    }
    serde_json::from_value(body).map_err(|_| Unavailable::Network)
}

/// Shared lookup and image caches.
#[derive(Debug)]
pub struct ArtworkService {
    http: reqwest::Client,
    lookups: Mutex<HashMap<String, Option<Artwork>>>,
    images: Mutex<ImageCache>,
    /// Deezer allows ~50 requests per 5 seconds; stay well below it.
    deezer: Semaphore,
    deezer_base: String,
}

#[derive(Debug, Default)]
struct ImageCache {
    entries: HashMap<String, (Bytes, String)>,
    bytes: usize,
}

impl Default for ArtworkService {
    fn default() -> Self {
        Self::new("https://api.deezer.com")
    }
}

impl ArtworkService {
    #[must_use]
    pub fn new(deezer_base: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION"), " (+https://github.com/PndaMan/delune)"))
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_default();
        Self {
            http,
            lookups: Mutex::default(),
            images: Mutex::default(),
            deezer: Semaphore::new(4),
            deezer_base: deezer_base.trim_end_matches('/').to_owned(),
        }
    }

    /// The album's full-size cover image and its type, for saving beside imported
    /// tracks that came without one.
    pub async fn cover_image(&self, artist: &str, album: &str) -> Option<(Bytes, String)> {
        let artwork = self.find(Some(artist), album, None).await?;
        let src = original_src(&artwork.cover)?;
        let _permit = self.deezer.acquire().await.ok()?;
        fetch_image(&self.http, &src).await
    }

    async fn find(&self, artist: Option<&str>, album: &str, context: Option<&str>) -> Option<Artwork> {
        let (artist, album) = clean_names(artist, album);
        if album.is_empty() {
            return None;
        }
        let context = context.map(normalize).filter(|c| !c.is_empty());
        let key = format!(
            "{}\u{1f}{}\u{1f}{}",
            normalize(artist.as_deref().unwrap_or("")),
            normalize(&album),
            context.as_deref().unwrap_or("")
        );
        if let Some(hit) = self.lookups.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return hit.clone();
        }

        let mut result = self.search_deezer(artist.as_deref(), &album, None, Phrasing::Fields).await;
        // Deezer's field search misses some artists entirely; plain words find them.
        if matches!(result, Ok(None)) && artist.is_some() {
            result = self.search_deezer(artist.as_deref(), &album, None, Phrasing::Words).await;
        }
        // "Dark Side of the Moon - 7.1 Multichannel": try without the trailing descriptor.
        if matches!(result, Ok(None))
            && let Some((head, _)) = album.rsplit_once(" - ")
            && head.len() >= 4
        {
            result = self.search_deezer(artist.as_deref(), head, None, Phrasing::Fields).await;
        }
        // Parent folders are often categories ("Albums", "failed_imports") rather than
        // artists. Retry by title alone, accepting only an artist the context names
        // (what the user searched for, or the folder's whole path).
        if matches!(result, Ok(None)) && (context.is_some() || artist.is_none()) {
            let style = if artist.is_none() { Phrasing::Unattributed } else { Phrasing::Words };
            result = self.search_deezer(None, &album, context.as_deref(), style).await;
        }
        // Singles often aren't listed as albums: find the song, and use its release.
        if matches!(result, Ok(None)) && artist.is_some() {
            result = self.search_single(artist.as_deref().unwrap_or_default(), &album).await;
        }
        // Last, the artist's whole discography, which search sometimes doesn't reach.
        if matches!(result, Ok(None))
            && let Some(artist) = artist.as_deref()
        {
            result = self.search_discography(artist, &album).await;
        }
        let Ok(result) = result else {
            // Network trouble or Deezer's quota: don't cache, so it's retried next time.
            return None;
        };
        let mut lookups = self.lookups.lock().unwrap_or_else(PoisonError::into_inner);
        if lookups.len() >= MAX_CACHED_LOOKUPS {
            lookups.clear();
        }
        lookups.insert(key, result.clone());
        result
    }

    /// Search Deezer for `album`. With `artist`, both must match. Without it, the
    /// match's artist must appear in `context` (the user's search text), so a generic
    /// title like "Greatest Hits" can't pick up a stranger's cover.
    async fn search_deezer(
        &self,
        artist: Option<&str>,
        album: &str,
        context: Option<&str>,
        style: Phrasing,
    ) -> Result<Option<Artwork>, Unavailable> {
        #[derive(Deserialize)]
        struct Response {
            #[serde(default)]
            data: Vec<Album>,
        }
        #[derive(Deserialize)]
        struct Album {
            title: String,
            artist: ArtistRef,
            cover_medium: Option<String>,
            cover_xl: Option<String>,
            #[serde(default)]
            record_type: String,
        }
        #[derive(Deserialize)]
        struct ArtistRef {
            name: String,
        }

        let _permit = self.deezer.acquire().await;
        let query = match (artist, style) {
            (Some(artist), Phrasing::Fields) => format!("artist:\"{artist}\" album:\"{album}\""),
            (Some(artist), Phrasing::Words | Phrasing::Unattributed) => format!("{artist} {album}"),
            (None, _) => album.to_owned(),
        };
        let response: Response = self
            .http
            .get(format!("{}/search/album", self.deezer_base))
            .query(&[("q", query.as_str()), ("limit", "10")])
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await
            .map_err(Unavailable::from)
            .and_then(deezer_body)?;

        let wanted_artist = artist.map(normalize);
        // With nothing to confirm the artist, only a distinctive title will do: every
        // album called exactly that must be by the same artist.
        let only_one_artist = {
            let wanted = normalize(&without_edition(album));
            let exact: Vec<String> = response
                .data
                .iter()
                .filter(|a| a.record_type == "album" && normalize(&without_edition(&a.title)) == wanted)
                .map(|a| normalize(&a.artist.name))
                .collect();
            (wanted.len() >= 8 && !exact.is_empty() && exact.iter().all(|a| *a == exact[0])).then(|| exact[0].clone())
        };
        let wanted_exact = normalize(album);
        let best = response
            .data
            .into_iter()
            .enumerate()
            .filter(|(_, candidate)| {
                let title_ok = titles_match(album, &candidate.title);
                let found_artist = normalize(&candidate.artist.name);
                let artist_ok = match (&wanted_artist, context) {
                    (Some(a), _) => names_match(a, &found_artist),
                    (None, Some(context)) if found_artist.len() >= 3 && context.contains(&found_artist) => true,
                    (None, _) => {
                        style == Phrasing::Unattributed
                            && candidate.record_type == "album"
                            && only_one_artist.as_deref() == Some(found_artist.as_str())
                    }
                };
                title_ok && artist_ok
            })
            // The exact title, and a full album, beat a lookalike edition or a single.
            .max_by_key(|(index, candidate)| {
                (
                    normalize(&candidate.title) == wanted_exact,
                    normalize(&strip_brackets(&candidate.title)) == wanted_exact,
                    candidate.record_type == "album",
                    std::cmp::Reverse(*index),
                )
            })
            .map(|(_, candidate)| candidate);

        Ok(best.and_then(|a| {
            Some(Artwork {
                artist: a.artist.name,
                album: a.title,
                thumb: proxy_url(a.cover_medium.as_deref()?),
                cover: proxy_url(a.cover_xl.as_deref()?),
            })
        }))
    }

    /// A song called `title` by `artist`, and the release it's on.
    async fn search_single(&self, artist: &str, title: &str) -> Result<Option<Artwork>, Unavailable> {
        #[derive(Deserialize)]
        struct Response {
            #[serde(default)]
            data: Vec<Track>,
        }
        #[derive(Deserialize)]
        struct Track {
            title: String,
            artist: ArtistRef,
            album: AlbumRef,
        }
        #[derive(Deserialize)]
        struct ArtistRef {
            name: String,
        }
        #[derive(Deserialize)]
        struct AlbumRef {
            title: String,
            cover_medium: Option<String>,
            cover_xl: Option<String>,
        }

        let _permit = self.deezer.acquire().await;
        let response: Response = self
            .http
            .get(format!("{}/search/track", self.deezer_base))
            .query(&[("q", format!("{artist} {title}").as_str()), ("limit", "10")])
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await
            .map_err(Unavailable::from)
            .and_then(deezer_body)?;
        let wanted_artist = normalize(artist);
        // The release should be named for the song, as singles are.
        let best = response.data.into_iter().find(|t| {
            names_match(&wanted_artist, &normalize(&t.artist.name))
                && titles_match(title, &t.title)
                && titles_match(title, &t.album.title)
        });
        Ok(best.and_then(|t| {
            Some(Artwork {
                artist: t.artist.name,
                album: t.album.title,
                thumb: proxy_url(t.album.cover_medium.as_deref()?),
                cover: proxy_url(t.album.cover_xl.as_deref()?),
            })
        }))
    }

    /// The album a free-text search names, such as a wishlist entry ("Radiohead OK
    /// Computer"), which says neither where the artist ends nor where the title starts.
    async fn find_query(&self, query: &str) -> Option<Artwork> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some((artist, album)) = query.split_once(" - ") {
            return self.find(Some(artist), album, None).await;
        }
        let wanted = normalize(&query);
        if wanted.len() < 3 {
            return None;
        }
        let key = format!("q\u{1f}{wanted}");
        if let Some(hit) = self.lookups.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return hit.clone();
        }
        let result = self.search_query(&query).await;
        let Ok(result) = result else {
            return None;
        };
        let mut lookups = self.lookups.lock().unwrap_or_else(PoisonError::into_inner);
        if lookups.len() >= MAX_CACHED_LOOKUPS {
            lookups.clear();
        }
        lookups.insert(key, result.clone());
        result
    }

    async fn search_query(&self, query: &str) -> Result<Option<Artwork>, Unavailable> {
        #[derive(Deserialize)]
        struct Response {
            #[serde(default)]
            data: Vec<QueryAlbum>,
        }

        let _permit = self.deezer.acquire().await;
        let response: Response = self
            .http
            .get(format!("{}/search/album", self.deezer_base))
            .query(&[("q", query), ("limit", "10")])
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await
            .map_err(Unavailable::from)
            .and_then(deezer_body)?;
        Ok(pick_for_query(query, response.data))
    }
}

/// An album in a Deezer search, for [`pick_for_query`].
#[derive(Debug, Deserialize)]
struct QueryAlbum {
    title: String,
    artist: QueryArtist,
    cover_medium: Option<String>,
    cover_xl: Option<String>,
    #[serde(default)]
    record_type: String,
}

#[derive(Debug, Deserialize)]
struct QueryArtist {
    name: String,
}

/// The search result a free-text query names: its artist and its title must both be
/// in the query, and between them make up most of it, so "Burial Untrue" finds
/// Untrue but "Greatest Hits" alone finds nothing.
fn pick_for_query(query: &str, found: Vec<QueryAlbum>) -> Option<Artwork> {
    let wanted = normalize(query);
    found
        .into_iter()
        .enumerate()
        .filter_map(|(index, album)| {
            let artist = normalize(&album.artist.name);
            let title = normalize(&without_edition(&album.title));
            let named = artist.len() >= 2
                && title.len() >= 2
                && wanted.contains(&artist)
                && wanted.contains(&title)
                && (artist.len() + title.len()) * 10 >= wanted.len() * 7;
            named.then_some((index, album))
        })
        .max_by_key(|(index, album)| (album.record_type == "album", std::cmp::Reverse(*index)))
        .and_then(|(_, album)| {
            Some(Artwork {
                artist: album.artist.name,
                album: album.title,
                thumb: proxy_url(album.cover_medium.as_deref()?),
                cover: proxy_url(album.cover_xl.as_deref()?),
            })
        })
}

impl ArtworkService {
    /// `album` among everything the artist has released.
    async fn search_discography(&self, artist: &str, album: &str) -> Result<Option<Artwork>, Unavailable> {
        #[derive(Deserialize)]
        #[serde(bound = "T: Deserialize<'de>")]
        struct Page<T> {
            #[serde(default = "Vec::new")]
            data: Vec<T>,
        }
        #[derive(Deserialize)]
        struct Artist {
            id: u64,
            name: String,
        }
        #[derive(Deserialize)]
        struct Release {
            title: String,
            cover_medium: Option<String>,
            cover_xl: Option<String>,
        }

        let found: Page<Artist> = {
            let _permit = self.deezer.acquire().await;
            self.http
                .get(format!("{}/search/artist", self.deezer_base))
                .query(&[("q", artist), ("limit", "5")])
                .send()
                .await?
                .error_for_status()?
                .json::<serde_json::Value>()
                .await
                .map_err(Unavailable::from)
                .and_then(deezer_body)?
        };
        let wanted = normalize(artist);
        let Some(who) = found.data.into_iter().find(|a| names_match(&wanted, &normalize(&a.name))) else {
            return Ok(None);
        };
        let releases: Page<Release> = {
            let _permit = self.deezer.acquire().await;
            self.http
                .get(format!("{}/artist/{}/albums", self.deezer_base, who.id))
                .query(&[("limit", "300")])
                .send()
                .await?
                .error_for_status()?
                .json::<serde_json::Value>()
                .await
                .map_err(Unavailable::from)
                .and_then(deezer_body)?
        };
        Ok(releases.data.into_iter().find(|r| titles_match(album, &r.title)).and_then(|r| {
            Some(Artwork {
                artist: who.name,
                album: r.title,
                thumb: proxy_url(r.cover_medium.as_deref()?),
                cover: proxy_url(r.cover_xl.as_deref()?),
            })
        }))
    }
}

/// How to phrase a Deezer search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phrasing {
    /// `artist:"…" album:"…"`: precise, but misses some artists.
    Fields,
    /// Plain words.
    Words,
    /// Plain words, for a folder that doesn't say who made it: a distinctive title
    /// that only one artist has an album of is enough.
    Unattributed,
}

/// Words after a dash that name an edition rather than the album: "- EP", "- Single",
/// "- Deluxe Edition".
const EDITION_WORDS: &[&str] =
    &["ep", "single", "deluxe", "edition", "version", "remaster", "expanded", "anniversary", "bonus"];

/// A title without its brackets or a trailing edition: "Selections - EP (2016)" →
/// "Selections".
fn without_edition(title: &str) -> String {
    let stripped = strip_brackets(title);
    let trimmed = stripped.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(" - ") {
        let tail = tail.trim().to_lowercase();
        if tail.split_whitespace().any(|w| EDITION_WORDS.contains(&w)) && head.trim().len() >= 2 {
            return head.trim().to_owned();
        }
    }
    for suffix in [" EP", " ep", " Ep"] {
        if let Some(head) = trimmed.strip_suffix(suffix)
            && head.len() >= 2
        {
            return head.to_owned();
        }
    }
    trimmed.to_owned()
}

/// Whether a folder's album name and a catalogue title are the same release, allowing
/// for brackets and edition labels on either.
fn titles_match(wanted: &str, found: &str) -> bool {
    // "(Remixes)", "[Live]": another release, not the same one with a label on.
    let lower = found.to_lowercase();
    let other_version = ["remix", "live", "acoustic", "instrumental", "demo", "karaoke", "reimagined"]
        .iter()
        .any(|w| lower.contains(w) && !wanted.to_lowercase().contains(w));
    if other_version {
        return false;
    }
    let wanted_forms = [normalize(wanted), normalize(&without_edition(wanted))];
    let found_forms = [normalize(found), normalize(&strip_brackets(found)), normalize(&without_edition(found))];
    wanted_forms.iter().any(|w| found_forms.iter().any(|f| names_match(w, f)))
}

/// The image address behind a [`proxy`] address, if it's one delune may fetch.
fn original_src(proxied: &str) -> Option<String> {
    let url = Url::parse(&format!("http://x{proxied}")).ok()?;
    let src = url.query_pairs().find(|(k, _)| k == "src")?.1.into_owned();
    is_allowed_image(&src).then_some(src)
}

/// The same-origin address delune serves `src` from.
pub(crate) fn proxy(src: &str) -> String {
    proxy_url(src)
}

fn proxy_url(src: &str) -> String {
    image_address(&[("src", src)])
}

fn image_address(pairs: &[(&str, &str)]) -> String {
    let mut url = Url::parse("http://x/api/v1/artwork/image").expect("static URL");
    url.query_pairs_mut().extend_pairs(pairs);
    format!("/api/v1/artwork/image?{}", url.query().unwrap_or_default())
}

/// The same-origin address of an album's cover, looked up when it's first loaded.
/// Lets lists carry a cover for everything without a Deezer call per item.
pub(crate) fn album_address(artist: Option<&str>, album: &str) -> String {
    match artist.map(str::trim).filter(|a| !a.is_empty()) {
        Some(artist) => image_address(&[("artist", artist), ("album", album.trim())]),
        None => image_address(&[("album", album.trim())]),
    }
}

/// The same-origin address of the cover for a free-text search ("Burial Untrue").
pub(crate) fn query_address(query: &str) -> String {
    image_address(&[("q", query.trim())])
}

/// A cover a client sent with something it saved, kept only when it's an image
/// delune serves: its own artwork address, or a Deezer image (sent through the
/// proxy so clients never load third-party hosts). Anything else is dropped.
pub(crate) fn safe_cover(cover: Option<&str>) -> Option<String> {
    let cover = cover?.trim();
    if cover.len() > 2_048 {
        return None;
    }
    if let Some(query) = cover.strip_prefix("/api/v1/artwork/image?") {
        let url = Url::parse(&format!("http://x/?{query}")).ok()?;
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let known = |k: &str| matches!(k, "src" | "artist" | "album" | "q");
        if pairs.is_empty() || !pairs.iter().all(|(k, _)| known(k)) {
            return None;
        }
        if let Some((_, src)) = pairs.iter().find(|(k, _)| k == "src") {
            return is_allowed_image(src).then(|| proxy_url(src));
        }
        return Some(cover.to_owned());
    }
    is_allowed_image(cover).then(|| proxy_url(cover))
}

#[derive(Debug, Deserialize)]
pub struct LookupParams {
    artist: Option<String>,
    album: String,
    /// What the user searched for, used to confirm artists when folder names don't say.
    context: Option<String>,
}

/// `GET /api/v1/artwork?artist=…&album=…&context=…` — `null` when there's no
/// confident match. (Not a 404: "no cover" is a normal answer, not an error.)
#[utoipa::path(
    get,
    operation_id = "artwork_lookup",
    path = "/api/v1/artwork",
    tag = "library",
    params(
        ("artist" = Option<String>, Query),
        ("album" = String, Query),
        ("context" = Option<String>, Query),
    ),
    responses(
        (status = 200, description = "OK", body = Option<Artwork>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn lookup(State(app): State<AppState>, Query(params): Query<LookupParams>) -> Response {
    let found = app.artwork.find(params.artist.as_deref(), &params.album, params.context.as_deref()).await;
    let max_age = if found.is_some() { "private, max-age=86400" } else { "private, max-age=3600" };
    ([(header::CACHE_CONTROL, max_age)], Json(found)).into_response()
}

#[derive(Debug, Deserialize)]
pub struct ImageParams {
    src: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    /// A free-text search naming the album, such as a wishlist entry.
    q: Option<String>,
}

/// `GET /api/v1/artwork/image?src=…` — fetch and cache an image from an allowed CDN.
/// Or `?artist=…&album=…` / `?q=…`: look the album up first, then serve its cover
/// (404 when there's no confident match).
#[utoipa::path(
    get,
    operation_id = "artwork_image",
    path = "/api/v1/artwork/image",
    tag = "library",
    params(
        ("src" = Option<String>, Query, description = "An artwork address from a lookup"),
        ("artist" = Option<String>, Query, description = "With album: the album's artist"),
        ("album" = Option<String>, Query, description = "Look this album up and serve its cover"),
        ("q" = Option<String>, Query, description = "Free text naming an album, such as a wishlist entry"),
    ),
    responses(
        (status = 200, description = "The image, cached", content_type = "image/*"),
        (status = 400, description = "Not an image address delune fetches", body = delune_core::api::ApiError),
        (status = 404, description = "No cover for that album"),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn image(State(app): State<AppState>, Query(params): Query<ImageParams>) -> Response {
    let service = &app.artwork;
    // A looked-up cover can change as the catalogue does; a CDN address can't.
    let caching = if params.src.is_some() { "public, max-age=604800, immutable" } else { "private, max-age=86400" };
    let src = if let Some(src) = params.src {
        src
    } else {
        let found = if let Some(album) = params.album.as_deref().filter(|a| !a.trim().is_empty()) {
            service.find(params.artist.as_deref(), album, None).await
        } else if let Some(query) = params.q.as_deref() {
            service.find_query(query).await
        } else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        match found.and_then(|artwork| original_src(&artwork.cover)) {
            Some(src) => src,
            None => return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "private, max-age=3600")]).into_response(),
        }
    };
    if !is_allowed_image(&src) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let cached = service.images.lock().unwrap_or_else(PoisonError::into_inner).entries.get(&src).cloned();
    let (bytes, content_type) = match cached {
        Some(hit) => hit,
        None => match fetch_image(&service.http, &src).await {
            Some(fresh) => {
                let mut cache = service.images.lock().unwrap_or_else(PoisonError::into_inner);
                if cache.bytes + fresh.0.len() > MAX_CACHED_IMAGE_BYTES {
                    *cache = ImageCache::default();
                }
                cache.bytes += fresh.0.len();
                cache.entries.insert(src.clone(), fresh.clone());
                fresh
            }
            None => return StatusCode::BAD_GATEWAY.into_response(),
        },
    };
    ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, caching.to_owned())], bytes).into_response()
}

async fn fetch_image(http: &reqwest::Client, src: &str) -> Option<(Bytes, String)> {
    let response = http.get(src).send().await.ok()?.error_for_status().ok()?;
    let content_type = response.headers().get(header::CONTENT_TYPE)?.to_str().ok()?.to_owned();
    if !content_type.starts_with("image/") {
        return None;
    }
    if response.content_length().is_some_and(|len| len > MAX_IMAGE_BYTES as u64) {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    (bytes.len() <= MAX_IMAGE_BYTES).then_some((bytes, content_type))
}

pub(crate) fn is_allowed_image(src: &str) -> bool {
    Url::parse(src).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.host_str().is_some_and(|host| ALLOWED_IMAGE_HOSTS.contains(&host))
    })
}

/// Turn a Soulseek folder title and parent into a plausible artist and album.
pub(crate) fn clean_names(artist: Option<&str>, album: &str) -> (Option<String>, String) {
    let generic = |s: &str| {
        let n = normalize(s);
        n.is_empty()
            || [
                "music",
                "album",
                "albums",
                "flac",
                "mp3",
                "downloads",
                "download",
                "complete",
                "completed",
                "soulseek",
                "shared",
                "various",
                "va",
                "failedimports",
                "unsorted",
                "incoming",
                "new",
                "misc",
                "lossless",
            ]
            .contains(&n.as_str())
    };
    // Folders named by date ("199302") say nothing about the artist.
    let all_digits = |s: &str| !s.trim().is_empty() && s.trim().chars().all(|c| c.is_ascii_digit());
    let mut artist = artist
        .filter(|a| !generic(a) && !all_digits(a) && !is_disc_label(a))
        .map(|a| uninvert(strip_brackets(a).trim()));

    // Scene releases: "Hum-Youd_Prefer_An_Astronaut-1995-FLAC".
    if let Some((scene_artist, scene_album)) = scene_name(album) {
        let parent_agrees = artist.as_deref().is_none_or(|a| names_match(&normalize(a), &normalize(&scene_artist)));
        if parent_agrees || artist.is_none() {
            return (Some(artist.unwrap_or(scene_artist)), scene_album);
        }
        return (artist, scene_album);
    }
    let mut album = strip_brackets(album);

    // "CD1 - Kid A" / "Disc 2 - Amnesiac"
    if let Some((head, tail)) = album.split_once(" - ")
        && is_disc_label(head)
    {
        album = tail.to_owned();
    }

    // "Album - 1997"
    if let Some((head, tail)) = album.rsplit_once(" - ")
        && tail.trim().len() == 4
        && tail.trim().chars().all(|c| c.is_ascii_digit())
    {
        album = head.to_owned();
    }

    // "Artist - Album" folder names, with or without a matching parent folder.
    if let Some((head, tail)) = album.split_once(" - ") {
        let head_is_year = head.trim().len() == 4 && head.trim().chars().all(|c| c.is_ascii_digit());
        let head_is_parent = artist.as_deref().is_some_and(|a| names_match(&normalize(a), &normalize(head)));
        if head_is_year || head_is_parent {
            album = tail.to_owned();
        } else if artist.is_none() {
            // The folder names its own artist.
            artist = Some(head.trim().to_owned());
            album = tail.to_owned();
        }
        // Otherwise the parent folder already names the artist, so the dash is part of
        // the title: "Yoshimi Wins - Live Radio Sessions".
    }

    // "Pink Floyd - 1973 - The Dark Side Of The Moon": a year left over after the artist.
    if let Some((head, tail)) = album.split_once(" - ")
        && head.trim().len() == 4
        && head.trim().chars().all(|c| c.is_ascii_digit())
    {
        album = tail.to_owned();
    }

    // "1998 Music Has the Right to Children": a release year glued to the front.
    if let Some((head, tail)) = album.trim_start().split_once(' ')
        && head.parse::<u16>().is_ok_and(|year| (1950..=2035).contains(&year))
        && tail.chars().any(char::is_alphabetic)
    {
        album = tail.to_owned();
    }

    (artist, album.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Tags scene releases add after the title.
const SCENE_TAGS: &[&str] = &[
    "flac",
    "mp3",
    "web",
    "cd",
    "cds",
    "cdm",
    "cdr",
    "ep",
    "lp",
    "vinyl",
    "vls",
    "2cd",
    "3cd",
    "4cd",
    "dvd",
    "24bit",
    "16bit",
    "320",
    "v0",
    "v2",
    "proper",
    "repack",
    "retail",
    "readnfo",
    "promo",
    "bootleg",
    "remastered",
    "remaster",
    "reissue",
    "limited",
    "edition",
    "deluxe",
    "advance",
    "dirfix",
    "nfofix",
    "internal",
    "dab",
    "sat",
    "fm",
    "live",
    "bd",
    "hdtracks",
    "hr",
    "hires",
];

/// Split a scene release name, "Artist-Title_Words-(CDM)-1995-FLAC-GROUP", into its
/// artist and title. `None` when the name doesn't look like one.
fn scene_name(folder: &str) -> Option<(String, String)> {
    let folder = folder.trim();
    if folder.contains(' ') || !folder.contains('-') || !folder.contains('_') && folder.matches('-').count() < 3 {
        return None;
    }
    let tokens: Vec<&str> = folder.split('-').filter(|t| !t.is_empty()).collect();
    let is_year = |t: &str| t.len() == 4 && t.parse::<u16>().is_ok_and(|y| (1900..=2099).contains(&y));
    // Everything from the release year on is year, format and group.
    let tag = |t: &str| SCENE_TAGS.contains(&t.to_lowercase().as_str());
    let end = tokens.iter().rposition(|t| is_year(t)).unwrap_or_else(|| {
        // No year: drop a group name, if tags come before it, then the tags.
        let mut end = tokens.len();
        if end > 3 && !tag(tokens[end - 1]) && tag(tokens[end - 2]) {
            end -= 1;
        }
        while end > 2 && tag(tokens[end - 1]) {
            end -= 1;
        }
        end
    });
    let words: Vec<String> = tokens[..end]
        .iter()
        .filter(|t| !(t.starts_with('(') && t.ends_with(')')))
        .filter(|t| !tag(t))
        .map(|t| t.replace('_', " ").trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect();
    if words.len() < 2 {
        return None;
    }
    Some((words[0].clone(), words[1..].join(" - ")))
}

/// "Flaming Lips, The" → "The Flaming Lips", as libraries sort them.
fn uninvert(name: &str) -> String {
    for article in ["The", "A", "An"] {
        if let Some(rest) = name.strip_suffix(&format!(", {article}")) {
            return format!("{article} {rest}");
        }
    }
    name.to_owned()
}

fn is_disc_label(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    ["cd", "disc", "disk"].iter().any(|p| {
        lower.strip_prefix(p).is_some_and(|rest| {
            let rest = rest.trim();
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
        })
    })
}

/// Remove `(…)`, `[…]` and `{…}` groups: years, formats, catalogue numbers, editions.
fn strip_brackets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Lowercase letters and digits only, with accents folded for the common cases.
pub(crate) fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        })
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

pub(crate) fn names_match(a: &str, b: &str) -> bool {
    let strip_the = |s: &str| s.strip_prefix("the").map_or_else(|| s.to_owned(), str::to_owned);
    !a.is_empty() && (a == b || strip_the(a) == strip_the(b))
}

/// Construct the service used by the server.
#[must_use]
pub fn service() -> Arc<ArtworkService> {
    Arc::new(ArtworkService::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake Deezer whose first `refusals` searches answer with a quota error.
    async fn deezer_refusing(refusals: usize) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let router = axum::Router::new().route(
            "/search/album",
            axum::routing::get(move || {
                let n = counted.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < refusals {
                        return Json(serde_json::json!({"error": {"type": "Exception", "message": "Quota limit exceeded", "code": 4}}));
                    }
                    Json(serde_json::json!({"data": [{
                        "title": "Untrue", "record_type": "album", "artist": {"name": "Burial"},
                        "cover_medium": "https://cdn-images.dzcdn.net/images/cover/x/250x250.jpg",
                        "cover_xl": "https://cdn-images.dzcdn.net/images/cover/x/1000x1000.jpg",
                    }]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (base, calls)
    }

    #[tokio::test]
    async fn a_quota_error_is_not_remembered_as_no_cover() {
        let (base, calls) = deezer_refusing(1).await;
        let service = ArtworkService::new(&base);
        assert!(service.find(Some("Burial"), "Untrue", None).await.is_none());
        // Asked again once Deezer has room: found, then cached.
        let found = service.find(Some("Burial"), "Untrue", None).await.expect("a cover once Deezer answers");
        assert_eq!(found.album, "Untrue");
        let asked = calls.load(std::sync::atomic::Ordering::SeqCst);
        assert!(service.find(Some("Burial"), "Untrue", None).await.is_some());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), asked, "the found cover is cached");
    }

    fn clean(artist: Option<&str>, album: &str) -> (Option<String>, String) {
        clean_names(artist, album)
    }

    fn album(artist: &str, title: &str, record_type: &str) -> QueryAlbum {
        QueryAlbum {
            title: title.into(),
            artist: QueryArtist { name: artist.into() },
            cover_medium: Some(format!("https://cdn-images.dzcdn.net/images/cover/{title}/250x250.jpg")),
            cover_xl: Some(format!("https://cdn-images.dzcdn.net/images/cover/{title}/1000x1000.jpg")),
            record_type: record_type.into(),
        }
    }

    #[test]
    fn free_text_queries_find_the_album_they_name() {
        let found = pick_for_query(
            "Radiohead OK Computer",
            vec![
                album("Radiohead", "OK Computer OKNOTOK 1997 2017", "album"),
                album("Radiohead", "OK Computer", "album"),
            ],
        )
        .unwrap();
        assert_eq!((found.artist.as_str(), found.album.as_str()), ("Radiohead", "OK Computer"));
        assert!(found.cover.starts_with("/api/v1/artwork/image?src="));
    }

    #[test]
    fn free_text_queries_dont_guess() {
        // Only the title is in the query: whose Greatest Hits?
        assert!(pick_for_query("Greatest Hits", vec![album("Queen", "Greatest Hits", "album")]).is_none());
        // Both named, but most of the query is something else.
        assert!(
            pick_for_query("Burial Untrue deluxe remastered vinyl rip", vec![album("Burial", "Untrue", "album")])
                .is_none()
        );
        // A stranger's album.
        assert!(pick_for_query("Burial Untrue", vec![album("Someone Else", "Untrue", "album")]).is_none());
    }

    #[test]
    fn cover_addresses_are_encoded() {
        assert_eq!(
            album_address(Some("Simon & Garfunkel"), "Bookends"),
            "/api/v1/artwork/image?artist=Simon+%26+Garfunkel&album=Bookends"
        );
        assert_eq!(album_address(Some(" "), "Bookends"), "/api/v1/artwork/image?album=Bookends");
        assert_eq!(query_address("Burial Untrue"), "/api/v1/artwork/image?q=Burial+Untrue");
    }

    #[test]
    fn only_covers_delune_serves_are_kept() {
        let deezer = "https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg";
        assert_eq!(safe_cover(Some(deezer)), Some(proxy(deezer)));
        assert_eq!(safe_cover(Some(&proxy(deezer))), Some(proxy(deezer)));
        let looked_up = album_address(Some("Burial"), "Untrue");
        assert_eq!(safe_cover(Some(&looked_up)), Some(looked_up.clone()));
        for bad in [
            "https://tracker.example/pixel.gif",
            "http://cdn-images.dzcdn.net/x.jpg",
            "/api/v1/artwork/image?src=https%3A%2F%2Ftracker.example%2Fx.gif",
            "/api/v1/artwork/image?next=/admin",
            "/api/v1/downloads",
            "javascript:alert(1)",
        ] {
            assert_eq!(safe_cover(Some(bad)), None, "{bad}");
        }
        assert_eq!(safe_cover(None), None);
    }

    #[test]
    fn folder_names_beat_category_parents() {
        assert_eq!(
            clean(Some("failed_imports"), "Pink Floyd - The Dark Side of the Moon (1973)"),
            (Some("Pink Floyd".into()), "The Dark Side of the Moon".into())
        );
        assert_eq!(
            clean(Some("Album"), "The Dark Side of the Moon (1973)"),
            (None, "The Dark Side of the Moon".into())
        );
    }

    #[test]
    fn cleans_real_folder_names() {
        assert_eq!(clean(Some("Björk"), "(1997) Homogenic"), (Some("Björk".into()), "Homogenic".into()));
        assert_eq!(clean(Some("Radiohead"), "Kid A (2000) (CD 01)"), (Some("Radiohead".into()), "Kid A".into()));
        assert_eq!(
            clean(Some("Radiohead - KID A MNESIA (2021) [CD FLAC]"), "CD1 - Kid A"),
            (Some("Radiohead - KID A MNESIA".into()), "Kid A".into())
        );
        assert_eq!(
            clean(Some("Music"), "Boards of Canada - Geogaddi (2002) [FLAC] {Japanese BRC-51}"),
            (Some("Boards of Canada".into()), "Geogaddi".into())
        );
        assert_eq!(clean(Some("Radiohead"), "2000 - Kid A"), (Some("Radiohead".into()), "Kid A".into()));
        assert_eq!(clean(Some("Björk"), "Homogenic - 1997"), (Some("Björk".into()), "Homogenic".into()));
        assert_eq!(
            clean(None, "Aphex Twin - Selected Ambient Works 85-92"),
            (Some("Aphex Twin".into()), "Selected Ambient Works 85-92".into())
        );
        assert_eq!(
            clean(Some("Boards of Canada"), "1998 Music Has The Right To Children (CD, Matador)"),
            (Some("Boards of Canada".into()), "Music Has The Right To Children".into())
        );
        assert_eq!(clean(Some("Dr. Dre"), "2001"), (Some("Dr. Dre".into()), "2001".into()));
        assert_eq!(
            clean(Some("Flaming Lips, The"), "(2002) Yoshimi Wins - Live Radio Sessions [flac-16bit-44.1khz]"),
            (Some("The Flaming Lips".into()), "Yoshimi Wins - Live Radio Sessions".into())
        );
        assert_eq!(
            clean(Some("Radiohead"), "Radiohead - OK Computer"),
            (Some("Radiohead".into()), "OK Computer".into())
        );
    }

    #[test]
    fn reads_scene_release_names() {
        assert_eq!(
            clean(Some("Hum"), "Hum-Youd_Prefer_An_Astronaut-1995-FLAC"),
            (Some("Hum".into()), "Youd Prefer An Astronaut".into())
        );
        assert_eq!(
            clean(Some("199302"), "Radiohead-Pablo_Honey-(Remastered)-1993-FLAC-GRP"),
            (Some("Radiohead".into()), "Pablo Honey".into())
        );
        assert_eq!(
            clean(None, "Radiohead-Creep-(CDM)-WEB-FLAC-2009-FATHEAD"),
            (Some("Radiohead".into()), "Creep".into())
        );
        assert_eq!(clean(Some("Music"), "Burial-Untrue-WEB-FLAC-GRP"), (Some("Burial".into()), "Untrue".into()));
        // Ordinary names aren't scene names.
        assert_eq!(clean(Some("Jay-Z"), "Reasonable Doubt"), (Some("Jay-Z".into()), "Reasonable Doubt".into()));
        assert_eq!(clean(Some("Gorillaz"), "Plastic-Beach"), (Some("Gorillaz".into()), "Plastic-Beach".into()));
    }

    #[test]
    fn editions_dont_stop_a_match() {
        assert!(titles_match("Selections from Love, Lies & Therapy", "Selections From Love, Lies & Therapy - EP"));
        assert!(titles_match("Rise Up", "Rise Up (Deluxe Edition)"));
        assert!(titles_match("Kid A", "Kid A - 2000 Remaster"));
        assert!(titles_match("Crows", "Crows - Single"));
        assert!(!titles_match("Kid A", "Kid A Mnesia"));
        assert!(!titles_match("Call It What You Want", "Call It What You Want (Remixes)"));
        assert!(titles_match("Alive (Live)", "Alive (Live)"));
        assert!(!titles_match("Rise", "Rise Up"));
        assert_eq!(clean(Some("2014"), "Rise Up"), (None, "Rise Up".into()), "a year folder isn't an artist");
    }

    #[test]
    fn normalizes_for_comparison() {
        assert_eq!(normalize("Björk"), "bjork");
        assert_eq!(normalize("OK Computer OKNOTOK 1997 2017"), "okcomputeroknotok19972017");
        assert!(names_match(&normalize("The Beatles"), &normalize("Beatles")));
        assert!(!names_match("", ""));
    }

    #[test]
    fn image_proxy_only_allows_known_https_hosts() {
        assert!(is_allowed_image("https://cdn-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg"));
        assert!(!is_allowed_image("http://cdn-images.dzcdn.net/images/cover/abc.jpg"), "plain http");
        assert!(!is_allowed_image("https://cdn-images.dzcdn.net.evil.com/x.jpg"), "suffix trick");
        assert!(!is_allowed_image("https://user@cdn-images.dzcdn.net/x.jpg"), "userinfo");
        assert!(!is_allowed_image("https://cdn-images.dzcdn.net:8443/x.jpg"), "custom port");
        assert!(!is_allowed_image("https://169.254.169.254/latest/meta-data"), "metadata service");
        assert!(!is_allowed_image("file:///etc/passwd"));
    }

    #[test]
    fn proxied_addresses_lead_back_to_the_image() {
        let src = "https://cdn-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg";
        assert_eq!(original_src(&proxy_url(src)).as_deref(), Some(src));
        assert_eq!(original_src(&proxy_url("https://evil.example/x.jpg")), None);
    }

    #[test]
    fn proxy_urls_are_encoded() {
        assert_eq!(
            proxy_url("https://cdn-images.dzcdn.net/a b.jpg?x=1&y=2"),
            "/api/v1/artwork/image?src=https%3A%2F%2Fcdn-images.dzcdn.net%2Fa+b.jpg%3Fx%3D1%26y%3D2"
        );
    }
}
