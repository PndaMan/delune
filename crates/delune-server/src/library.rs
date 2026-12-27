//! "Is this already in my library?"
//!
//! Search results and release views ask about each album they show. We search
//! Navidrome for the album title, accept only a match whose title and artist agree
//! (the same rules as artwork matching), and return the tracks the library holds so
//! clients can say "In your library" or "3 tracks missing".
//!
//! Answers are cached briefly: a results page asks about the same album many times.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Query, State},
};
use delune_core::api::{HuntTrack, LibraryMatch, LibraryState, LibraryTrack};
use delune_core::{Codec, Quality};
use delune_navidrome::{AlbumWithSongs, Song};
use serde::Deserialize;

use crate::AppState;
use crate::artwork::{album_forms, clean_names, normalize, without_edition};

const CACHE_FOR: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct LibraryCache {
    entries: Mutex<HashMap<String, (Instant, LibraryMatch)>>,
    /// The library's artists and albums, for fixing typos in searches.
    names: Mutex<Option<(Instant, std::sync::Arc<Vec<String>>)>>,
    /// Held while the names are read, so concurrent searches share one read.
    reading_names: tokio::sync::Mutex<()>,
}

impl LibraryCache {
    fn get(&self, key: &str) -> Option<LibraryMatch> {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.get(key).filter(|(at, _)| at.elapsed() < CACHE_FOR).map(|(_, m)| m.clone())
    }

    fn put(&self, key: String, value: LibraryMatch) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if entries.len() > 2_000 {
            entries.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
        }
        entries.insert(key, (Instant::now(), value));
    }

    /// Forget everything, e.g. after an import changed the library.
    pub fn clear(&self) {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).clear();
        *self.names.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// How long the library's names are kept before they're read again.
const NAMES_FOR: Duration = Duration::from_secs(30 * 60);
/// Albums read per request, and the most read in all, for the names.
const NAMES_PAGE: u32 = 500;
const NAMES_MOST: u32 = 20_000;

/// Every artist in the library, and each album as "artist album", for fixing
/// typos in what people search for. Read from Navidrome at most every half hour;
/// past that, searches get the last names at once while fresh ones are read.
pub async fn known_names(app: &AppState) -> std::sync::Arc<Vec<String>> {
    let cached = app.library_cache.names.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match cached {
        Some((at, names)) if at.elapsed() < NAMES_FOR => names,
        Some((_, names)) => {
            let app = app.clone();
            tokio::spawn(async move { read_names(&app).await });
            names
        }
        None => read_names(app).await,
    }
}

/// Read the names from Navidrome, once however many ask at the same time.
async fn read_names(app: &AppState) -> std::sync::Arc<Vec<String>> {
    let _reading = app.library_cache.reading_names.lock().await;
    // Someone else may have just read them.
    let cached = app.library_cache.names.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some((at, names)) = cached
        && at.elapsed() < NAMES_FOR
    {
        return names;
    }
    let Some(navidrome) = &app.navidrome else { return std::sync::Arc::default() };
    let mut artists: Vec<String> = Vec::new();
    let mut albums: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut offset = 0;
    while offset < NAMES_MOST {
        let Ok(page) = navidrome.albums(offset, NAMES_PAGE).await else { break };
        for album in &page {
            let artist = album.artist.as_deref().unwrap_or_default().trim();
            if !artist.is_empty() && seen.insert(artist.to_owned()) {
                artists.push(artist.to_owned());
            }
            albums.push(format!("{artist} {}", album.name.trim()).trim().to_owned());
        }
        if u32::try_from(page.len()).unwrap_or(u32::MAX) < NAMES_PAGE {
            break;
        }
        offset += NAMES_PAGE;
    }
    artists.extend(albums);
    let names = std::sync::Arc::new(artists);
    *app.library_cache.names.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), names.clone()));
    names
}

#[derive(Debug, Deserialize)]
pub struct AlbumParams {
    artist: Option<String>,
    album: String,
    context: Option<String>,
}

fn unknown() -> LibraryMatch {
    LibraryMatch {
        state: LibraryState::Unknown,
        album: None,
        artist: None,
        year: None,
        tracks: vec![],
        quality_label: None,
        quality: None,
        navidrome_link: None,
    }
}

