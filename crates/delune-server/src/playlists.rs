//! A playlist, as the albums its songs are on.
//!
//! delune gets whole albums, never single songs pulled out of them, so a pasted
//! playlist (Spotify, Deezer or Apple Music) becomes a list of albums: each song's
//! album found on Deezer, each album listed once, with the playlist's songs on it
//! and whether the library has it already. Clients then start an album hunt for
//! each one they want. A song that's out as a single and on an album counts as the
//! album's.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, LibraryState, PlaylistAlbum, PlaylistAlbums, ResolvedLink, ResolvedTrack};
use delune_resolve::EntityKind;
use serde::Deserialize;
use serde_json::Value;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::artwork::{names_match, normalize};

/// Songs looked up one by one, at most, so a huge playlist answers in reasonable time.
const MAX_LOOKUPS: usize = 500;

#[derive(Debug, Deserialize)]
pub struct AlbumsParams {
    url: String,
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Read a pasted playlist link: the playlist, and a key that names it however the
/// link was written (the service and its id), so pasting it again finds the same one.
pub(crate) async fn read(app: &AppState, url: &str) -> Result<(String, ResolvedLink), Box<Response>> {
    let fail = |status, code: &str, message: &str| Box::new(error(status, code, message));
    let delune_resolve::Query::Link(parsed) = delune_resolve::classify(url) else {
        return Err(fail(StatusCode::BAD_REQUEST, "not-a-link", "Paste a link to a playlist."));
    };
    let key = match &parsed {
        delune_resolve::Parsed::Link(link) => format!("{}/{:?}/{}", link.provider.name(), link.kind, link.id),
        delune_resolve::Parsed::ShortLink { url, .. } => url.trim().to_owned(),
    };
    let link = match app.resolver.resolve(&parsed).await {
        Ok(link) => link,
        Err(delune_resolve::ResolveError::Unsupported(message)) => {
            return Err(fail(StatusCode::BAD_REQUEST, "unsupported", &message));
        }
        Err(e) => {
            return Err(fail(StatusCode::NOT_FOUND, "link-unresolved", &format!("Couldn't read that playlist: {e}.")));
        }
    };
    if link.kind != EntityKind::Playlist {
        return Err(fail(StatusCode::BAD_REQUEST, "not-a-playlist", "That's not a playlist."));
    }
    Ok((key, link))
}

/// The first of a song's artists: "Daft Punk, Pharrell Williams" is Daft Punk's.
/// Only commas separate them; "Simon & Garfunkel" is one act.
pub(crate) fn lead_artist(artist: Option<&str>) -> Option<&str> {
    artist.and_then(|a| a.split(',').next()).map(str::trim).filter(|a| !a.is_empty())
}

/// An album found for some of the playlist's songs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    id: Option<u64>,
    artist: String,
    album: String,
    year: Option<u16>,
    cover: Option<String>,
    track_count: Option<u32>,
    /// A single (or one named after the song), which an album with the song beats.
    single: bool,
}

/// Whether a release is the song's own single: "Archangel", "Archangel - Single",
/// "Archangel (EP)".
pub(crate) fn named_for(release: &str, song: &str) -> bool {
    let (release, song) = (normalize(release), normalize(song));
    // `normalize` drops spaces and punctuation: "Archangel - Single" is "archangelsingle".
    [Some(release.as_str()), release.strip_suffix("single"), release.strip_suffix("ep")]
        .into_iter()
        .flatten()
        .any(|r| names_match(r, &song))
}

/// The album a song is on, from Deezer's track search: the same title by the same
/// artist, preferring an album over the song's single, then an exact title.
fn pick_track_album(results: &Value, title: &str, artist: Option<&str>) -> Option<Found> {
    let wanted = normalize(title);
    let wanted_artist = artist.map(normalize);
    let items = results.get("data")?.as_array()?;
    let fits = |t: &&Value| {
        let title_ok = t.get("title").and_then(Value::as_str).is_some_and(|n| names_match(&normalize(n), &wanted));
        let artist_ok = wanted_artist.as_ref().is_none_or(|a| {
            t.pointer("/artist/name").and_then(Value::as_str).is_some_and(|n| names_match(&normalize(n), a))
        });
        title_ok && artist_ok
    };
    let exact = |t: &Value| t.get("title").and_then(Value::as_str).is_some_and(|n| normalize(n) == wanted);
    let single = |t: &Value| t.pointer("/album/title").and_then(Value::as_str).is_none_or(|a| named_for(a, title));
    // `min_by_key` keeps the first of equals, so Deezer's order breaks ties.
    let best = items.iter().filter(fits).min_by_key(|t| (single(t), !exact(t)))?;
    let album = best.get("album")?;
    Some(Found {
        id: album.get("id").and_then(Value::as_u64),
        artist: best.pointer("/artist/name").and_then(Value::as_str)?.to_owned(),
        album: album.get("title").and_then(Value::as_str)?.to_owned(),
        year: None,
        cover: album.get("cover_medium").and_then(Value::as_str).map(str::to_owned),
        track_count: None,
        single: single(best),
    })
}

