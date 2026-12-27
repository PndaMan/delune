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
use delune_core::Provider;
use delune_core::api::{ApiError, AuthMode, NavidromePlaylist, NavidromePlaylistRequest, ResolvedLink, ResolvedTrack};
use delune_navidrome::Song;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::artwork::{names_match, normalize};
use crate::playlists::{lead_artist, named_for};
use crate::store::Database;

/// Songs kept per playlist; the rest of a longer one is left out.
pub(crate) const MAX_SONGS: usize = 1000;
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
    #[serde(default)]
    pub duration_secs: Option<u32>,
    /// Its album in [`Mirror::albums`], once saved.
    #[serde(default)]
    pub on: Option<u32>,
    /// The library has it, when last looked.
    #[serde(default)]
    pub have: bool,
}

impl From<&ResolvedTrack> for MirrorSong {
    fn from(track: &ResolvedTrack) -> Self {
        Self {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration_secs: track.duration_secs,
            on: None,
            have: false,
        }
    }
}

/// An album some of a saved playlist's songs are on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorAlbum {
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub deezer_id: Option<u64>,
    pub track_count: Option<u32>,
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
    /// How saved playlists name it in links.
    #[serde(default)]
    pub id: String,
    /// Kept in the person's Playlists. Every mirror is; ones made only for Navidrome,
    /// before saved playlists, are brought in when opened.
    #[serde(default)]
    pub saved: bool,
    #[serde(default)]
    pub provider: Option<Provider>,
    /// Unix seconds.
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub albums: Vec<MirrorAlbum>,
    /// When the library was last asked which songs it has. Unix seconds.
    #[serde(default)]
    pub checked_at: Option<u64>,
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
    /// Ids of saved playlists whose songs are being looked for in the library.
    pub(crate) checking: Mutex<HashSet<String>>,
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
        let mut items: Vec<Mirror> = db.load("playlist-mirrors").unwrap_or_default();
        // Mirrors from before saved playlists get an id, and join their owner's Playlists.
        let mut changed = false;
        for mirror in &mut items {
            if mirror.id.is_empty() {
                mirror.id = crate::store::new_id("pl");
                changed = true;
            }
            if !mirror.saved {
                bring_in(mirror);
                changed = true;
            }
        }
        if changed {
            db.save("playlist-mirrors", &items);
        }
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
            mirror.songs = carry_over(&mirror.songs, songs);
            if !mirror.saved {
                bring_in(mirror);
            }
            mirror.clone()
        } else {
            if items.iter().filter(|m| m.owner == owner).count() >= MAX_PER_PERSON {
                return None;
            }
            let mut mirror = Mirror {
                owner: owner.to_owned(),
                key: key.to_owned(),
                url: url.to_owned(),
                title: title.to_owned(),
                songs,
                navidrome_id: None,
                synced_at: None,
                id: crate::store::new_id("pl"),
                saved: false,
                provider: None,
                created_at: now(),
                albums: Vec::new(),
                checked_at: None,
            };
            bring_in(&mut mirror);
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

    /// Keep `owner`'s pasted playlist in their Playlists, with the albums its songs
    /// are on. The same link saved again updates the one there is. `None` when they
    /// have too many; otherwise the playlist and whether it's new.
    pub fn keep(
        &self,
        owner: &str,
        key: &str,
        url: &str,
        link: &ResolvedLink,
        albums: Vec<(MirrorAlbum, Vec<String>, bool)>,
    ) -> Option<(Mirror, bool)> {
        let mut songs: Vec<MirrorSong> = link.tracks.iter().take(MAX_SONGS).map(MirrorSong::from).collect();
        let (albums, placed) = place(&mut songs, albums);
        let mut items = self.lock();
        let fresh = !items.iter().any(|m| m.owner == owner && m.key == key);
        if fresh && items.iter().filter(|m| m.owner == owner).count() >= MAX_PER_PERSON {
            return None;
        }
        if fresh {
            items.push(Mirror {
                owner: owner.to_owned(),
                key: key.to_owned(),
                url: String::new(),
                title: String::new(),
                songs: Vec::new(),
                navidrome_id: None,
                synced_at: None,
                id: crate::store::new_id("pl"),
                saved: true,
                provider: None,
                created_at: now(),
                albums: Vec::new(),
                checked_at: None,
            });
        }
        let mirror = items.iter_mut().find(|m| m.owner == owner && m.key == key)?;
        url.clone_into(&mut mirror.url);
        link.title.clone_into(&mut mirror.title);
        mirror.provider = Some(link.provider);
        if !mirror.saved {
            mirror.saved = true;
            mirror.created_at = now();
        }
        // What the library was found to have stays until it's looked at again.
        // Which album each was on named the old albums; these replace them.
        let mut old = std::mem::take(&mut mirror.songs);
        for song in &mut old {
            song.on = None;
        }
        mirror.songs = carry_over(&old, songs);
        for (song, whole) in mirror.songs.iter_mut().zip(placed) {
            song.have |= whole;
        }
        mirror.albums = albums;
        let mirror = mirror.clone();
        self.save(&items);
        Some((mirror, fresh))
    }

    /// The saved playlist `id`, whoever's it is.
    #[must_use]
    pub fn by_id(&self, id: &str) -> Option<Mirror> {
        self.lock().iter().find(|m| m.saved && m.id == id).cloned()
    }

    /// `owner`'s saved playlists, newest first.
    #[must_use]
    pub fn saved_by(&self, owner: &str) -> Vec<Mirror> {
        let mut saved: Vec<Mirror> = self.lock().iter().filter(|m| m.saved && m.owner == owner).cloned().collect();
        saved.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        saved
    }

    /// Take saved playlist `id` out of delune: the playlist it was, if there was one.
    pub fn forget(&self, id: &str) -> Option<Mirror> {
        let mut items = self.lock();
        let at = items.iter().position(|m| m.saved && m.id == id)?;
        let gone = items.remove(at);
        self.save(&items);
        Some(gone)
    }

    /// Note which of saved playlist `id`'s songs the library has. `found` follows
    /// its songs as they were when the library was asked.
    fn checked(&self, id: &str, asked: &[MirrorSong], found: &[bool]) {
        let mut items = self.lock();
        if let Some(mirror) = items.iter_mut().find(|m| m.id == id) {
            if mirror.songs.len() == asked.len()
                && mirror.songs.iter().zip(asked).all(|(a, b)| a.title == b.title && a.artist == b.artist)
            {
                for (song, have) in mirror.songs.iter_mut().zip(found) {
                    song.have = *have;
                }
            }
            mirror.checked_at = Some(now());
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

/// Put a mirror made only for Navidrome in its owner's Playlists: its service from
/// its key, and its songs on the albums the original's service named.
fn bring_in(mirror: &mut Mirror) {
    mirror.saved = true;
    mirror.provider = mirror.provider.or_else(|| {
        let service = mirror.key.split('/').next();
        Provider::ALL.into_iter().find(|p| Some(p.name()) == service)
    });
    if mirror.created_at == 0 {
        mirror.created_at = mirror.synced_at.unwrap_or_else(now);
    }
    if !mirror.albums.is_empty() {
        return;
    }
    let mut seen: Vec<(String, String)> = Vec::new();
    for song in &mut mirror.songs {
        let (Some(artist), Some(album)) = (lead_artist(song.artist.as_deref()), song.album.as_deref().map(str::trim))
        else {
            continue;
        };
        if album.is_empty() {
            continue;
        }
        let name = (normalize(artist), normalize(album));
        let at = seen.iter().position(|n| *n == name).unwrap_or_else(|| {
            seen.push(name);
            mirror.albums.push(MirrorAlbum {
                artist: artist.to_owned(),
                album: album.to_owned(),
                year: None,
                cover: None,
                deezer_id: None,
                track_count: None,
            });
            seen.len() - 1
        });
        song.on = Some(count(at));
    }
}

/// The new songs, keeping what was known about the same songs before (their album,
/// whether the library has them).
fn carry_over(old: &[MirrorSong], new: Vec<MirrorSong>) -> Vec<MirrorSong> {
    let mut used = vec![false; old.len()];
    new.into_iter()
        .map(|mut song| {
            let same =
                old.iter().enumerate().position(|(i, o)| !used[i] && o.title == song.title && o.artist == song.artist);
            if let Some(i) = same {
                used[i] = true;
                song.have = old[i].have;
                song.on = song.on.or(old[i].on);
            }
            song
        })
        .collect()
}

/// Put each song on the album that lists it (each listing used once), in the
/// playlist's order. The albums, and for each song whether its album is in the
/// library whole.
fn place(songs: &mut [MirrorSong], albums: Vec<(MirrorAlbum, Vec<String>, bool)>) -> (Vec<MirrorAlbum>, Vec<bool>) {
    let mut whole = vec![false; songs.len()];
    let mut kept = Vec::with_capacity(albums.len());
    for (album, titles, in_library) in albums.into_iter().take(MAX_SONGS) {
        let index = count(kept.len());
        for title in titles {
            if let Some(i) = songs.iter().position(|s| s.on.is_none() && s.title == title) {
                songs[i].on = Some(index);
                whole[i] = in_library;
            }
        }
        kept.push(album);
    }
    (kept, whole)
}

/// Whether a library song is the original's song: the same title (however
/// remastered or bracketed) by the same lead artist.
fn fits(song: &Song, wanted: &MirrorSong) -> bool {
    fits_by(song, wanted, delune_core::song_match::ALL_TIERS)
}

/// [`fits`], trying only these tiers of [`song_match`](delune_core::song_match::song_match).
fn fits_by(song: &Song, wanted: &MirrorSong, tiers: &[u8]) -> bool {
    use delune_core::album_match::artist_key;
    // The same match the web and iPhone use (fixtures/matching): "Night" isn't "Nightmare",
    // "(2011 Remaster)" and "[E]" don't count. A tag-less "Velvet Harbor - Glass Hours" is
    // "Glass Hours".
    let artists = [song.artist.as_deref().unwrap_or_default()];
    let title_ok = delune_core::song_match::song_match(&wanted.title, &song.title, &artists, tiers) > 0;
    // Featured artists, "&" and a leading "The" don't make another lead artist. Any artist the
    // playlist credits will do ("STAY" by "Ann Vale, Bo Rix" is Bo Rix's duet), but only a whole
    // credit: "Queen" isn't "Queen Latifah".
    let artist_ok = lead_artist(wanted.artist.as_deref()).is_none_or(|lead| {
        let theirs = song.artist.as_deref().unwrap_or_default();
        let whole = artist_key(theirs);
        let mut keys = credits(wanted.artist.as_deref().unwrap_or_default());
        keys.push(artist_key(lead));
        keys.iter().any(|key| {
            !key.is_empty()
                && (whole == *key
                    || lead_artist(Some(theirs)).is_some_and(|a| artist_key(a) == *key)
                    || credited(theirs, key))
        })
    });
    title_ok && artist_ok
}

/// Every artist a credit names, as [`artist_key`](delune_core::album_match::artist_key)s: "Ann
/// Vale & Bo Rix feat. Mira" is three.
fn credits(text: &str) -> Vec<String> {
    use delune_core::album_match::artist_key;
    text.split([',', ';', '/', '•', '&', '+', '|'])
        .flat_map(|credit| {
            let words = delune_core::text::words(credit);
            words
                .split(|w| CREDIT_JOINS.contains(&w.as_str()))
                .filter(|run| !run.is_empty())
                .map(|run| artist_key(&run.join(" ")))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Words that join two artists in one credit.
const CREDIT_JOINS: &[&str] = &["and", "feat", "ft", "featuring", "with", "x", "vs"];

/// Whether `lead` (an [`artist_key`](delune_core::album_match::artist_key)) is one of the artists
/// credited in `theirs`: "Ann Vale & Bo Rix" credits "Ann Vale", but "Velvet Harbor" doesn't
/// credit "Velvet".
fn credited(theirs: &str, lead: &str) -> bool {
    // Each credit between separators ("," ";" "/" "•" "&" "+"), and each run of words between
    // joins in it, is one artist.
    credits(theirs).iter().any(|c| c == lead)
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

/// Each song's id in the library, in the playlist's order; `None` for songs it
/// doesn't have.
async fn find_in_library(navidrome: &delune_navidrome::Client, songs: &[MirrorSong]) -> Vec<Option<String>> {
    let mut searches = Vec::with_capacity(songs.len());
    for song in songs {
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
    songs.iter().zip(&searches).map(|(song, found)| pick(found, song).map(|s| s.id.clone())).collect()
}

/// Look up which of saved playlist `id`'s songs the library has, in the
/// background, and tell clients. One look at a time per playlist.
pub fn check(app: &AppState, id: &str) {
    let Some(navidrome) = app.navidrome.clone() else { return };
    if !app.mirrors.checking.lock().unwrap_or_else(PoisonError::into_inner).insert(id.to_owned()) {
        return;
    }
    let (app, id) = (app.clone(), id.to_owned());
    tokio::spawn(async move {
        if let Some(mirror) = app.mirrors.by_id(&id) {
            let found = find_in_library(&navidrome, &mirror.songs).await;
            let have: Vec<bool> = found.iter().map(Option::is_some).collect();
            app.mirrors.checked(&id, &mirror.songs, &have);
        }
        app.mirrors.checking.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        crate::events::changed(&app, crate::events::Topic::Playlists);
    });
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

    let found = find_in_library(navidrome, &mirror.songs).await;
    let mut each = found.iter().cloned();
    let (ids, missing) = in_order(&mirror.songs, |_| each.next().flatten());
    if mirror.saved {
        let have: Vec<bool> = found.iter().map(Option::is_some).collect();
        app.mirrors.checked(&mirror.id, &mirror.songs, &have);
        crate::events::changed(app, crate::events::Topic::Playlists);
    }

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

/// After a hunt of `owner`'s was imported (from playlist `title`, if any): once
/// Navidrome has scanned, sync their mirrors of that playlist again so the new songs
/// join, and look again at which songs their saved playlists with that album have.
/// Best effort, in the background.
pub fn after_import(app: &AppState, owner: &str, title: Option<&str>, artist: &str, album: &str) {
    if app.navidrome.is_none() {
        return;
    }
    let keys: Vec<String> = {
        let mut planned = app.mirrors.planned.lock().unwrap_or_else(PoisonError::into_inner);
        title
            .map(|title| app.mirrors.named(owner, title))
            .unwrap_or_default()
            .into_iter()
            .filter(|key| planned.insert((owner.to_owned(), key.clone())))
            .collect()
    };
    let same = |a: &MirrorAlbum| {
        names_match(&normalize(&a.artist), &normalize(artist)) && names_match(&normalize(&a.album), &normalize(album))
    };
    let ids: Vec<String> = {
        let mut checking = app.mirrors.checking.lock().unwrap_or_else(PoisonError::into_inner);
        app.mirrors
            .saved_by(owner)
            .into_iter()
            .filter(|m| !keys.contains(&m.key) && m.albums.iter().any(same))
            .map(|m| m.id)
            .filter(|id| checking.insert(id.clone()))
            .collect()
    };
    if keys.is_empty() && ids.is_empty() {
        return;
    }
    let (app, owner) = (app.clone(), owner.to_owned());
    tokio::spawn(async move {
        tokio::time::sleep(SCAN_WAIT).await;
        let Some(navidrome) = app.navidrome.clone() else { return };
        for _ in 0..120 {
            match navidrome.scan_status().await {
                Ok(status) if status.scanning => tokio::time::sleep(Duration::from_secs(5)).await,
                _ => break,
            }
        }
        for key in keys {
            app.mirrors.planned.lock().unwrap_or_else(PoisonError::into_inner).remove(&(owner.clone(), key.clone()));
            if let Err(error) = sync(&app, &owner, &key).await {
                tracing::warn!(%error, %owner, "couldn't bring a Navidrome playlist up to date after an import");
            }
        }
        for id in ids {
            if let Some(mirror) = app.mirrors.by_id(&id) {
                let found = find_in_library(&navidrome, &mirror.songs).await;
                let have: Vec<bool> = found.iter().map(Option::is_some).collect();
                app.mirrors.checked(&id, &mirror.songs, &have);
            }
            app.mirrors.checking.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        }
        crate::events::changed(&app, crate::events::Topic::Playlists);
    });
}

/// Whether saved playlist `id`'s songs are about to be looked for in the library.
#[must_use]
pub fn being_checked(app: &AppState, id: &str) -> bool {
    app.mirrors.checking.lock().unwrap_or_else(PoisonError::into_inner).contains(id)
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
        MirrorSong {
            title: title.into(),
            artist: Some(artist.into()),
            album: album.map(Into::into),
            duration_secs: None,
            on: None,
            have: false,
        }
    }

    /// A playlist's song against a library song, by the shared table (fixtures/matching/tracks.json)
    /// and a lead artist however it's credited.
    /// The oracle (fixtures/matching/oracle.json): a playlist song read from a file name against
    /// a library song, by the same artist.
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
        let wrong: Vec<String> = oracle
            .pairs
            .iter()
            .filter(|(file, title, owned, ..)| {
                let mine = song("1", title, &oracle.artist, &oracle.album);
                let (titles, loose) = delune_core::song_match::file_readings(file, &[&oracle.artist, &oracle.album]);
                let owns = titles.iter().any(|t| fits_by(&mine, &wanted(t, &oracle.artist, None), &[1, 2]))
                    || loose.iter().any(|t| fits_by(&mine, &wanted(t, &oracle.artist, None), &[3]));
                owns != (*owned == 1)
            })
            .map(|(file, title, owned, ..)| format!("{file:?} against {title:?}: {owned}"))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(40)].join("\n"));
    }

    /// A library song credited to several artists is each one's, whatever splits them.
    #[test]
    fn a_short_title_is_not_a_longer_one() {
        for (title, theirs) in
            [("Love", "Love song"), ("Harbor Rain", "Rain"), ("Rain", "Harbor Rain"), ("Moon", "Paper Moon")]
        {
            let mine = song("1", theirs, "Velvet Harbor", "Glass Hours");
            assert!(!fits(&mine, &wanted(title, "Velvet Harbor", None)), "{title:?} against {theirs:?}");
        }
        let mine = song("1", "Glass Hours (Official Audio)", "Velvet Harbor", "Glass Hours");
        assert!(fits(&mine, &wanted("Glass Hours", "Velvet Harbor", None)), "a decoration only");
    }

    /// A credit is a whole artist: "Queen" isn't "Queen Latifah", either way round. Any artist
    /// the playlist credits is enough: a duet is each one's.
    #[test]
    fn an_artist_is_a_whole_credit() {
        for (wanted_artist, theirs) in [("Queen", "Queen Latifah"), ("Queen Latifah", "Queen"), ("Ann", "Joanna Vale")]
        {
            let mine = song("1", "Glass Hours", theirs, "Glass Hours");
            assert!(!fits(&mine, &wanted("Glass Hours", wanted_artist, None)), "{wanted_artist:?} against {theirs:?}");
        }
        for (wanted_artist, theirs) in [
            ("Queen", "Queen"),
            ("Queen", "Queen & Bo Rix"),
            ("Ann Vale, Bo Rix", "Bo Rix"),
            ("Ann Vale with Bo Rix", "Bo Rix"),
            ("Ann Vale feat. Bo Rix", "Bo Rix & Mira Okonkwo"),
            ("AC/DC", "AC/DC"),
            ("The Velvet Harbor", "Velvet Harbor"),
        ] {
            let mine = song("1", "Glass Hours", theirs, "Glass Hours");
            assert!(fits(&mine, &wanted("Glass Hours", wanted_artist, None)), "{wanted_artist:?} against {theirs:?}");
        }
    }

    #[test]
    fn every_credit_separator() {
        let credits = [
            "Velvet Harbor, Bo Rix",
            "Bo Rix, Velvet Harbor",
            "Bo Rix; Velvet Harbor",
            "Bo Rix;Velvet Harbor",
            "Bo Rix/Velvet Harbor",
            "Bo Rix / Velvet Harbor",
            "Bo Rix • Velvet Harbor",
            "Bo Rix & Velvet Harbor",
            "Bo Rix + Velvet Harbor",
            "Bo Rix | Velvet Harbor",
            "Bo Rix x Velvet Harbor",
            "Bo Rix X Velvet Harbor",
            "Bo Rix and Velvet Harbor",
            "Bo Rix vs. Velvet Harbor",
            "Bo Rix feat. Velvet Harbor",
            "Bo Rix ft Velvet Harbor",
            "Bo Rix featuring Velvet Harbor",
            "Bo Rix with Velvet Harbor",
            "The Velvet Harbor; Bo Rix",
        ];
        for credit in credits {
            for wanted_artist in ["Velvet Harbor", "The Velvet Harbor", "velvet harbor"] {
                let mine = song("1", "Glass Hours", credit, "Glass Hours");
                assert!(fits(&mine, &wanted("Glass Hours", wanted_artist, None)), "{credit:?} for {wanted_artist:?}");
                assert!(!fits(&mine, &wanted("Glass Hours Again", wanted_artist, None)), "{credit:?}");
            }
            assert!(credited(credit, &delune_core::album_match::artist_key("Velvet Harbor")), "{credit:?}");
            assert!(!fits(
                &song("1", "Glass Hours", credit, "Glass Hours"),
                &wanted("Glass Hours", "Quiet Orbit", None)
            ));
        }
        assert!(!credited("Bo Rix; Quiet Orbit", &delune_core::album_match::artist_key("Velvet Harbor")));
    }

    #[test]
    fn a_playlist_song_is_had_by_the_shared_table() {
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
        struct Table {
            artist: String,
            album: String,
            cases: Vec<Case>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/tracks.json");
        let table: Table = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let credits = [
            ("Velvet Harbor", true),
            ("Velvet Harbor feat. Bo Rix", true),
            ("Velvet Harbor ft. Bo Rix", true),
            ("Velvet Harbor, Bo Rix", true),
            ("The Velvet Harbor", true),
            ("VELVET HARBOR", true),
            ("Velvét Harbor", true),
            ("Quiet Orbit", false),
            // Only a whole credit: "Velvet" isn't "Velvet Harbor" (main's floor took any name it held).
            ("Velvet", false),
            ("Mira Okonkwo, Velvet Harbor", true),
            ("Mira Okonkwo with Velvet Harbor", true),
        ];
        let mut wrong = Vec::new();
        for c in table.cases.iter().filter(|c| c.id.contains("-plain-") || !c.id.starts_with(char::is_numeric)) {
            let context =
                [c.artist.as_ref().unwrap_or(&table.artist).as_str(), c.album.as_ref().unwrap_or(&table.album)];
            let (titles, loose) = delune_core::song_match::file_readings(&c.file, &context);
            let mine = song("1", &c.library, "Velvet Harbor", "Glass Hours");
            for (credit, same_artist) in credits {
                let had = titles.iter().any(|title| fits_by(&mine, &wanted(title, credit, None), &[1, 2]))
                    || loose.iter().any(|title| fits_by(&mine, &wanted(title, credit, None), &[3]));
                let title = &titles[0];
                if had != (c.owned && same_artist) {
                    wrong.push(format!("{}: {title:?} by {credit:?} against {:?}", c.id, c.library));
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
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
