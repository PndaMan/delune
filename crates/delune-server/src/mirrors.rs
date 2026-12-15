//! Pasted playlists made into Navidrome playlists.
//!
//! After someone gets a pasted playlist's albums, they can have it made into a
//! playlist in Navidrome too (asked each time, unless their "Auto-create playlists"
//! preference is on). delune keeps a *mirror* of the original: its songs in order,
//! and the Navidrome playlist made from it. Each song is looked up in the library
//! (`search3`) by title and artist, preferring the album's copy over a single's, and
//! the Navidrome playlist's songs are replaced with what was found, in the original
//! order. Songs the library doesn't have are left out until it does.
//!
//! Mirrors are kept per person and link, under the `playlist-mirrors` key: pasting
//! the same link again updates the same Navidrome playlist. When a hunt started from
//! the playlist is imported, its mirrors are synced again once Navidrome has scanned.
//!
//! Navidrome playlists are made by delune's own Navidrome account and then given to
//! the person's Navidrome account (they sign in to delune with it), so they see it
//! as theirs. delune never keeps anyone's Navidrome password to do this.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, AuthMode, NavidromePlaylist, NavidromePlaylistRequest, ResolvedTrack};
use delune_library::merge::{same_song, title_key};
use delune_navidrome::Song;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::artwork::{names_match, normalize};
use crate::playlists::{lead_artist, named_for};
use crate::store::Database;

/// Songs kept per playlist; the rest of a longer one is left out.
const MAX_SONGS: usize = 1000;
/// Playlists one person may have mirrored.
const MAX_PER_PERSON: usize = 200;
/// Songs asked for per library search.
const SEARCH_SONGS: u32 = 40;
/// How long Navidrome gets to scan after an import before mirrors are synced.
const SCAN_WAIT: Duration = Duration::from_secs(30);

/// One of the original playlist's songs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorSong {
    pub title: String,
    pub artist: Option<String>,
    /// The album the original's service puts it on, when it says.
    pub album: Option<String>,
}

impl From<&ResolvedTrack> for MirrorSong {
    fn from(track: &ResolvedTrack) -> Self {
        Self { title: track.title.clone(), artist: track.artist.clone(), album: track.album.clone() }
    }
}

/// A pasted playlist and the Navidrome playlist made from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mirror {
    /// The delune account it belongs to.
    pub owner: String,
    /// The link's service and id, however it was written.
    pub key: String,
    /// The link as last pasted.
    pub url: String,
    pub title: String,
    pub songs: Vec<MirrorSong>,
    /// Navidrome's id for the playlist, once made.
    #[serde(default)]
    pub navidrome_id: Option<String>,
    /// Unix seconds.
    #[serde(default)]
    pub synced_at: Option<u64>,
}

/// Every mirror, and which are waiting to be synced after an import.
#[derive(Debug, Default)]
pub struct Mirrors {
    store: Option<Arc<Database>>,
    items: Mutex<Vec<Mirror>>,
    /// One sync at a time, so two can't both make the same playlist.
    syncing: tokio::sync::Mutex<()>,
    /// (owner, key) of mirrors a sync is already planned for.
    planned: Mutex<HashSet<(String, String)>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

impl Mirrors {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let items = db.load("playlist-mirrors").unwrap_or_default();
        Self { store: Some(db.clone()), items: Mutex::new(items), ..Self::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Mirror>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, items: &[Mirror]) {
        if let Some(db) = &self.store {
            db.save("playlist-mirrors", items);
        }
    }

    /// Keep `owner`'s mirror of a playlist up to date with the original: the same
    /// link pasted again updates the one there is. `None` when they have too many.
    pub fn remember(&self, owner: &str, key: &str, url: &str, title: &str, songs: Vec<MirrorSong>) -> Option<Mirror> {
        let mut items = self.lock();
        let mirror = if let Some(mirror) = items.iter_mut().find(|m| m.owner == owner && m.key == key) {
            url.clone_into(&mut mirror.url);
            title.clone_into(&mut mirror.title);
            mirror.songs = songs;
            mirror.clone()
        } else {
            if items.iter().filter(|m| m.owner == owner).count() >= MAX_PER_PERSON {
                return None;
            }
            let mirror = Mirror {
                owner: owner.to_owned(),
                key: key.to_owned(),
                url: url.to_owned(),
                title: title.to_owned(),
                songs,
                navidrome_id: None,
                synced_at: None,
            };
            items.push(mirror.clone());
            mirror
        };
        self.save(&items);
        Some(mirror)
    }

    /// `owner`'s mirror of the playlist `key` names; nobody else's.
    #[must_use]
    pub fn get(&self, owner: &str, key: &str) -> Option<Mirror> {
        self.lock().iter().find(|m| m.owner == owner && m.key == key).cloned()
    }