/// `GET /api/v1/library/album?artist=…&album=…&context=…`
#[utoipa::path(
    get,
    operation_id = "library_album",
    path = "/api/v1/library/album",
    tag = "library",
    params(
        ("artist" = Option<String>, Query),
        ("album" = String, Query),
        ("context" = Option<String>, Query, description = "What was searched for"),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::LibraryMatch),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn album(State(app): State<AppState>, Query(params): Query<AlbumParams>) -> Json<LibraryMatch> {
    Json(lookup(&app, params.artist.as_deref(), &params.album, params.context.as_deref()).await)
}

/// Whether the library has an album, from a folder's artist and title as shared.
pub async fn lookup(app: &AppState, artist: Option<&str>, album: &str, context: Option<&str>) -> LibraryMatch {
    let Some(navidrome) = &app.navidrome else { return unknown() };
    let written = album;
    let (artist, album) = clean_names(artist, album);
    if album.is_empty() {
        return unknown();
    }
    let forms = album_forms(written, &album);
    let key = cache_key(artist.as_deref(), &album, context);
    if let Some(hit) = app.library_cache.get(&key) {
        return hit;
    }

    // The library listing first: one lookup in memory instead of a Navidrome search per row.
    let listed = crate::explore::shelves::library_now(app).and_then(|index| {
        forms.iter().find_map(|album| index.matching(artist.as_deref(), album, context)).map(|a| a.id.clone())
    });
    let matched = match listed {
        Some(id) => Some(id),
        // Not listed, or no listing yet: Navidrome's search also knows albums imported since.
        None => match navidrome.search(&without_edition(&forms[0]), 20, 0).await {
            Ok(found) => found
                .album
                .into_iter()
                .find(|candidate| forms.iter().any(|album| same_album(artist.as_deref(), album, context, candidate)))
                .map(|candidate| candidate.id),
            Err(error) => {
                tracing::debug!(%error, "library check failed");
                return unknown();
            }
        },
    };

    let result = match matched {
        None => LibraryMatch { state: LibraryState::NotInLibrary, ..unknown() },
        Some(id) => match navidrome.album(&id).await {
            Ok(full) => LibraryMatch {
                navidrome_link: album_link(crate::server_settings::navidrome_url(app), &full.id),
                ..describe(&full)
            },
            Err(_) => unknown(),
        },
    };
    app.library_cache.put(key, result.clone());
    result
}

/// Check a library album someone aims a download at ([`TargetAlbum`]): deny by
/// default. Only people who may download can aim at one, since its tracks then take
/// that album's tags; and it must be an album the library has. The answer holds the
/// library's own names.
///
/// # Errors
///
/// A 403 for someone who may not download, a 400 for an album the library doesn't have
/// (or can't say it has).
///
/// [`TargetAlbum`]: delune_core::api::TargetAlbum
pub async fn check_target(
    app: &AppState,
    user: &crate::accounts::CurrentUser,
    target: Option<delune_core::api::TargetAlbum>,
) -> Result<Option<delune_core::api::TargetAlbum>, Box<axum::response::Response>> {
    let Some(target) = target else { return Ok(None) };
    if let Some(denied) = user.refuse_unless(|p| p.download, "add songs to a library album") {
        return Err(Box::new(denied));
    }
    Ok(Some(in_library(app, &target).await.ok_or_else(|| Box::new(not_in_library()))?))
}

/// The library's own names for `target`, when the library has it.
pub async fn in_library(
    app: &AppState,
    target: &delune_core::api::TargetAlbum,
) -> Option<delune_core::api::TargetAlbum> {
    let (artist, album) = (target.artist.trim(), target.album.trim());
    if artist.is_empty() || album.is_empty() {
        return None;
    }
    let found = lookup(app, Some(artist), album, None).await;
    if found.state != LibraryState::InLibrary {
        return None;
    }
    Some(delune_core::api::TargetAlbum {
        artist: found.artist.unwrap_or_else(|| artist.to_owned()),
        album: found.album.unwrap_or_else(|| album.to_owned()),
    })
}

