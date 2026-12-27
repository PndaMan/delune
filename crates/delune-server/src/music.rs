//! What delune knows about an artist, an album or a song, wherever it comes from.
//!
//! This is the detail behind the artist page and the album and song views: a
//! discography from Deezer's public API, what your Navidrome library already has,
//! and lyrics from LRCLIB. Nothing here downloads anything; it's what people look at
//! before deciding to.

use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    AlbumHit, AlbumInfo, AlbumTrack, ApiError, ArtistAlbum, ArtistHit, ArtistInfo, LibraryAlbum, MusicSearch,
};
use serde::Deserialize;
use serde_json::Value;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::artwork::{names_match, normalize};

pub(crate) const DEEZER: &str = "https://api.deezer.com";
/// Albums asked of Deezer for one artist.
const DISCOGRAPHY: usize = 100;

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct ArtistParams {
    name: String,
}

#[derive(Debug, Deserialize)]
pub struct AlbumParams {
    artist: Option<String>,
    album: String,
}

#[derive(Debug, Deserialize)]
pub struct LyricsParams {
    #[serde(default)]
    artist: String,
    title: String,
    duration_secs: Option<u32>,
}

/// Deezer allows about 50 requests every 5 seconds from one address, and answers
/// more with a quota error. Every request delune makes waits its turn this far apart.
const DEEZER_GAP: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 110 });
/// Times a request is tried when Deezer is over quota, busy or unreachable.
const DEEZER_TRIES: u32 = 4;
/// Wait before the second try, doubling after; quotas reset every five seconds.
const DEEZER_BACKOFF: Duration = if cfg!(test) { Duration::from_millis(5) } else { Duration::from_secs(1) };

/// When the next request to Deezer may go.
static DEEZER_NEXT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

tokio::task_local! {
    /// Set around work nobody is waiting for: see [`unhurried`].
    static UNHURRIED: ();
}

/// Run `work` letting everyone else ask Deezer first: it takes a turn only when nobody is waiting for one, so a search
/// is never behind it by more than the one request already on its way.
pub(crate) async fn unhurried<T>(work: impl std::future::Future<Output = T>) -> T {
    UNHURRIED.scope((), work).await
}