    fn synced(&self, owner: &str, key: &str, navidrome_id: &str) {
        let mut items = self.lock();
        if let Some(mirror) = items.iter_mut().find(|m| m.owner == owner && m.key == key) {
            mirror.navidrome_id = Some(navidrome_id.to_owned());
            mirror.synced_at = Some(now());
        }
        self.save(&items);
    }

    /// Keys of `owner`'s mirrors of playlists called `title` (what hunts remember).
    #[must_use]
    pub fn named(&self, owner: &str, title: &str) -> Vec<String> {
        self.lock()
            .iter()
            .filter(|m| m.owner == owner && m.title == title && m.navidrome_id.is_some())
            .map(|m| m.key.clone())
            .collect()
    }
}

/// Whether a library song is the original's song: the same title (however
/// remastered or bracketed) by the same lead artist.
fn fits(song: &Song, wanted: &MirrorSong) -> bool {
    let title_ok = names_match(&normalize(&song.title), &normalize(&wanted.title))
        || same_song(&title_key(&song.title), &title_key(&wanted.title));
    let artist_ok = lead_artist(wanted.artist.as_deref()).is_none_or(|lead| {
        let lead = normalize(lead);
        let theirs = song.artist.as_deref().unwrap_or_default();
        lead_artist(Some(theirs)).is_some_and(|a| names_match(&normalize(a), &lead))
            || (lead.len() >= 3 && normalize(theirs).contains(&lead))
    });
    title_ok && artist_ok
}

/// The library's copy of a song, from what a search found: preferring the album's
/// copy over the song's single, then the album the original names, then an exact
/// title. Search order breaks ties.
fn pick<'a>(found: &'a [Song], wanted: &MirrorSong) -> Option<&'a Song> {
    let single = |s: &Song| s.album.as_deref().is_none_or(|a| named_for(a, &wanted.title));
    let named_album = |s: &Song| {
        wanted
            .album
            .as_deref()
            .zip(s.album.as_deref())
            .is_some_and(|(hint, album)| names_match(&normalize(hint), &normalize(album)))
    };
    let exact = |s: &Song| normalize(&s.title) == normalize(&wanted.title);
    found.iter().filter(|s| fits(s, wanted)).min_by_key(|s| (single(s), !named_album(s), !exact(s)))
}

/// The playlist's song ids in the original's order, and how many weren't found.
fn in_order(songs: &[MirrorSong], mut find: impl FnMut(&MirrorSong) -> Option<String>) -> (Vec<String>, u32) {
    let mut missing = 0;
    let ids = songs
        .iter()
        .filter_map(|song| {
            let id = find(song);
            if id.is_none() {
                missing += 1;
            }
            id
        })
        .collect();
    (ids, missing)
}

/// Why a mirror couldn't be synced.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("Navidrome isn't connected")]
    NoNavidrome,
    #[error("no such playlist")]
    Gone,
    #[error(transparent)]
    Navidrome(#[from] delune_navidrome::Error),
}

/// Find each of the mirror's songs in the library and make the Navidrome playlist
/// match, making it (and giving it to its owner) if there's none yet.
pub async fn sync(app: &AppState, owner: &str, key: &str) -> Result<NavidromePlaylist, SyncError> {
    let Some(navidrome) = &app.navidrome else { return Err(SyncError::NoNavidrome) };
    let _turn = app.mirrors.syncing.lock().await;
    let mirror = app.mirrors.get(owner, key).ok_or(SyncError::Gone)?;

    let mut searches = Vec::with_capacity(mirror.songs.len());
    for song in &mirror.songs {
        let lead = lead_artist(song.artist.as_deref());
        let mut found = Vec::new();
        // Title and artist first; the title alone when that finds nothing that fits.
        let queries = [lead.map(|a| format!("{} {a}", song.title)), Some(song.title.clone())];
        for query in queries.into_iter().flatten() {
            match navidrome.search(&query, 0, SEARCH_SONGS).await {
                Ok(results) if results.song.iter().any(|s| fits(s, song)) => {
                    found = results.song;
                    break;
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::debug!(%error, "library search for a playlist song failed");
                    break;
                }
            }
        }
        searches.push(found);
    }
    let mut results = searches.iter();
    let (ids, missing) =
        in_order(&mirror.songs, |song| results.next().and_then(|found| pick(found, song)).map(|s| s.id.clone()));

    let mut id = None;
    if let Some(existing) = &mirror.navidrome_id {
        match navidrome.replace_playlist(existing, &ids).await {
            Ok(()) => id = Some(existing.clone()),
            // Deleted in Navidrome: make a new one.
            Err(error) if error.is_not_found() => {}
            Err(error) => return Err(error.into()),
        }
    }
    let id = if let Some(id) = id {
        id
    } else {
        let made = navidrome.create_playlist(&mirror.title, &ids).await?;
        let service = app.navidrome_account.as_ref().map(|(_, user)| user.as_str());
        if app.accounts.mode() == AuthMode::Navidrome
            && service != Some(owner)
            && let Err(error) = navidrome.give_playlist(&made.id, owner).await
        {
            tracing::warn!(%error, %owner, "made a playlist but couldn't give it to its owner's Navidrome account");
        }
        made.id
    };
    app.mirrors.synced(owner, key, &id);
    tracing::info!(%owner, added = ids.len(), missing, "synced a playlist to Navidrome");
    Ok(NavidromePlaylist { id, name: mirror.title, added: count(ids.len()), missing })
}