fn not_in_library() -> axum::response::Response {
    use axum::response::IntoResponse as _;
    let body = delune_core::api::ApiError::new("not-in-library", "That album isn't in your library.");
    (axum::http::StatusCode::BAD_REQUEST, Json(body)).into_response()
}

/// Whether a library album Navidrome found is the album a result names. Without an
/// artist, the library album's artist must be in `context` (what was searched for).
fn same_album(artist: Option<&str>, album: &str, context: Option<&str>, found: &delune_navidrome::Album) -> bool {
    use delune_core::album_match::{AlbumName, artist_key, same_album, title_key};
    let found_artist = found.artist.as_deref().unwrap_or_default();
    if let Some(artist) = artist {
        return same_album(
            &AlbumName { artist: Some(artist), title: album, ..AlbumName::default() },
            &AlbumName { artist: Some(found_artist), title: &found.name, ..AlbumName::default() },
        );
    }
    let who = artist_key(found_artist);
    title_key(album) == title_key(&found.name)
        && who.len() >= 3
        && context.is_some_and(|c| artist_key(c).contains(&who))
}

fn cache_key(artist: Option<&str>, album: &str, context: Option<&str>) -> String {
    format!("{}\u{1f}{}\u{1f}{}", normalize(artist.unwrap_or("")), normalize(album), normalize(context.unwrap_or("")))
}

/// Pretend Navidrome answered `found` for this album, for tests.
#[cfg(test)]
pub fn remember(app: &AppState, artist: &str, album: &str, found: LibraryMatch) {
    let (artist, album) = clean_names(Some(artist), album);
    app.library_cache.put(cache_key(artist.as_deref(), &album, None), found);
}

/// Whether the library has every track of an album, so getting it again would add
/// nothing. Goes by the tracklist when there is one, else by `track_count`; with
/// neither, finding the album is enough.
#[must_use]
pub fn has_whole(found: &LibraryMatch, tracks: &[HuntTrack], track_count: Option<u32>) -> bool {
    holds(found, tracks, track_count, delune_core::song_match::ALL_TIERS)
}

/// [`has_whole`], trying only these tiers of [`song_match`](delune_core::song_match::song_match).
fn holds(found: &LibraryMatch, tracks: &[HuntTrack], track_count: Option<u32>, tiers: &[u8]) -> bool {
    use delune_core::song_match::{loose_words, song_key, song_match};
    if found.state != LibraryState::InLibrary {
        return false;
    }
    if !tracks.is_empty() {
        // Each library song stands for one track: "Intro" once doesn't hold both discs' intros.
        // The closest match wins, whichever track comes first: every exact match is made
        // before any tolerant one. A tag-less "Velvet Harbor - Glass Hours" is "Glass Hours".
        let artists = [found.artist.as_deref().unwrap_or_default()];
        let wanted: Vec<&str> = tracks
            .iter()
            .map(|t| t.title.as_str())
            .filter(|t| !song_key(t).is_empty() || !loose_words(t).is_empty())
            .collect();
        let mut used = vec![false; found.tracks.len()];
        let mut held = vec![false; wanted.len()];
        let mut levels = tiers.to_vec();
        levels.sort_unstable();
        for level in levels {
            for (w, title) in wanted.iter().enumerate() {
                if held[w] {
                    continue;
                }
                let at = found
                    .tracks
                    .iter()
                    .enumerate()
                    .position(|(i, h)| !used[i] && song_match(title, &h.title, &artists, &[level]) == level);
                if let Some(i) = at {
                    used[i] = true;
                    held[w] = true;
                }
            }
        }
        return held.iter().all(|&h| h);
    }
    track_count.is_none_or(|n| found.tracks.len() >= usize::try_from(n).unwrap_or(usize::MAX))
}

/// Whether the library's copy is at least `wanted`, so getting another would be no upgrade.
/// A copy of unknown quality counts as good enough: nothing says another would be better.
#[must_use]
pub fn good_enough(found: &LibraryMatch, wanted: delune_core::api::MinQuality) -> bool {
    found.quality.is_none_or(|q| wanted.accepts(delune_core::api::QualityTier::of(Some(q))))
}