/// The album a single's song is on, given Deezer's track search for it. The single
/// stands only when Deezer answered and has the song on no album. When Deezer
/// couldn't be asked, the song is left unmatched rather than getting a single, so
/// nobody ends up with one song where they wanted the album.
fn album_with(single: Found, search: Result<Option<Value>, crate::music::Unreachable>, title: &str) -> Option<Found> {
    let results = search.ok()?;
    let on_album = results.and_then(|r| pick_track_album(&r, title, Some(&single.artist)));
    Some(on_album.filter(|a| !a.single).unwrap_or(single))
}

/// What the album search found for an album the playlist's service named.
fn from_album(best: &Value, full: Option<&Value>) -> Option<Found> {
    let text = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_str).map(str::to_owned);
    Some(Found {
        id: best.get("id").and_then(Value::as_u64),
        artist: text(best, "/artist/name")?,
        album: text(best, "/title")?,
        year: full
            .and_then(|f| f.get("release_date"))
            .and_then(Value::as_str)
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse().ok()),
        cover: text(best, "/cover_medium"),
        track_count: best.get("nb_tracks").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
        single: best.get("record_type").and_then(Value::as_str) == Some("single"),
    })
}

/// One entry per album, in the order the playlist first reaches each, with the
/// playlist's songs on it.
fn group(found: Vec<(ResolvedTrack, Option<Found>)>) -> (Vec<(Found, Vec<String>)>, Vec<ResolvedTrack>) {
    let mut albums: Vec<(Found, Vec<String>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut unmatched = Vec::new();
    for (track, album) in found {
        let Some(album) = album else {
            unmatched.push(track);
            continue;
        };
        let key = album.id.map_or_else(
            || format!("{}\u{1f}{}", normalize(&album.artist), normalize(&album.album)),
            |id| id.to_string(),
        );
        if let Some(&i) = index.get(&key) {
            albums[i].1.push(track.title);
        } else {
            index.insert(key, albums.len());
            albums.push((album, vec![track.title]));
        }
    }
    (albums, unmatched)
}

/// `GET /api/v1/playlists/albums?url=…`: the albums a playlist's songs are on.
#[utoipa::path(
    get,
    operation_id = "playlists_albums",
    path = "/api/v1/playlists/albums",
    tag = "hunts",
    params(("url" = String, Query, description = "A Spotify, Deezer or Apple Music playlist link")),
    responses(
        (status = 200, description = "OK", body = delune_core::api::PlaylistAlbums),
        (status = 400, description = "Not a playlist", body = delune_core::api::ApiError),
        (status = 404, description = "Couldn't be read", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn albums(State(app): State<AppState>, user: CurrentUser, Query(params): Query<AlbumsParams>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search, "search") {
        return denied;
    }
    let link = match read(&app, &params.url).await {
        Ok((_, link)) => link,
        Err(response) => return *response,
    };
    let songs = u32::try_from(link.tracks.len()).unwrap_or(u32::MAX);

    // Songs whose service names their album need one lookup per album, not per song.
    let mut by_album: HashMap<(String, String), Option<Found>> = HashMap::new();
    let mut found = Vec::new();
    let mut lookups = 0usize;
    for track in link.tracks {
        let artist = lead_artist(track.artist.as_deref()).map(str::to_owned);
        let named = match (&track.album, &artist) {
            (Some(album), Some(artist)) => {
                let key = (normalize(artist), normalize(album));
                if let Some(known) = by_album.get(&key) {
                    known.clone()
                } else {
                    let hit = crate::music::find_album(&app, Some(artist), album)
                        .await
                        .and_then(|(best, full, _)| from_album(&best, full.as_ref()));
                    by_album.insert(key, hit.clone());
                    hit
                }
            }
            _ if lookups < MAX_LOOKUPS => {
                lookups += 1;
                let query = match &artist {
                    Some(a) => format!("artist:\"{a}\" track:\"{}\"", track.title),
                    None => track.title.clone(),
                };
                let results =
                    crate::music::deezer(&app, "/search/track", &[("q", query.as_str()), ("limit", "10")]).await;
                results.and_then(|r| pick_track_album(&r, &track.title, artist.as_deref()))
            }
            _ => None,
        };
        // The service named the song's single: look for an album with it on.
        let album = match named {
            Some(single) if (single.single || named_for(&single.album, &track.title)) && lookups < MAX_LOOKUPS => {
                lookups += 1;
                let query = format!("artist:\"{}\" track:\"{}\"", single.artist, track.title);
                let results =
                    crate::music::deezer_checked(&app, "/search/track", &[("q", query.as_str()), ("limit", "25")])
                        .await;
                album_with(single, results, &track.title)
            }
            other => other,
        };
        found.push((track, album));
    }

    let (grouped, unmatched) = group(found);
    let mut albums = Vec::with_capacity(grouped.len());
    for (album, songs) in grouped {
        let owned = crate::library::lookup(&app, Some(&album.artist), &album.album, None).await;
        albums.push(PlaylistAlbum {
            in_library: crate::library::has_whole(&owned, &[], album.track_count),
            owned_tracks: if owned.state == LibraryState::InLibrary {
                u32::try_from(owned.tracks.len()).unwrap_or(u32::MAX)
            } else {
                0
            },
            artist: album.artist,
            album: album.album,
            year: album.year,
            cover: album.cover,
            deezer_id: album.id,
            track_count: album.track_count,
            songs,
        });
    }
    Json(PlaylistAlbums { provider: link.provider, title: link.title, albums, unmatched, songs }).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track(title: &str) -> ResolvedTrack {
        ResolvedTrack { title: title.into(), artist: Some("Pink Floyd".into()), album: None, duration_secs: None }
    }

    fn album(id: Option<u64>, name: &str) -> Found {
        Found {
            id,
            artist: "Pink Floyd".into(),
            album: name.into(),
            year: None,
            cover: None,
            track_count: None,
            single: false,
        }
    }

    #[test]
    fn songs_on_one_album_make_one_entry_in_playlist_order() {
        let (albums, unmatched) = group(vec![
            (track("Time"), Some(album(Some(1), "The Dark Side of the Moon"))),
            (track("Dogs"), Some(album(Some(2), "Animals"))),
            (track("Money"), Some(album(Some(1), "The Dark Side of the Moon"))),
            (track("Lost"), None),
            (track("Sheep"), Some(album(None, "Animals (2018 Remix)"))),
        ]);
        let names: Vec<_> = albums.iter().map(|(a, songs)| (a.album.as_str(), songs.len())).collect();
        assert_eq!(names, [("The Dark Side of the Moon", 2), ("Animals", 1), ("Animals (2018 Remix)", 1)]);
        assert_eq!(albums[0].1, ["Time", "Money"]);
        assert_eq!(unmatched.len(), 1);
    }

    #[test]
    fn a_song_is_found_on_its_own_artists_album() {
        let results = json!({"data": [
            {"title": "Time (Live)", "artist": {"name": "Pink Floyd"}, "album": {"id": 9, "title": "Pulse"}},
            {"title": "Time", "artist": {"name": "Hans Zimmer"}, "album": {"id": 8, "title": "Inception"}},
            {"title": "Time", "artist": {"name": "Pink Floyd"}, "album": {"id": 7, "title": "The Dark Side of the Moon", "cover_medium": "c"}}
        ]});
        let found = pick_track_album(&results, "Time", Some("Pink Floyd")).unwrap();
        assert_eq!(found.id, Some(7));
        assert_eq!(found.album, "The Dark Side of the Moon");
        assert_eq!(found.cover.as_deref(), Some("c"));
        assert!(pick_track_album(&results, "Breathe", Some("Pink Floyd")).is_none());
    }

    #[test]
    fn a_song_on_a_single_and_an_album_is_the_albums() {
        let results = json!({"data": [
            {"title": "Archangel", "artist": {"name": "Burial"}, "album": {"id": 1, "title": "Archangel - Single"}},
            {"title": "Archangel", "artist": {"name": "Burial"}, "album": {"id": 2, "title": "Untrue"}}
        ]});
        let found = pick_track_album(&results, "Archangel", Some("Burial")).unwrap();
        assert_eq!((found.id, found.single), (Some(2), false));

        let only_single = json!({"data": [
            {"title": "Archangel", "artist": {"name": "Burial"}, "album": {"id": 1, "title": "Archangel (EP)"}}
        ]});
        let found = pick_track_album(&only_single, "Archangel", Some("Burial")).unwrap();
        assert_eq!((found.id, found.single), (Some(1), true), "a single is still better than nothing");

        assert!(named_for("Archangel - Single", "Archangel") && named_for("ARCHANGEL", "Archangel"));
        assert!(!named_for("Untrue", "Archangel"));
        let single = json!({"id": 1, "title": "Archangel", "artist": {"name": "Burial"}, "record_type": "single"});
        assert!(from_album(&single, None).unwrap().single);
    }

    #[test]
    fn a_single_stands_only_when_deezer_said_there_is_no_album() {
        let single = || Found { single: true, ..album(Some(1), "Time - Single") };
        let on_album = json!({"data": [
            {"title": "Time", "artist": {"name": "Pink Floyd"}, "album": {"id": 7, "title": "The Dark Side of the Moon"}}
        ]});
        let found = album_with(single(), Ok(Some(on_album)), "Time").unwrap();
        assert_eq!(found.id, Some(7));
        assert_eq!(album_with(single(), Ok(Some(json!({"data": []}))), "Time"), Some(single()));
        assert_eq!(album_with(single(), Ok(None), "Time"), Some(single()));
        assert_eq!(album_with(single(), Err(crate::music::Unreachable), "Time"), None, "unmatched, not a single");
    }

    #[test]
    fn the_first_of_several_artists_leads() {
        assert_eq!(lead_artist(Some("Daft Punk, Pharrell Williams")), Some("Daft Punk"));
        assert_eq!(lead_artist(Some("Simon & Garfunkel")), Some("Simon & Garfunkel"));
        assert_eq!(lead_artist(None), None);
    }
}