/// After a hunt from playlist `title` was imported: once Navidrome has scanned, sync
/// `owner`'s mirrors of it again so the new songs join. Best effort, in the background.
pub fn after_import(app: &AppState, owner: &str, title: &str) {
    if app.navidrome.is_none() {
        return;
    }
    let keys: Vec<String> = {
        let mut planned = app.mirrors.planned.lock().unwrap_or_else(PoisonError::into_inner);
        app.mirrors
            .named(owner, title)
            .into_iter()
            .filter(|key| planned.insert((owner.to_owned(), key.clone())))
            .collect()
    };
    if keys.is_empty() {
        return;
    }
    let (app, owner) = (app.clone(), owner.to_owned());
    tokio::spawn(async move {
        tokio::time::sleep(SCAN_WAIT).await;
        if let Some(navidrome) = &app.navidrome {
            for _ in 0..120 {
                match navidrome.scan_status().await {
                    Ok(status) if status.scanning => tokio::time::sleep(Duration::from_secs(5)).await,
                    _ => break,
                }
            }
        }
        for key in keys {
            app.mirrors.planned.lock().unwrap_or_else(PoisonError::into_inner).remove(&(owner.clone(), key.clone()));
            if let Err(error) = sync(&app, &owner, &key).await {
                tracing::warn!(%error, %owner, "couldn't bring a Navidrome playlist up to date after an import");
            }
        }
    });
}