/// Wait for this process's next turn to ask Deezer.
pub(crate) async fn deezer_turn() {
    if UNHURRIED.try_with(|()| ()).is_ok() {
        while !deezer_turn_within(Duration::ZERO).await {
            tokio::time::sleep(DEEZER_GAP / 2).await;
        }
        return;
    }
    let wait = {
        let mut next = DEEZER_NEXT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        let at = next.map_or(now, |n| n.max(now));
        *next = Some(at + DEEZER_GAP);
        at - now
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

/// [`deezer_turn`], unless the turn is more than `patience` away: then `false`, and
/// no turn is taken, so a lookup nobody is waiting long for doesn't hold up the rest.
pub(crate) async fn deezer_turn_within(patience: Duration) -> bool {
    let wait = {
        let mut next = DEEZER_NEXT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        let at = next.map_or(now, |n| n.max(now));
        if at - now > patience {
            return false;
        }
        *next = Some(at + DEEZER_GAP);
        at - now
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    true
}

/// Deezer couldn't be asked: over quota, busy or unreachable, however often it was tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unreachable;

/// What one answer from Deezer means.
#[derive(Debug, PartialEq)]
enum Answer {
    Found(Value),
    /// Deezer answered: there's no such thing.
    Nothing,
    /// Over quota, busy, or no proper answer: worth asking again.
    TryAgain,
}

/// Deezer reports errors in a 200 response: `{"error":{"code":4,...}}` is its quota,
/// 700 "service busy"; anything else (800, "no data") means there's nothing.
fn answer(value: Option<Value>) -> Answer {
    let Some(value) = value else { return Answer::TryAgain };
    match value.get("error") {
        None => Answer::Found(value),
        Some(error) => match error.get("code").and_then(Value::as_u64) {
            Some(4 | 700) => Answer::TryAgain,
            _ => Answer::Nothing,
        },
    }
}

/// Ask until there's an answer, backing off between tries.
async fn with_retries<F, Fut>(mut ask: F) -> Result<Option<Value>, Unreachable>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<Value>>,
{
    for attempt in 0..DEEZER_TRIES {
        if attempt > 0 {
            tokio::time::sleep(DEEZER_BACKOFF * 2u32.pow(attempt - 1)).await;
        }
        match answer(ask().await) {
            Answer::Found(value) => return Ok(Some(value)),
            Answer::Nothing => return Ok(None),
            Answer::TryAgain => {}
        }
    }
    Err(Unreachable)
}

/// One request to Deezer's public API, paced and retried: `Ok(None)` when Deezer
/// says there's nothing, `Err` when it couldn't be asked.
pub(crate) async fn deezer_checked(
    app: &AppState,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Option<Value>, Unreachable> {
    // Deezer itself unless a test stands a fake in (Explore's endpoints say where).
    deezer_at(app, &app.explore.services.endpoints.deezer, path, query).await
}

/// [`deezer_checked`] against `base` instead of Deezer itself, so tests can stand
/// a fake in for it. Paced and retried the same way.
pub(crate) async fn deezer_at(
    app: &AppState,
    base: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Option<Value>, Unreachable> {
    let url = format!("{base}{path}");
    let result = with_retries(|| async {
        deezer_turn().await;
        let response = app.music_http.get(&url).query(query).timeout(Duration::from_secs(10)).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        response.json::<Value>().await.ok()
    })
    .await;
    if result.is_err() {
        tracing::warn!(%path, "Deezer couldn't be asked");
    }
    result
}

/// [`deezer_checked`], for callers that treat "couldn't ask" as "nothing".
pub(crate) async fn deezer(app: &AppState, path: &str, query: &[(&str, &str)]) -> Option<Value> {
    deezer_checked(app, path, query).await.ok().flatten()
}

/// The client for public music services: identified, and never left hanging.
#[must_use]
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION"), " (+https://github.com/PndaMan/delune)"))
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

fn str_at<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn year_of(date: Option<&str>) -> Option<u16> {
    date.and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()).filter(|y| (1000..3000).contains(y))
}

/// `GET /api/v1/music/artist?name=…`: their releases, and what your library has.
#[utoipa::path(
    get,
    operation_id = "music_artist",
    path = "/api/v1/music/artist",
    tag = "library",
    params(("name" = String, Query, description = "The artist's name")),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ArtistInfo),
        (status = 404, description = "No artist by that name", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn artist(State(app): State<AppState>, _user: CurrentUser, Query(params): Query<ArtistParams>) -> Response {
    let name = params.name.trim();
    if name.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no-name", "Say which artist.");
    }
    // Deezer's first few results for a common name are often obscure acts with the
    // same name, so look at a wider slice and take the best known exact match.
    // The library is read at the same time.
    let query = [("q", name), ("limit", "25")];
    let (library, found) = tokio::join!(library_albums(&app, name), deezer(&app, "/search/artist", &query));
    // Several artists can share a name ("Burial"); the best known one is meant.
    let artist = found
        .as_ref()
        .and_then(|v| v.get("data")?.as_array())
        .and_then(|artists| {
            let wanted = normalize(name);
            let exact = |a: &&Value| str_at(a, "/name").is_some_and(|n| names_match(&normalize(n), &wanted));
            let fans = |a: &&Value| a.get("nb_fan").and_then(Value::as_u64).unwrap_or(0);
            artists.iter().filter(exact).max_by_key(fans).or_else(|| artists.first())
        })
        .cloned();

    let Some(artist) = artist else {
        // Nothing on Deezer: the library may still know them.
        if library.is_empty() {
            return error(StatusCode::NOT_FOUND, "no-such-artist", "Nothing found for that artist.");
        }
        return Json(ArtistInfo {
            name: name.to_owned(),
            picture: None,
            listeners: None,
            albums: Vec::new(),
            in_library: library,
        })
        .into_response();
    };

    let id = artist.get("id").and_then(Value::as_u64).unwrap_or(0).to_string();
    let releases = deezer(&app, &format!("/artist/{id}/albums"), &[("limit", &DISCOGRAPHY.to_string())]).await;
    let albums = releases
        .as_ref()
        .and_then(|v| v.get("data")?.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|album| {
                    let title = str_at(album, "/title")?.to_owned();
                    let kind = str_at(album, "/record_type").unwrap_or("album").to_owned();
                    let in_library = owns_release(&library, &title, &kind);
                    Some(ArtistAlbum {
                        title,
                        year: year_of(str_at(album, "/release_date")),
                        cover: str_at(album, "/cover_medium").map(str::to_owned),
                        kind,
                        in_library,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Json(ArtistInfo {
        name: str_at(&artist, "/name").unwrap_or(name).to_owned(),
        picture: str_at(&artist, "/picture_medium").map(str::to_owned),
        listeners: artist.get("nb_fan").and_then(Value::as_u64),
        albums,
        in_library: library,
    })
    .into_response()
}

/// Whether one of the artist's library albums is this release of theirs: the same title as
/// [`delune_core::album_match`] compares them ("(Deluxe)", "[Explicit]", accents and case don't
/// count; "(Live)" does). A one-song copy named like an album is its single, not the album.
fn owns_release(library: &[LibraryAlbum], title: &str, kind: &str) -> bool {
    use delune_core::album_match::title_key;
    // A leading "The" or "A" doesn't count, as main had it: "The Glass Hours" is "Glass Hours".
    let key = |t: &str| {
        let t = t.trim_start();
        let bare = ["the ", "a ", "an "]
            .iter()
            .find_map(|a| t.get(..a.len()).filter(|p| p.eq_ignore_ascii_case(a)).map(|p| &t[p.len()..]))
            .unwrap_or(t);
        title_key(bare)
    };
    let wanted = key(title);
    !wanted.is_empty()
        && library
            .iter()
            .any(|held| key(&held.title) == wanted && (held.track_count != 1 || !kind.eq_ignore_ascii_case("album")))
}

/// Whether a library album's artist is the artist asked about, as
/// [`delune_core::album_match::artist_key`] compares them.
fn same_artist(album_artist: Option<&str>, artist: &str) -> bool {
    use delune_core::album_match::artist_key;
    let wanted = artist_key(artist);
    !wanted.is_empty() && album_artist.is_some_and(|a| artist_key(a) == wanted)
}

/// Albums by `artist` that Navidrome has.
async fn library_albums(app: &AppState, artist: &str) -> Vec<LibraryAlbum> {
    let Some(navidrome) = &app.navidrome else { return Vec::new() };
    let Ok(found) = navidrome.search(artist, 60, 0).await else { return Vec::new() };
    found
        .album
        .into_iter()
        .filter(|album| same_artist(album.artist.as_deref(), artist))
        .map(|album| LibraryAlbum {
            id: album.id,
            title: album.name,
            year: album.year,
            track_count: album.song_count.unwrap_or(0),
        })
        .collect()
}

/// `GET /api/v1/music/album?artist=…&album=…`: its tracklist, and whether you have it.
#[utoipa::path(
    get,
    operation_id = "music_album",
    path = "/api/v1/music/album",
    tag = "library",
    params(
        ("artist" = Option<String>, Query, description = "The album artist, when known"),
        ("album" = String, Query, description = "The album title"),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::AlbumInfo),
        (status = 404, description = "No album by that name", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn album(State(app): State<AppState>, _user: CurrentUser, Query(params): Query<AlbumParams>) -> Response {
    let (artist, title) = (params.artist.as_deref().map(str::trim), params.album.trim());
    if title.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no-album", "Say which album.");
    }
    let artist = artist.filter(|a| !a.is_empty());
    // The library and Deezer are asked at the same time.
    let (in_library, found) =
        tokio::join!(crate::library::lookup(&app, artist, title, None), find_album(&app, artist, title));
    let Some((best, full, tracks)) = found else {
        return Json(AlbumInfo {
            title: title.to_owned(),
            artist: artist.map(str::to_owned),
            year: None,
            cover: None,
            tracks: Vec::new(),
            in_library,
        })
        .into_response();
    };

    Json(AlbumInfo {
        title: str_at(&best, "/title").unwrap_or(title).to_owned(),
        artist: str_at(&best, "/artist/name").map(str::to_owned).or_else(|| artist.map(str::to_owned)),
        year: year_of(str_at(full.as_ref().unwrap_or(&best), "/release_date")),
        cover: str_at(&best, "/cover_xl").or_else(|| str_at(&best, "/cover_medium")).map(str::to_owned),
        tracks,
        in_library,
    })
    .into_response()
}

/// An album on Deezer, with its full record and tracklist.
pub(crate) async fn find_album(
    app: &AppState,
    artist: Option<&str>,
    title: &str,
) -> Option<(Value, Option<Value>, Vec<AlbumTrack>)> {
    let (best, full, tracks) = find_album_checked(app, artist, title).await.ok().flatten()?;
    Some((best, full.ok().flatten(), tracks))
}

/// Every listing of an album on Deezer, the likeliest first. A plain album's never include
/// a deluxe one ([`same_album`]).
pub(crate) async fn editions(app: &AppState, artist: Option<&str>, title: &str) -> Result<Vec<Value>, Unreachable> {
    // Deezer's field query finds nothing for some artists, so plain words are the fallback.
    let mut queries = Vec::new();
    if let Some(artist) = artist {
        queries.push(format!("artist:\"{artist}\" album:\"{title}\""));
        queries.push(format!("{artist} {title}"));
    } else {
        queries.push(title.to_owned());
    }
    let wanted = normalize(title);
    let wanted_title = delune_resolve::query::strip_edition(title);
    let wanted_artist = artist.map(normalize);
    for query in queries {
        let found = deezer_checked(app, "/search/album", &[("q", query.as_str()), ("limit", "10")]).await?;
        let albums = found.as_ref().and_then(|v| v.get("data")?.as_array()).map_or(&[][..], Vec::as_slice);
        let mut listed: Vec<&Value> = albums
            .iter()
            .filter(|album| {
                let title_ok = str_at(album, "/title")
                    .is_some_and(|t| names_match(&normalize(t), &wanted) || same_album(t, title));
                let artist_ok = artist.is_none_or(|a| {
                    str_at(album, "/artist/name").is_some_and(|n| {
                        wanted_artist.as_ref().is_some_and(|w| names_match(&normalize(n), w))
                            || delune_core::text::similarity(n, a) >= NEAR_NAME
                    })
                });
                title_ok && artist_ok
            })
            .collect();
        if listed.is_empty() {
            continue;
        }
        // Some albums keep growing (and get listed again when they do): prefer the
        // exact title, then the closest, then the edition with the most tracks.
        listed.sort_by_key(|album| {
            let title = str_at(album, "/title").unwrap_or_default();
            let exact = normalize(title) == wanted;
            let close = closeness_score(title, &wanted_title);
            let tracks = album.get("nb_tracks").and_then(Value::as_u64).unwrap_or(0);
            std::cmp::Reverse((exact, close, tracks))
        });
        return Ok(listed.into_iter().cloned().collect());
    }
    Ok(Vec::new())
}

/// [`find_album`], telling "Deezer has no such album" (`Ok(None)`) from "Deezer
/// couldn't be asked" (`Err`), and the same for its record.
#[allow(clippy::type_complexity, reason = "find_album's, with why there's no record")]
pub(crate) async fn find_album_checked(
    app: &AppState,
    artist: Option<&str>,
    title: &str,
) -> Result<Option<(Value, Result<Option<Value>, Unreachable>, Vec<AlbumTrack>)>, Unreachable> {
    let Some(best) = editions(app, artist, title).await?.into_iter().next() else { return Ok(None) };
    let id = best.get("id").and_then(Value::as_u64).unwrap_or(0).to_string();
    let full = deezer_checked(app, &format!("/album/{id}"), &[]).await;
    let tracks = full
        .as_ref()
        .ok()
        .and_then(|v| v.as_ref()?.pointer("/tracks/data")?.as_array())
        .map(|items| {
            items
                .iter()
                .enumerate()
                .filter_map(|(index, track)| {
                    Some(AlbumTrack {
                        position: track
                            .get("track_position")
                            .and_then(Value::as_u64)
                            .and_then(|p| u32::try_from(p).ok())
                            .unwrap_or_else(|| u32::try_from(index + 1).unwrap_or(1)),
                        title: str_at(track, "/title")?.to_owned(),
                        artist: str_at(track, "/artist/name").map(str::to_owned),
                        duration_secs: track
                            .get("duration")
                            .and_then(Value::as_u64)
                            .and_then(|d| u32::try_from(d).ok()),
                        deezer_id: track.get("id").and_then(Value::as_u64),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(Some((best, full, tracks)))
}

/// How alike two names must be to count as one despite a typo or two.
const NEAR_NAME: f32 = 0.9;

/// Words that make a listing a bigger edition than the plain album.
const BIGGER_EDITION: &[&str] = &["deluxe", "expanded", "anniversary", "bonus", "edition", "super", "collector"];

/// Whether Deezer's `listed` title is the album someone `asked` for, allowing typos,
/// accents and edition notes, but never swapping a plain album for a deluxe one: its
/// extra tracks would make every ordinary copy look incomplete.
fn same_album(listed: &str, asked: &str) -> bool {
    let bigger = |s: &str| {
        let folded = delune_core::text::fold(s);
        BIGGER_EDITION.iter().any(|w| folded.contains(w))
    };
    if bigger(listed) && !bigger(asked) {
        return false;
    }
    let (listed, asked) = (delune_resolve::query::strip_edition(listed), delune_resolve::query::strip_edition(asked));
    delune_core::text::similarity(&listed, &asked) >= NEAR_NAME
}

/// [`delune_core::text::similarity`] of the titles without editions, in hundredths,
/// for ranking.
fn closeness_score(listed: &str, wanted_title: &str) -> u32 {
    let score = delune_core::text::similarity(&delune_resolve::query::strip_edition(listed), wanted_title);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 100")]
    let hundredths = (score * 100.0).round() as u32;
    hundredths
}

/// The album's current tracklist, for numbering tracks added to it. Empty when unknown,
/// and for albums on several discs, whose positions start again on each.
pub async fn tracklist(app: &AppState, artist: Option<&str>, title: &str) -> Vec<delune_library::merge::ListedTrack> {
    let Some((best, _, _)) = find_album(app, artist, title).await else { return Vec::new() };
    let id = best.get("id").and_then(Value::as_u64).unwrap_or(0);
    tracklist_of(app, id).await.filter(|(_, discs)| *discs <= 1).map(|(tracks, _)| tracks).unwrap_or_default()
}

/// A Deezer album's whole tracklist, and how many discs it spans. `None` when it
/// couldn't be read.
pub(crate) async fn tracklist_of(app: &AppState, id: u64) -> Option<(Vec<delune_library::merge::ListedTrack>, u64)> {
    let found = deezer(app, &format!("/album/{id}/tracks"), &[("limit", "500")]).await;
    let items = found.as_ref().and_then(|v| v.get("data")?.as_array())?;
    let discs = items.iter().filter_map(|t| t.get("disk_number").and_then(Value::as_u64)).max().unwrap_or(1);
    let tracks = items
        .iter()
        .enumerate()
        .filter_map(|(index, track)| {
            Some(delune_library::merge::ListedTrack {
                position: track
                    .get("track_position")
                    .and_then(Value::as_u64)
                    .and_then(|p| u32::try_from(p).ok())
                    .unwrap_or_else(|| u32::try_from(index + 1).unwrap_or(1)),
                title: str_at(track, "/title")?.to_owned(),
            })
        })
        .collect();
    Some((tracks, discs))
}

#[derive(Debug, Deserialize)]
pub struct SearchParams {
    q: String,
    /// Search for exactly what was typed, without fixing typos.
    #[serde(default)]
    exact: bool,
}

/// `GET /api/v1/music/search?q=…`: artists and albums for a wishlist type-ahead.
///
/// When a typed word is in none of the names found, it may be a typo: the words are
/// corrected from those names and the library's ([`delune_resolve::correct`]). When
/// what was typed found nothing, or little and the correction much more, the
/// results are the correction's and `corrected_from` holds what was typed.
#[utoipa::path(
    get,
    operation_id = "music_search",
    path = "/api/v1/music/search",
    tag = "library",
    params(
        ("q" = String, Query, description = "What someone has typed so far"),
        ("exact" = Option<bool>, Query, description = "Don't fix typos: search for exactly this"),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::MusicSearch),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn search(State(app): State<AppState>, _user: CurrentUser, Query(params): Query<SearchParams>) -> Response {
    let query = params.q.trim();
    if query.chars().count() < 2 {
        return Json(MusicSearch::default()).into_response();
    }
    let (artists, albums) = catalogue(&app, query).await;
    if params.exact {
        return Json(MusicSearch { artists, albums, corrected_from: None }).into_response();
    }
    let mut names: Vec<String> = artists.iter().map(|a| a.name.clone()).collect();
    names.extend(albums.iter().map(|a| format!("{} {}", a.artist, a.title)));
    if !explains(query, &names) {
        names.extend(crate::library::known_names(&app).await.iter().cloned());
        if let Some(fixed) = delune_resolve::correct::correct(query, &names) {
            let found = artists.len() + albums.len();
            let (fixed_artists, fixed_albums) = catalogue(&app, &fixed).await;
            if better_fixed(found, fixed_artists.len() + fixed_albums.len()) {
                return Json(MusicSearch {
                    artists: fixed_artists,
                    albums: fixed_albums,
                    corrected_from: Some(query.to_owned()),
                })
                .into_response();
            }
        }
    }
    Json(MusicSearch { artists, albums, corrected_from: None }).into_response()
}

/// Fewer results than this is thin: a correction with many more replaces them.
const THIN: usize = 4;

/// Whether a correction's results should replace what was typed's: always when
/// nothing was found, and when little was and the correction finds at least twice
/// as much.
const fn better_fixed(found: usize, fixed: usize) -> bool {
    (found == 0 && fixed > 0) || (found < THIN && fixed >= 2 * found && fixed > found)
}

/// Whether every word typed is in the names found: if one isn't, it may be a typo.
fn explains(typed: &str, names: &[String]) -> bool {
    let found: std::collections::HashSet<String> = names.iter().flat_map(|n| delune_core::text::words(n)).collect();
    delune_core::text::words(typed).iter().all(|w| found.contains(w))
}

/// Typed words with their typos fixed, from what Deezer finds for them and the
/// library's names. `None` when nothing needs fixing or no fix is safe.
pub(crate) async fn correction(app: &AppState, typed: &str) -> Option<String> {
    let (artists, albums) = catalogue(app, typed).await;
    let mut names: Vec<String> = artists.iter().map(|a| a.name.clone()).collect();
    names.extend(albums.iter().map(|a| format!("{} {}", a.artist, a.title)));
    names.extend(crate::library::known_names(app).await.iter().cloned());
    delune_resolve::correct::correct(typed, &names).filter(|fixed| !fixed.eq_ignore_ascii_case(typed))
}

/// Artists and albums on Deezer for some words, best first.
async fn catalogue(app: &AppState, query: &str) -> (Vec<ArtistHit>, Vec<AlbumHit>) {
    // Both lists at once: people type an artist as often as an album.
    // Deezer's own order buries well-known acts under same-named obscure ones, so ask
    // for plenty and rank them by how many people follow them.
    let (artist_query, album_query) = ([("q", query), ("limit", "25")], [("q", query), ("limit", "12")]);
    let (artists, albums) =
        tokio::join!(deezer(app, "/search/artist", &artist_query), deezer(app, "/search/album", &album_query),);
    let artists = artists
        .as_ref()
        .and_then(|v| v.get("data")?.as_array())
        .map(|items| {
            let mut hits = items
                .iter()
                .filter_map(|a| {
                    Some(ArtistHit {
                        name: str_at(a, "/name")?.to_owned(),
                        picture: str_at(a, "/picture_medium").map(str::to_owned),
                        listeners: a.get("nb_fan").and_then(Value::as_u64),
                    })
                })
                .collect::<Vec<_>>();
            // Closest name first, and among equally close ones the one most people follow.
            hits.sort_by_key(|hit| (closeness(&hit.name, query), std::cmp::Reverse(hit.listeners.unwrap_or(0))));
            hits.truncate(5);
            hits
        })
        .unwrap_or_default();
    let albums = albums
        .as_ref()
        .and_then(|v| v.get("data")?.as_array())
        .map(|items| {
            let mut seen = std::collections::HashSet::new();
            items
                .iter()
                .filter_map(|album| {
                    let title = str_at(album, "/title")?.to_owned();
                    let artist = str_at(album, "/artist/name")?.to_owned();
                    // Deezer lists the same album once per market; one of each will do.
                    if !seen.insert((normalize(&artist), normalize(&title))) {
                        return None;
                    }
                    Some(AlbumHit {
                        title,
                        artist,
                        year: None,
                        cover: str_at(album, "/cover_medium").map(str::to_owned),
                        track_count: album.get("nb_tracks").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
                    })
                })
                .take(8)
                .collect()
        })
        .unwrap_or_default();
    (artists, albums)
}

/// How close a name is to what someone typed: 0 the same, 1 starts with it, 2 contains
/// it, 3 anything else. Ties are broken by followers, so "Burial" finds the Burial.
fn closeness(name: &str, typed: &str) -> u8 {
    let (name, typed) = (normalize(name), normalize(typed));
    if names_match(&name, &typed) {
        0
    } else if name.starts_with(&typed) {
        1
    } else if name.contains(&typed) {
        2
    } else {
        3
    }
}

/// `GET /api/v1/music/lyrics?artist=…&title=…`: words for a song, from LRCLIB.
#[utoipa::path(
    get,
    operation_id = "music_lyrics",
    path = "/api/v1/music/lyrics",
    tag = "library",
    params(
        ("artist" = String, Query, description = "The track artist"),
        ("title" = String, Query, description = "The track title"),
        ("duration_secs" = Option<u32>, Query, description = "Its length, to pick the right version"),
    ),
    responses(
        (status = 200, description = "OK", body = crate::music::Words),
        (status = 404, description = "No lyrics for that song", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn lyrics(State(app): State<AppState>, _user: CurrentUser, Query(params): Query<LyricsParams>) -> Response {
    let found =
        crate::finishing::lyrics_for(&app.music_http, &params.title, &params.artist, params.duration_secs).await;
    match found {
        Some(lyrics) => Json(Words { synced: lyrics.synced, plain: lyrics.plain }).into_response(),
        None => error(StatusCode::NOT_FOUND, "no-lyrics", "LRCLIB doesn't have this one."),
    }
}

/// `GET /api/v1/music/lyrics`
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct Words {
    /// LRC, with timings.
    pub synced: Option<String>,
    pub plain: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(title: &str, track_count: u32) -> LibraryAlbum {
        LibraryAlbum { id: "al-1".into(), title: title.into(), year: None, track_count }
    }

    /// The artist page marks releases "In your library" by the shared table
    /// (fixtures/matching/albums.json), like every other album match.
    #[test]
    fn the_artist_page_follows_the_shared_album_table() {
        #[derive(serde::Deserialize)]
        struct Side {
            artist: String,
            title: String,
        }
        #[derive(serde::Deserialize)]
        struct Case {
            id: String,
            a: Side,
            b: Side,
            same: bool,
        }
        #[derive(serde::Deserialize)]
        struct Table {
            cases: Vec<Case>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/albums.json");
        let table: Table = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let wrong: Vec<String> = table
            .cases
            .iter()
            .filter(|c| {
                let marked = same_artist(Some(&c.b.artist), &c.a.artist)
                    && owns_release(&[held(&c.b.title, 10)], &c.a.title, "album");
                // The artist page ignores a leading "The" in a title, as main did.
                marked != (c.same || c.id == "title-the")
            })
            .map(|c| format!("{}: {:?}/{:?} vs {:?}/{:?}", c.id, c.a.artist, c.a.title, c.b.artist, c.b.title))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn a_single_in_the_library_is_not_the_album_named_after_it() {
        assert!(!owns_release(&[held("Glass Hours", 1)], "Glass Hours", "album"));
        assert!(owns_release(&[held("Glass Hours", 1)], "Glass Hours - Single", "single"));
        assert!(owns_release(&[held("Glass Hours", 12)], "Glass Hours", "album"));
        assert!(owns_release(&[held("Glass Hours", 0)], "Glass Hours", "album"), "a count nobody knows");
        assert!(owns_release(&[held("The End", 9)], "End", "album"), "a leading \"The\" doesn't count, as on main");
        assert!(owns_release(&[held("Glass Hours", 9)], "The Glass Hours", "album"));
        assert!(owns_release(&[held("A Glass Hour", 9)], "glass hour", "album"));
        assert!(owns_release(&[held("An Hour", 9)], "Hour", "album"));
        assert!(!owns_release(&[held("Theory", 9)], "Ory", "album"), "only a whole word");
        assert!(!owns_release(&[held("The End (Live)", 9)], "End", "album"));
        assert!(!owns_release(&[held("?!", 9)], "...", "album"));
    }

    #[test]
    fn deezer_quota_and_busy_answers_are_asked_again() {
        let quota = serde_json::json!({"error": {"type": "Exception", "message": "Quota limit exceeded", "code": 4}});
        let busy = serde_json::json!({"error": {"code": 700}});
        let none = serde_json::json!({"error": {"type": "DataException", "message": "no data", "code": 800}});
        assert_eq!(answer(Some(quota)), Answer::TryAgain);
        assert_eq!(answer(Some(busy)), Answer::TryAgain);
        assert_eq!(answer(None), Answer::TryAgain, "the network failed");
        assert_eq!(answer(Some(none)), Answer::Nothing);
        assert_eq!(answer(Some(serde_json::json!({"data": []}))), Answer::Found(serde_json::json!({"data": []})));
    }

    #[tokio::test]
    async fn a_quota_error_is_retried_until_deezer_answers() {
        let quota = serde_json::json!({"error": {"code": 4}});
        let asked = std::cell::Cell::new(0);
        let found = with_retries(|| {
            asked.set(asked.get() + 1);
            let answer = if asked.get() < 3 { quota.clone() } else { serde_json::json!({"id": 1}) };
            async move { Some(answer) }
        })
        .await;
        assert_eq!(found, Ok(Some(serde_json::json!({"id": 1}))));
        assert_eq!(asked.get(), 3);

        asked.set(0);
        let never = with_retries(|| {
            asked.set(asked.get() + 1);
            let quota = quota.clone();
            async move { Some(quota) }
        })
        .await;
        assert_eq!(never, Err(Unreachable), "a lookup that never got through isn't \"nothing there\"");
        assert_eq!(asked.get(), DEEZER_TRIES);
        let unknown = with_retries(|| async { Some(serde_json::json!({"error": {"code": 800}})) }).await;
        assert_eq!(unknown, Ok(None));
    }

    #[tokio::test]
    async fn deezer_requests_wait_their_turn() {
        let started = Instant::now();
        for _ in 0..4 {
            deezer_turn().await;
        }
        assert!(started.elapsed() >= DEEZER_GAP * 3, "{:?}", started.elapsed());
    }

    /// A check of the whole library doesn't hold up what someone is waiting for.
    #[tokio::test]
    async fn unhurried_requests_let_everyone_else_go_first() {
        let went = std::sync::Mutex::new(0);
        let turn = || async {
            deezer_turn().await;
            let mut went = went.lock().unwrap();
            *went += 1;
            *went
        };
        let searches = futures_util::future::join_all((0..40).map(|_| turn()));
        let (_, check) = tokio::join!(searches, unhurried(turn()));
        assert_eq!(check, 41, "after everyone who was waiting");
    }

    #[test]
    fn reads_deezer_shapes() {
        let album = serde_json::json!({"title": "Untrue", "release_date": "2007-11-05", "cover_medium": "u"});
        assert_eq!(str_at(&album, "/title"), Some("Untrue"));
        assert_eq!(year_of(str_at(&album, "/release_date")), Some(2007));
        assert_eq!(year_of(Some("nope")), None);
    }

    #[test]
    fn a_correction_replaces_nothing_or_little() {
        assert!(better_fixed(0, 3), "nothing found");
        assert!(better_fixed(1, 6), "thin, and the fix finds much more");
        assert!(!better_fixed(1, 1), "no better");
        assert!(!better_fixed(5, 20), "plenty found as typed");
        assert!(!better_fixed(0, 0));
    }

    #[test]
    fn a_word_in_no_name_found_may_be_a_typo() {
        let names = ["Radiohead".to_owned(), "Radiohead OK Computer".to_owned()];
        assert!(explains("radiohead ok computer", &names));
        assert!(!explains("radiohed", &names));
    }

    #[test]
    fn lookups_allow_typos_but_never_a_bigger_edition() {
        assert!(same_album("OK Computer", "OK Computr"));
        assert!(same_album("Homogenic", "Homogénic"));
        assert!(same_album("Discovery (Deluxe)", "Discovery Deluxe Edition"));
        assert!(!same_album("Discovery (Deluxe)", "Discovery"), "a plain album never gets the deluxe tracklist");
        assert!(!same_album("Kid A", "Kid B"));
    }

    #[test]
    fn the_best_known_artist_wins() {
        let mut hits = [
            ArtistHit { name: "Burial Hex".into(), picture: None, listeners: Some(900) },
            ArtistHit { name: "Burial".into(), picture: None, listeners: Some(400_000) },
            ArtistHit { name: "Burial".into(), picture: None, listeners: Some(12) },
            ArtistHit { name: "The Burial".into(), picture: None, listeners: Some(5_000) },
        ];

        hits.sort_by_key(|hit| (closeness(&hit.name, "burial"), std::cmp::Reverse(hit.listeners.unwrap_or(0))));
        let order: Vec<_> = hits.iter().map(|hit| (hit.name.as_str(), hit.listeners)).collect();
        assert_eq!(order[0], ("Burial", Some(400_000)), "the one most people follow comes first");
        assert_eq!(order[1], ("The Burial", Some(5_000)), "a leading “the” still counts as the same name");
        assert_eq!(order[2], ("Burial", Some(12)));
        assert_eq!(order[3].0, "Burial Hex", "a different name comes last however close it looks");
    }
}