/// The album's page in Navidrome's web app (`/app/#/album/<id>/show`), where it plays.
fn album_link(navidrome_url: Option<String>, id: &str) -> Option<String> {
    let base = navidrome_url.filter(|url| !url.trim().is_empty())?;
    Some(format!("{}/app/#/album/{id}/show", base.trim().trim_end_matches('/')))
}

fn describe(album: &AlbumWithSongs) -> LibraryMatch {
    let worst = album.song.iter().filter_map(song_quality).min_by_key(Quality::rank);
    LibraryMatch {
        state: LibraryState::InLibrary,
        album: Some(album.name.clone()),
        artist: album.artist.clone(),
        year: album.year,
        tracks: album
            .song
            .iter()
            .map(|s| LibraryTrack {
                title: s.title.clone(),
                track: s.track,
                disc: s.disc_number,
                duration_secs: s.duration,
            })
            .collect(),
        quality_label: worst.map(|q| q.to_string()),
        quality: worst,
        navidrome_link: None,
    }
}

fn song_quality(song: &Song) -> Option<Quality> {
    let codec = Codec::from_extension(song.suffix.as_deref()?)?;
    Some(Quality {
        codec,
        bit_depth: song.bit_depth.filter(|_| codec.is_lossless()),
        sample_rate: song.sampling_rate.filter(|_| codec.is_lossless()),
        bitrate_kbps: if codec.is_lossless() { None } else { song.bit_rate },
        vbr: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(state: LibraryState, titles: &[&str]) -> LibraryMatch {
        LibraryMatch {
            state,
            tracks: titles
                .iter()
                .map(|t| LibraryTrack { title: (*t).into(), track: None, disc: None, duration_secs: None })
                .collect(),
            ..unknown()
        }
    }

    fn listed(titles: &[&str]) -> Vec<HuntTrack> {
        (1..)
            .zip(titles)
            .map(|(position, t)| HuntTrack { disc: 1, position, title: (*t).into(), duration_secs: None })
            .collect()
    }

    /// The shared table (fixtures/matching/tracks.json) the web's `ownership` and iOS's
    /// `LibraryCopy.missing` read too: a file's song against the library's.
    /// Whether the library holds a file, read as the web reads it (`fileMatch`): its guesses
    /// by the exact and bare keys, main's reading and the whole name by every tier.
    fn read(library: &LibraryMatch, file: &str, context: &[&str]) -> bool {
        let (titles, loose) = delune_core::song_match::file_readings(file, context);
        titles.iter().any(|t| holds(library, &listed(&[t]), None, &[1, 2]))
            || loose.iter().any(|t| holds(library, &listed(&[t]), None, &[3]))
    }

    /// The oracle (fixtures/matching/oracle.json): titles crossed with every decoration, a file
    /// against one library song, as the web and iOS read it too.
    #[test]
    fn the_oracle_holds() {
        #[derive(serde::Deserialize)]
        struct Oracle {
            artist: String,
            album: String,
            pairs: Vec<(String, String, u8, u8, String)>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/oracle.json");
        let oracle: Oracle = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(oracle.pairs.len() > 10_000);
        let wrong: Vec<String> = oracle
            .pairs
            .iter()
            .filter(|(file, title, owned, ..)| {
                let library = LibraryMatch {
                    artist: Some(oracle.artist.clone()),
                    album: Some(oracle.album.clone()),
                    ..library(LibraryState::InLibrary, &[title])
                };
                read(&library, file, &[&oracle.artist, &oracle.album]) != (*owned == 1)
            })
            .map(|(file, title, owned, ..)| format!("{file:?} against {title:?}: {owned}"))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(40)].join("\n"));
    }

    #[test]
    fn the_shared_track_table_holds() {
        use delune_core::song_match::file_title_in;
        #[derive(serde::Deserialize)]
        struct Case {
            id: String,
            library: String,
            file: String,
            owned: bool,
            artist: Option<String>,
            album: Option<String>,
        }
        #[derive(serde::Deserialize)]
        struct Folder {
            id: String,
            library: Vec<String>,
            files: Vec<String>,
            missing: Vec<String>,
        }
        #[derive(serde::Deserialize)]
        struct Table {
            artist: String,
            album: String,
            cases: Vec<Case>,
            folders: Vec<Folder>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/tracks.json");
        let table: Table = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(table.cases.len() > 1000);
        let wrong: Vec<String> = table
            .cases
            .iter()
            .filter(|c| !std::path::Path::new(&c.file).extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")))
            .filter(|c| {
                let library = LibraryMatch {
                    artist: Some(c.artist.clone().unwrap_or_else(|| table.artist.clone())),
                    album: Some(c.album.clone().unwrap_or_else(|| table.album.clone())),
                    ..library(LibraryState::InLibrary, &[&c.library])
                };
                let context =
                    [c.artist.as_ref().unwrap_or(&table.artist).as_str(), c.album.as_ref().unwrap_or(&table.album)];
                read(&library, &c.file, &context) != c.owned
            })
            .map(|c| format!("{}: {:?} against {:?}", c.id, c.file, c.library))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
        for folder in &table.folders {
            let have: Vec<&str> = folder.library.iter().map(String::as_str).collect();
            let names: Vec<&str> = folder.files.iter().map(String::as_str).collect();
            let group = delune_core::song_match::scene_group(&names);
            let titles: Vec<String> = folder
                .files
                .iter()
                .map(|f| group.as_deref().map_or_else(|| f.clone(), |g| delune_core::song_match::without_group(f, g)))
                .map(|f| file_title_in(&f, &[&table.artist, &table.album]))
                .collect();
            let wanted: Vec<&str> = titles.iter().map(String::as_str).collect();
            let whole = has_whole(&library(LibraryState::InLibrary, &have), &listed(&wanted), None);
            assert_eq!(whole, folder.missing.is_empty(), "{}", folder.id);
        }
    }

    #[test]
    fn a_version_with_a_year_or_an_ensemble_is_another_recording() {
        let have = library(LibraryState::InLibrary, &["Glass Hours"]);
        for tag in ["(Live 1977)", "(Remix 2011)", "(Take 12)", "(with Orchestra)", "(Original Version)"] {
            let title = format!("Glass Hours {tag}");
            assert!(!has_whole(&have, &listed(&[&title]), None), "{title:?}");
        }
        for tag in ["(Official Music Video)", "(LP Version)", "(Remastered In 2011)", "(Remasterizado)", "[ABC-1234]"] {
            let title = format!("Glass Hours {tag}");
            assert!(has_whole(&have, &listed(&[&title]), None), "{title:?}");
        }
    }

    #[test]
    fn a_credit_source_or_number_naming_a_version_is_another_recording() {
        let have = library(LibraryState::InLibrary, &["Glass Hours"]);
        for tag in [
            "(with the Bo Rix Trio)",
            "(feat. the Kestrel Trio)",
            "(From the Concert)",
            "[RMX-1234]",
            "(Op. 27)",
            "(V2)",
            "Pt2",
        ] {
            let title = format!("Glass Hours {tag}");
            assert!(!has_whole(&have, &listed(&[&title]), None), "{title:?}");
        }
        for tag in [
            "(From the Motion Picture Soundtrack)",
            "- Remastered Edition",
            "2011 Remastered",
            "(Produced by Bo Rix)",
            "(with Bo Rix)",
            "(with Bo Rix & Mira Okonkwo)",
            "(Music Video)",
            "(With Lyrics)",
            "(From 'Paper Ships')",
            "(Expanded Edition)",
        ] {
            let title = format!("Glass Hours {tag}");
            assert!(has_whole(&have, &listed(&[&title]), None), "{title:?}");
        }
    }

    #[test]
    fn only_known_tags_drop_out() {
        let have = library(LibraryState::InLibrary, &["Glass Hours"]);
        for word in ["Reimagined", "Medley", "Interview", "Single Version", "Monologue", "Bonus Version"] {
            let title = format!("Glass Hours ({word})");
            assert!(!has_whole(&have, &listed(&[&title]), None), "{title:?}");
        }
        assert!(has_whole(&have, &listed(&["Glass Hours (Original Mix)"]), None));
    }

    #[test]
    fn a_short_title_is_not_a_longer_one() {
        for (theirs, title) in
            [("Love", "Love song"), ("Harbor Rain", "Rain"), ("Rain", "Harbor Rain"), ("Moon", "Paper Moon")]
        {
            let have = library(LibraryState::InLibrary, &[theirs]);
            assert!(!has_whole(&have, &listed(&[title]), None), "{title:?} against {theirs:?}");
        }
        // The exact match first, whichever track comes first.
        let have = library(LibraryState::InLibrary, &["Glass Hours (Official Audio)", "Glass Hours"]);
        assert!(has_whole(&have, &listed(&["Glass Hours (Official Audio)", "Glass Hours"]), None));
        assert!(has_whole(&have, &listed(&["Glass Hours", "Glass Hours (Official Audio)"]), None));
    }

    #[test]
    fn an_album_links_to_its_page_in_navidrome() {
        assert_eq!(
            album_link(Some("https://music.example.com/".into()), "al-1").as_deref(),
            Some("https://music.example.com/app/#/album/al-1/show")
        );
        assert_eq!(album_link(None, "al-1"), None, "no address, no link");
        assert_eq!(album_link(Some(" ".into()), "al-1"), None);
    }

    #[test]
    fn an_album_counts_as_had_only_with_every_track() {
        let whole = library(LibraryState::InLibrary, &["Archangel", "Near Dark (Remastered)"]);
        assert!(has_whole(&whole, &listed(&["Archangel", "Near Dark"]), None), "the same songs, however titled");
        assert!(!has_whole(&whole, &listed(&["Archangel", "Near Dark", "Ghost Hardware"]), None), "one missing");
        assert!(has_whole(&whole, &[], Some(2)) && !has_whole(&whole, &[], Some(3)), "by count without a tracklist");
        assert!(has_whole(&whole, &[], None), "finding it is all there is to go on");
        let unknown = library(LibraryState::Unknown, &["Archangel", "Near Dark"]);
        assert!(!has_whole(&unknown, &listed(&["Archangel"]), None), "can't check, so don't skip");
        assert!(!has_whole(&library(LibraryState::NotInLibrary, &[]), &[], None));
    }

    #[test]
    fn a_copy_is_good_enough_at_the_quality_asked_for_or_better() {
        use delune_core::api::MinQuality;
        let at =
            |quality: Option<Quality>| LibraryMatch { quality, ..library(LibraryState::InLibrary, &["Archangel"]) };
        let mp3 = at(Some(Quality::lossy(Codec::Mp3, 320)));
        let cd = at(Some(Quality::lossless(Codec::Flac, 16, 44_100)));
        let hires = at(Some(Quality::lossless(Codec::Flac, 24, 96_000)));
        assert!(!good_enough(&mp3, MinQuality::Lossless) && good_enough(&mp3, MinQuality::Any));
        assert!(good_enough(&cd, MinQuality::Lossless) && !good_enough(&cd, MinQuality::HiRes));
        assert!(good_enough(&hires, MinQuality::HiRes));
        assert!(good_enough(&at(None), MinQuality::HiRes), "unknown quality isn't a reason to get it again");
    }

    fn song(title: &str, suffix: &str, depth: Option<u8>) -> Song {
        Song {
            id: title.into(),
            title: title.into(),
            album: None,
            artist: None,
            path: None,
            suffix: Some(suffix.into()),
            bit_rate: Some(320),
            bit_depth: depth,
            sampling_rate: Some(44_100),
            duration: None,
            track: Some(1),
            disc_number: Some(1),
            size: None,
            year: None,
            genre: None,
            album_id: None,
            artist_id: None,
            ..Song::default()
        }
    }

    #[test]
    fn describes_the_library_copy_by_its_weakest_track() {
        let album = AlbumWithSongs {
            id: "a".into(),
            name: "Twoism".into(),
            artist: Some("Boards of Canada".into()),
            year: Some(1995),
            song: vec![song("Sixtyniner", "flac", Some(16)), song("Oirectine", "mp3", None)],
            ..AlbumWithSongs::default()
        };
        let described = describe(&album);
        assert_eq!(described.state, LibraryState::InLibrary);
        assert_eq!(described.tracks.len(), 2);
        assert_eq!(described.quality_label.as_deref(), Some("MP3 320"));
        assert_eq!(described.quality, Some(Quality::lossy(Codec::Mp3, 320)), "for comparing with a copy to download");
        let json = serde_json::to_value(&described).unwrap();
        assert_eq!(json["quality"]["codec"], "mp3", "sent to clients");
    }

    fn person(permissions: delune_core::api::Permissions) -> crate::accounts::CurrentUser {
        crate::accounts::CurrentUser {
            username: "sam".into(),
            admin: false,
            permissions,
            can_import: false,
            session: None,
        }
    }

    /// An app whose library has "Dizzy Up the Girl", by Navidrome's own names.
    fn with_dizzy() -> AppState {
        let credentials = delune_navidrome::Credentials { username: "x".into(), password: "x".into() };
        let navidrome = delune_navidrome::Client::new("http://navidrome.invalid", credentials).ok();
        let app = AppState { navidrome, ..AppState::default() };
        let found = LibraryMatch {
            album: Some("Dizzy Up the Girl".into()),
            artist: Some("Goo Goo Dolls".into()),
            year: Some(1998),
            ..library(LibraryState::InLibrary, &["Dizzy", "Slide"])
        };
        remember(&app, "The Goo Goo Dolls", "Dizzy Up The Girl", found);
        remember(&app, "Burial", "Untrue", library(LibraryState::NotInLibrary, &[]));
        app
    }

    #[allow(clippy::unnecessary_wraps, reason = "what check_target takes and gives")]
    fn target(artist: &str, album: &str) -> Option<delune_core::api::TargetAlbum> {
        Some(delune_core::api::TargetAlbum { artist: artist.into(), album: album.into() })
    }

    /// Aiming at a library album takes the library's own names for it.
    #[tokio::test]
    async fn a_target_album_takes_the_librarys_names() {
        let app = with_dizzy();
        let member = person(delune_core::api::Permissions::MEMBER);
        let checked = check_target(&app, &member, target("The Goo Goo Dolls", "Dizzy Up The Girl")).await.unwrap();
        assert_eq!(checked, target("Goo Goo Dolls", "Dizzy Up the Girl"));
        assert_eq!(check_target(&app, &member, None).await.unwrap(), None, "no target, nothing to check");
    }

    /// Deny by default: only an album the library has, and only for someone who may
    /// download. A listener can't make delune retag an album.
    #[tokio::test]
    async fn a_target_album_must_be_in_the_library_and_allowed() {
        use delune_core::api::{Permissions, Role};
        let app = with_dizzy();
        let member = person(Permissions::MEMBER);
        let status = |refused: Box<axum::response::Response>| refused.status();
        let missing = check_target(&app, &member, target("Burial", "Untrue")).await.unwrap_err();
        assert_eq!(status(missing), axum::http::StatusCode::BAD_REQUEST, "not in the library");
        let unknown = check_target(&app, &member, target("Nobody", "Nothing")).await.unwrap_err();
        assert_eq!(status(unknown), axum::http::StatusCode::BAD_REQUEST, "the library can't say it has it");
        let blank = check_target(&app, &member, target(" ", "Dizzy Up The Girl")).await.unwrap_err();
        assert_eq!(status(blank), axum::http::StatusCode::BAD_REQUEST);

        let listener = person(Role::Listener.permissions().unwrap());
        let denied = check_target(&app, &listener, target("The Goo Goo Dolls", "Dizzy Up The Girl")).await.unwrap_err();
        assert_eq!(status(denied), axum::http::StatusCode::FORBIDDEN, "a listener can't aim at an album");
        let settings_only = person(Permissions { settings: true, ..Permissions::NONE });
        let denied = check_target(&app, &settings_only, target("The Goo Goo Dolls", "Dizzy Up The Girl")).await;
        assert_eq!(
            denied.map_err(status).unwrap_err(),
            axum::http::StatusCode::FORBIDDEN,
            "nor anyone else who can't download"
        );
    }
}