/// `POST /api/v1/playlists/navidrome`: make a pasted playlist into a Navidrome
/// playlist, or bring the one made from it before up to date.
#[utoipa::path(
    post,
    operation_id = "playlists_navidrome",
    path = "/api/v1/playlists/navidrome",
    tag = "hunts",
    request_body = delune_core::api::NavidromePlaylistRequest,
    responses(
        (status = 200, description = "Made or updated", body = delune_core::api::NavidromePlaylist),
        (status = 400, description = "Not a playlist", body = delune_core::api::ApiError),
        (status = 404, description = "Couldn't be read", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 409, description = "Too many playlists", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome said no", body = delune_core::api::ApiError),
        (status = 503, description = "No Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn create(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(request): Json<NavidromePlaylistRequest>,
) -> Response {
    // Making playlists of what delune gets takes the same rights as getting it.
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "make playlists") {
        return denied;
    }
    if app.navidrome.is_none() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "no-navidrome", "Navidrome isn't connected.");
    }
    let (key, link) = match crate::playlists::read(&app, &request.url).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let songs = link.tracks.iter().take(MAX_SONGS).map(MirrorSong::from).collect();
    if app.mirrors.remember(&user.username, &key, request.url.trim(), &link.title, songs).is_none() {
        return error(StatusCode::CONFLICT, "too-many-playlists", "You have too many playlists from links.");
    }
    match sync(&app, &user.username, &key).await {
        Ok(playlist) => Json(playlist).into_response(),
        Err(error) => {
            tracing::warn!(%error, "couldn't make a Navidrome playlist");
            self::error(StatusCode::BAD_GATEWAY, "navidrome-failed", "Navidrome didn't make the playlist.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, title: &str, artist: &str, album: &str) -> Song {
        serde_json::from_value(serde_json::json!({ "id": id, "title": title, "artist": artist, "album": album }))
            .unwrap()
    }

    fn wanted(title: &str, artist: &str, album: Option<&str>) -> MirrorSong {
        MirrorSong { title: title.into(), artist: Some(artist.into()), album: album.map(Into::into) }
    }

    #[test]
    fn the_albums_copy_beats_the_single() {
        let found = [
            song("single", "Archangel", "Burial", "Archangel - Single"),
            song("other", "Archangel", "Someone Else", "Untrue"),
            song("album", "Archangel", "Burial", "Untrue"),
        ];
        // Even when the original names the single.
        let pick_id = |w: &MirrorSong| pick(&found, w).map(|s| s.id.as_str());
        assert_eq!(pick_id(&wanted("Archangel", "Burial", Some("Archangel - Single"))), Some("album"));
        assert_eq!(pick_id(&wanted("Archangel", "Burial", None)), Some("album"));
        assert_eq!(pick(&found[..1], &wanted("Archangel", "Burial", None)).unwrap().id, "single", "better than none");
        assert!(pick(&found, &wanted("Near Dark", "Burial", None)).is_none());
    }

    #[test]
    fn the_named_album_wins_then_the_exact_title() {
        let found = [
            song("live", "Time (Live)", "Pink Floyd", "Pulse"),
            song("remaster", "Time (2011 Remaster)", "Pink Floyd", "The Dark Side of the Moon"),
            song("exact", "Time", "Pink Floyd", "Echoes"),
        ];
        let pick_id = |w: &MirrorSong| pick(&found, w).map(|s| s.id.as_str());
        assert_eq!(pick_id(&wanted("Time", "Pink Floyd", Some("The Dark Side of the Moon"))), Some("remaster"));
        assert_eq!(pick_id(&wanted("Time", "Pink Floyd", None)), Some("exact"));
        // Featured artists and "&" duos still match their lead.
        let duo = [song("d", "Get Lucky", "Daft Punk feat. Pharrell Williams", "Random Access Memories")];
        assert!(pick(&duo, &wanted("Get Lucky", "Daft Punk, Pharrell Williams", None)).is_some());
    }

    #[test]
    fn songs_keep_the_originals_order_and_the_missing_are_counted() {
        let songs = [wanted("A", "x", None), wanted("B", "x", None), wanted("C", "x", None), wanted("A", "x", None)];
        let (ids, missing) = in_order(&songs, |s| (s.title != "B").then(|| format!("id-{}", s.title)));
        assert_eq!(ids, ["id-A", "id-C", "id-A"]);
        assert_eq!(missing, 1);
    }

    #[test]
    fn pasting_again_updates_the_same_mirror_and_each_person_has_their_own() {
        let mirrors = Mirrors::default();
        let first = mirrors.remember("sam", "Spotify/Playlist/abc", "https://x/abc", "Road trip", vec![]).unwrap();
        assert_eq!(first.navidrome_id, None);
        mirrors.synced("sam", "Spotify/Playlist/abc", "nd-1");
        let again = mirrors
            .remember("sam", "Spotify/Playlist/abc", "https://x/abc?si=2", "Road trip 2", vec![wanted("A", "x", None)])
            .unwrap();
        assert_eq!(again.navidrome_id.as_deref(), Some("nd-1"), "the same Navidrome playlist is updated");
        assert_eq!((again.title.as_str(), again.songs.len()), ("Road trip 2", 1));
        assert_eq!(mirrors.lock().len(), 1, "not a second one");

        let anns = mirrors.remember("ann", "Spotify/Playlist/abc", "https://x/abc", "Road trip", vec![]).unwrap();
        assert_eq!(anns.navidrome_id, None, "someone else's paste never touches sam's playlist");
        assert_eq!(mirrors.get("ann", "Spotify/Playlist/abc").unwrap().owner, "ann");
        assert_eq!(mirrors.named("sam", "Road trip 2"), ["Spotify/Playlist/abc"]);
        assert!(mirrors.named("ann", "Road trip").is_empty(), "only synced ones are synced again");
        assert!(mirrors.named("ann", "Road trip 2").is_empty(), "nor anyone else's");
    }

    #[tokio::test]
    async fn making_playlists_needs_the_right_to_download_and_navidrome() {
        use axum::body::Body;
        use axum::http::Request;
        use delune_core::api::Permissions;
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (lees, _) = accounts.signed_in("lee", false);
        accounts.set_person_permissions("lee", Permissions { download: false, ..Permissions::MEMBER });
        let app = AppState { accounts, ..AppState::default() };
        let router = crate::router(app.clone());
        let call = |token: Option<&str>, body: &str| {
            let mut request = Request::builder()
                .method("POST")
                .uri("/api/v1/playlists/navidrome")
                .header("content-type", "application/json");
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            let request = request.body(Body::from(body.to_owned())).unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap().status() }
        };
        let body = r#"{"url":"https://open.spotify.com/playlist/abc"}"#;
        assert_eq!(call(None, body).await, StatusCode::UNAUTHORIZED);
        assert_eq!(call(Some(&lees), body).await, StatusCode::FORBIDDEN);
        assert_eq!(call(Some(&sams), body).await, StatusCode::SERVICE_UNAVAILABLE, "no Navidrome to make it in");

        let credentials = delune_navidrome::Credentials { username: "x".into(), password: "x".into() };
        let navidrome = delune_navidrome::Client::new("http://navidrome.invalid", credentials).ok();
        let router = crate::router(AppState { navidrome, ..app });
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/playlists/navidrome")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {sams}"))
            .body(Body::from(r#"{"url":"just some words"}"#))
            .unwrap();
        assert_eq!(router.oneshot(request).await.unwrap().status(), StatusCode::BAD_REQUEST, "links only");
    }
}
