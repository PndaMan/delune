//! Each person's album diary, and their album and song ratings in Navidrome.
//!
//! An album is logged for someone when it arrives in the library for them, when they
//! play most of it through (read from their own Navidrome plays), or when they add it
//! themselves. Logging one they didn't add by hand sends one short notification
//! ("Rate Untrue?"), at most [`NOTIFY_PER_DAY`] a day.
//!
//! Ratings are Navidrome's own (`setRating`), which are per user: delune reads and
//! sets them only through that person's own Navidrome sign-in, the API key made for
//! them at sign-in or delune's configured account for its owner. Without one it
//! refuses (`cant-rate`); it never rates through anyone else's account. An album with
//! no rating is offered the average of its song ratings, which is never applied
//! unless the person taps it.
//!
//! Navidrome's ratings come first. Every few hours (and when someone first opens their
//! diary) delune reads everything a person rated in Navidrome: albums they rated that
//! aren't in their diary are added quietly, and every entry takes Navidrome's rating.
//!
//! Ratings in the library's files follow the library owner's (the Navidrome account
//! in delune's config) both ways: a song rated on one side only is filled in on the
//! other, and when both are rated differently Navidrome's wins and is written to the
//! file. Files delune imported from downloads never give Navidrome a rating: theirs
//! came from whoever shared them. Only the rating field in a file is ever written (see
//! [`delune_library::rating`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, Diary, DiaryAdd, DiaryAlbum, DiaryEntry, DiaryNote, DiarySong, DiarySource, NotificationKind,
    RatingUpdate,
};
use delune_navidrome::{Album, AlbumWithSongs, Client, Song};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

const STORE_KEY: &str = "diary";
const SYNC_KEY: &str = "rating-sync";
/// The longest note kept.
pub const NOTE_CHARS: usize = 280;
/// Entries kept per person.
const KEEP: usize = 5000;
/// An album logged this recently isn't logged again by itself.
const RELOG_AFTER: u64 = 30 * 86_400;
/// Diary notifications per person per day; past that, albums are logged quietly.
pub const NOTIFY_PER_DAY: usize = 2;
/// How often everyone's recent plays are looked at.
const PLAYS_EVERY: Duration = Duration::from_secs(20 * 60);
/// Songs count as played through when played this recently.
const PLAYED_WITHIN: u64 = 3 * 86_400;
/// How often everyone's Navidrome ratings, and the files', are read.
const FILES_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Songs asked of Navidrome per page, and pages at most.
const PAGE: u32 = 500;
const PAGES: u32 = 400;
/// Giving Navidrome a moment to notice an import before looking for it.
const SCAN_WAIT: Duration = Duration::from_secs(30);
const AUDIO: [&str; 6] = ["flac", "mp3", "ogg", "oga", "opus", "m4a"];

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

fn cant_rate() -> Response {
    error(StatusCode::CONFLICT, "cant-rate", "delune can't reach your Navidrome ratings. Sign in again.")
}

/// One person's diary.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Person {
    #[serde(default)]
    entries: Vec<DiaryEntry>,
    /// Plays up to this time (Unix seconds) have been looked at. `None` until the
    /// first look, which starts from then rather than logging old plays.
    #[serde(default)]
    plays_seen: Option<u64>,
    /// When diary notifications were sent, for the daily limit.
    #[serde(default)]
    notified: Vec<u64>,
    /// When their Navidrome ratings were last read in full. `None` until the first time.
    #[serde(default)]
    ratings_read: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct FileSync {
    /// Navidrome song id to its file, relative to the library, from the last sync.
    #[serde(default)]
    paths: BTreeMap<String, String>,
    /// Library folders (relative) delune imported downloads into. Their files' ratings
    /// came from elsewhere, so they never fill Navidrome's.
    #[serde(default)]
    imported: BTreeSet<String>,
    /// Files (relative) in those folders whose rating is the library's own after all:
    /// better copies that took the rating of the one they replaced.
    #[serde(default)]
    ours: BTreeSet<String>,
    /// When delune first imported into each of those folders (Unix seconds). Never
    /// pruned: Split albums goes by it to tell which of two spellings came first.
    #[serde(default)]
    imported_at: BTreeMap<String, u64>,
    #[serde(default)]
    last_run: u64,
}

/// Everyone's diaries, and the file rating sync.
#[derive(Debug, Default)]
pub struct Diaries {
    store: Option<Arc<Database>>,
    people: Mutex<BTreeMap<String, Person>>,
    files: Mutex<FileSync>,
    syncing: AtomicBool,
    /// People whose Navidrome ratings are being read right now.
    reading: Mutex<BTreeSet<String>>,
}

impl Diaries {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        Self {
            store: Some(db.clone()),
            people: Mutex::new(db.load(STORE_KEY).unwrap_or_default()),
            files: Mutex::new(db.load(SYNC_KEY).unwrap_or_default()),
            syncing: AtomicBool::new(false),
            reading: Mutex::default(),
        }
    }

    fn with_person<T>(&self, username: &str, change: impl FnOnce(&mut Person) -> T) -> T {
        let mut people = self.people.lock().unwrap_or_else(PoisonError::into_inner);
        let person = people.entry(username.to_owned()).or_default();
        let out = change(person);
        if let Some(db) = &self.store {
            db.save(STORE_KEY, &*people);
        }
        out
    }

    fn entries(&self, username: &str) -> Vec<DiaryEntry> {
        let people = self.people.lock().unwrap_or_else(PoisonError::into_inner);
        let mut entries = people.get(username).map(|p| p.entries.clone()).unwrap_or_default();
        entries.sort_by(|a, b| b.logged_at.cmp(&a.logged_at).then_with(|| b.id.cmp(&a.id)));
        entries
    }

    fn with_files<T>(&self, change: impl FnOnce(&mut FileSync) -> T) -> T {
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let out = change(&mut files);
        if let Some(db) = &self.store {
            db.save(SYNC_KEY, &*files);
        }
        out
    }

    /// Remember library folders (relative) that delune imported downloads into.
    pub fn imported_into(&self, folders: impl IntoIterator<Item = String>) {
        self.imported_into_at(folders, now());
    }

    /// [`Self::imported_into`] at `at` (Unix seconds); the first time a folder is told
    /// of is the one kept.
    pub(crate) fn imported_into_at(&self, folders: impl IntoIterator<Item = String>, at: u64) {
        let folders: Vec<String> = folders.into_iter().filter(|f| !f.is_empty()).collect();
        if !folders.is_empty() {
            self.with_files(|sync| {
                for folder in &folders {
                    sync.imported_at.entry(folder.clone()).or_insert(at);
                }
                sync.imported.extend(folders);
            });
        }
    }

    /// When delune first imported into each library folder (relative), as far back as
    /// the record goes.
    pub fn import_times(&self) -> BTreeMap<String, u64> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner).imported_at.clone()
    }

    /// Files (relative) that took the library's own rating when they replaced a copy:
    /// theirs may fill Navidrome's, wherever they came from.
    pub fn rated_by_us(&self, files: impl IntoIterator<Item = String>) {
        let files: Vec<String> = files.into_iter().filter(|f| !f.is_empty()).collect();
        if !files.is_empty() {
            self.with_files(|sync| sync.ours.extend(files));
        }
    }

    pub(crate) fn ours(&self) -> BTreeSet<String> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner).ours.clone()
    }

    fn imported_folders(&self) -> BTreeSet<String> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner).imported.clone()
    }

    fn path_of(&self, song_id: &str) -> Option<String> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner).paths.get(song_id).cloned()
    }

    /// Log `entry` for `username` unless the album was logged lately. Returns whether
    /// it was logged and whether a notification is still allowed today.
    fn log(&self, username: &str, entry: DiaryEntry, by_hand: bool) -> Option<(DiaryEntry, bool)> {
        self.with_person(username, |person| {
            let recent = person
                .entries
                .iter()
                .any(|e| e.album_id == entry.album_id && entry.logged_at.saturating_sub(e.logged_at) < RELOG_AFTER);
            if recent && !by_hand {
                return None;
            }
            person.entries.push(entry.clone());
            if person.entries.len() > KEEP {
                person.entries.sort_by_key(|e| e.logged_at);
                let excess = person.entries.len() - KEEP;
                person.entries.drain(..excess);
            }
            let at = entry.logged_at;
            person.notified.retain(|t| at.saturating_sub(*t) < 86_400);
            let may_notify = !by_hand && person.notified.len() < NOTIFY_PER_DAY;
            if may_notify {
                person.notified.push(at);
            }
            Some((entry, may_notify))
        })
    }

    /// Keep what Navidrome now says about an album's rating on `username`'s entries.
    fn remember(&self, username: &str, album_id: &str, rating: Option<u8>, suggested: Option<u8>) {
        let changed = {
            let people = self.people.lock().unwrap_or_else(PoisonError::into_inner);
            people.get(username).is_some_and(|p| {
                p.entries.iter().any(|e| e.album_id == album_id && (e.rating != rating || e.suggested != suggested))
            })
        };
        if changed {
            self.with_person(username, |person| {
                for e in person.entries.iter_mut().filter(|e| e.album_id == album_id) {
                    e.rating = rating;
                    e.suggested = suggested;
                }
            });
        }
    }

    fn ratings_read(&self, username: &str) -> Option<u64> {
        self.people.lock().unwrap_or_else(PoisonError::into_inner).get(username).and_then(|p| p.ratings_read)
    }

    #[cfg(test)]
    pub(crate) fn set_plays_seen_for_tests(&self, username: &str, at: u64) {
        self.with_person(username, |p| p.plays_seen = Some(at));
    }
}

/// `username`'s own Navidrome connection: delune's configured account if it's theirs,
/// otherwise the API key made for them. `None` when delune has neither: it never
/// falls back to someone else's account.
#[must_use]
pub fn client_for(app: &AppState, username: &str) -> Option<Client> {
    let (url, own) = app.navidrome_account.as_ref()?;
    if own.eq_ignore_ascii_case(username) {
        return app.navidrome.clone();
    }
    let key = app.navidrome_keys.key(username)?;
    Client::with_api_key(url, username, &key).ok()
}

/// Whether `username` is the library owner, whose ratings the files follow.
fn owns_files(app: &AppState, username: &str) -> bool {
    app.library.library_dir.is_some()
        && app.navidrome.is_some()
        && app.navidrome_account.as_ref().is_some_and(|(_, own)| own.eq_ignore_ascii_case(username))
}

/// The average of the song ratings, rounded half up, when at least a third of the
/// songs (and at least one) are rated.
#[must_use]
pub fn suggest(ratings: &[Option<u8>]) -> Option<u8> {
    let rated: Vec<u32> = ratings.iter().flatten().filter(|r| (1..=5).contains(*r)).map(|r| u32::from(*r)).collect();
    let count = u32::try_from(rated.len()).ok()?;
    let songs = u32::try_from(ratings.len()).ok()?;
    if count == 0 || count * 3 < songs {
        return None;
    }
    let sum: u32 = rated.iter().sum();
    u8::try_from((sum * 2 + count) / (count * 2)).ok()
}

/// Whether most of an album was played since `since`: three quarters of its songs
/// (every song of a one- or two-song release).
#[must_use]
pub fn mostly_played(played: &[Option<u64>], since: u64) -> bool {
    let songs = played.len();
    let recent = played.iter().filter(|p| p.is_some_and(|t| t >= since)).count();
    songs > 0 && if songs <= 2 { recent == songs } else { recent * 4 >= songs * 3 }
}

fn seconds(stamp: Option<&str>) -> Option<u64> {
    stamp?.parse::<jiff::Timestamp>().ok().and_then(|t| u64::try_from(t.as_second()).ok())
}

fn cover_of(id: &str, cover_art: Option<&str>) -> String {
    let art = cover_art.map_or_else(|| format!("al-{id}"), str::to_owned);
    let encoded: String = url::form_urlencoded::byte_serialize(art.as_bytes()).collect();
    format!("/api/v1/library/cover/{encoded}")
}

fn rating(value: Option<u8>) -> Option<u8> {
    value.filter(|r| (1..=5).contains(r))
}

/// An album as someone sees it, with their ratings.
fn album_view(album: &AlbumWithSongs, entry: Option<DiaryEntry>) -> DiaryAlbum {
    let songs: Vec<DiarySong> = album
        .song
        .iter()
        .map(|s| DiarySong {
            id: s.id.clone(),
            title: s.title.clone(),
            track: s.track,
            disc: s.disc_number,
            duration_secs: s.duration,
            rating: rating(s.user_rating),
        })
        .collect();
    let album_rating = rating(album.user_rating);
    let suggested =
        if album_rating.is_some() { None } else { suggest(&songs.iter().map(|s| s.rating).collect::<Vec<_>>()) };
    DiaryAlbum {
        id: album.id.clone(),
        album: album.name.clone(),
        artist: album.artist.clone(),
        year: album.year,
        cover: Some(cover_of(&album.id, album.cover_art.as_deref())),
        rating: album_rating,
        suggested,
        songs,
        entry,
    }
}

fn new_entry(album: &AlbumWithSongs, source: DiarySource, mine: bool, note: Option<String>) -> DiaryEntry {
    let view = album_view(album, None);
    DiaryEntry {
        id: crate::store::new_id("d"),
        album_id: album.id.clone(),
        album: album.name.clone(),
        artist: album.artist.clone(),
        year: album.year,
        cover: view.cover,
        logged_at: now(),
        source,
        // Ratings read through someone else's account aren't theirs.
        rating: if mine { view.rating } else { None },
        suggested: if mine { view.suggested } else { None },
        note,
    }
}

/// The notification for an album logged for someone: "Rate Untrue?", with the
/// artist, never cut short. A title too long for a lock screen moves to the body.
#[must_use]
pub fn notification_text(album: &str, artist: Option<&str>) -> (String, Option<String>) {
    let title = format!("Rate {}?", album.trim());
    if title.chars().count() <= crate::notifications::TITLE_CHARS {
        (title, artist.map(str::to_owned))
    } else {
        ("Rate this one?".to_owned(), Some(album.trim().to_owned()))
    }
}

fn tell(app: &AppState, username: &str, entry: &DiaryEntry) {
    let (title, detail) = notification_text(&entry.album, entry.artist.as_deref());
    let about = crate::notifications::About::album(entry.artist.as_deref(), &entry.album).cover(entry.cover.as_deref());
    app.notifications.notify_about(
        username,
        NotificationKind::DiaryAdded,
        title,
        detail,
        &format!("/diary/{}", entry.album_id),
        about,
    );
}

fn changed(app: &AppState) {
    crate::events::changed(app, crate::events::Topic::Diary);
}

/// Log `album` for `username` by itself (not by hand), and tell them.
async fn log_for(app: &AppState, username: &str, album_id: &str, source: DiarySource) -> Option<DiaryEntry> {
    let (album, mine) = match client_for(app, username) {
        Some(client) => (client.album(album_id).await.ok()?, true),
        None => (app.navidrome.as_ref()?.album(album_id).await.ok()?, false),
    };
    let (entry, notify) = app.diaries.log(username, new_entry(&album, source, mine, None), false)?;
    if notify {
        tell(app, username, &entry);
    }
    tracing::info!(%username, album = %entry.album, ?source, "logged an album in the diary");
    changed(app);
    Some(entry)
}

/// An album reached the library for `username`: once Navidrome has it, log it in
/// their diary. Best effort, in the background.
pub fn imported(app: &AppState, username: &str, artist: &str, album: &str) {
    let Some(navidrome) = app.navidrome.clone() else { return };
    let (app, username, artist, album) = (app.clone(), username.to_owned(), artist.to_owned(), album.to_owned());
    tokio::spawn(async move {
        tokio::time::sleep(SCAN_WAIT).await;
        for _ in 0..120 {
            match navidrome.scan_status().await {
                Ok(status) if status.scanning => tokio::time::sleep(Duration::from_secs(5)).await,
                _ => break,
            }
        }
        if let Some(id) = find_album(&navidrome, Some(&artist), &album).await {
            log_for(&app, &username, &id, DiarySource::Imported).await;
        } else {
            tracing::info!(%username, %album, "couldn't find an imported album in Navidrome for the diary");
        }
    });
}

/// Navidrome's id for an album, by its names.
async fn find_album(client: &Client, artist: Option<&str>, album: &str) -> Option<String> {
    use crate::artwork::{names_match, normalize};
    let found = client.search(album, 20, 0).await.ok()?;
    let wanted = normalize(album);
    found
        .album
        .into_iter()
        .find(|a| {
            names_match(&wanted, &normalize(&a.name))
                && artist.is_none_or(|artist| {
                    names_match(&normalize(artist), &normalize(a.artist.as_deref().unwrap_or_default()))
                })
        })
        .map(|a| a.id)
}

/// Look at `username`'s recent plays and log albums they played through.
pub async fn check_plays(app: &AppState, username: &str) {
    let Some(client) = client_for(app, username) else { return };
    let seen =
        app.diaries.people.lock().unwrap_or_else(PoisonError::into_inner).get(username).and_then(|p| p.plays_seen);
    let start = now();
    let Some(seen) = seen else {
        // From now on; old plays aren't logged.
        app.diaries.with_person(username, |p| p.plays_seen = Some(start));
        return;
    };
    let Ok(recent) = client.album_list("recent", 0, 30).await else { return };
    let mut latest = seen;
    for album in recent {
        let Some(played) = seconds(album.played.as_deref()) else { continue };
        if played <= seen {
            continue;
        }
        latest = latest.max(played);
        let Ok(full) = client.album(&album.id).await else { continue };
        let plays: Vec<Option<u64>> = full.song.iter().map(|s| seconds(s.played.as_deref())).collect();
        if mostly_played(&plays, played.saturating_sub(PLAYED_WITHIN)) {
            log_for(app, username, &album.id, DiarySource::Played).await;
        }
    }
    app.diaries.with_person(username, |p| p.plays_seen = Some(latest));
}

// ---- Navidrome's ratings -----------------------------------------------------------

/// One album's songs as Navidrome lists them for someone: their ratings, the latest
/// play, and one song for the album's names.
#[derive(Debug, Default)]
struct AlbumSongs {
    ratings: Vec<Option<u8>>,
    played: Option<u64>,
    first: Option<Song>,
}

/// Everything someone rated in Navidrome: rated albums (`getAlbumList2` `highest`)
/// and every song's rating, by album (`search3`), page by page to the end.
async fn read_rated(
    client: &Client,
) -> Result<(BTreeMap<String, Album>, BTreeMap<String, AlbumSongs>), delune_navidrome::Error> {
    let full = usize::try_from(PAGE).unwrap_or(usize::MAX);
    let mut albums = BTreeMap::new();
    for page in 0..PAGES {
        let batch = client.album_list("highest", page * PAGE, PAGE).await?;
        let short = batch.len() < full;
        let mut unrated = false;
        for album in batch {
            if rating(album.user_rating).is_some() {
                albums.insert(album.id.clone(), album);
            } else {
                // Highest first: the rest aren't rated.
                unrated = true;
            }
        }
        if short || unrated {
            break;
        }
    }
    let mut songs: BTreeMap<String, AlbumSongs> = BTreeMap::new();
    for page in 0..PAGES {
        let batch = client.songs(page * PAGE, PAGE).await?;
        let short = batch.len() < full;
        for song in batch {
            let Some(album_id) = song.album_id.clone() else { continue };
            let album = songs.entry(album_id).or_default();
            album.ratings.push(rating(song.user_rating));
            album.played = album.played.max(seconds(song.played.as_deref()));
            if album.first.is_none() {
                album.first = Some(song);
            }
        }
        if short {
            break;
        }
    }
    Ok((albums, songs))
}

/// Give `person`'s diary what Navidrome says: every entry takes Navidrome's rating, and
/// albums they rated (or rated songs of) that aren't in it are added, dated from their
/// last play, or as imported when they never played it. Returns how many were added.
fn take_ratings(
    person: &mut Person,
    albums: &BTreeMap<String, Album>,
    songs: &BTreeMap<String, AlbumSongs>,
    at: u64,
) -> usize {
    let rated_songs = |id: &str| songs.get(id).map(|s| s.ratings.as_slice()).unwrap_or_default();
    for entry in &mut person.entries {
        // An album no longer in the library keeps what it had.
        if !albums.contains_key(&entry.album_id) && !songs.contains_key(&entry.album_id) {
            continue;
        }
        let rated = albums.get(&entry.album_id).and_then(|a| rating(a.user_rating));
        entry.rating = rated;
        entry.suggested = if rated.is_some() { None } else { suggest(rated_songs(&entry.album_id)) };
    }
    let logged: BTreeSet<String> = person.entries.iter().map(|e| e.album_id.clone()).collect();
    let rated: BTreeSet<&String> = albums
        .keys()
        .chain(songs.iter().filter(|(_, s)| s.ratings.iter().any(Option::is_some)).map(|(id, _)| id))
        .filter(|id| !logged.contains(*id))
        .collect();
    let added = rated.len();
    for id in rated {
        let album = albums.get(id);
        let first = songs.get(id).and_then(|s| s.first.as_ref());
        let played = album.and_then(|a| seconds(a.played.as_deref())).max(songs.get(id).and_then(|s| s.played));
        let (logged_at, source) = match played {
            Some(played) => (played, DiarySource::Played),
            None => (album.and_then(|a| seconds(a.created.as_deref())).unwrap_or(at), DiarySource::Imported),
        };
        let stars = album.and_then(|a| rating(a.user_rating));
        person.entries.push(DiaryEntry {
            id: crate::store::new_id("d"),
            album_id: id.clone(),
            album: album.map(|a| a.name.clone()).or_else(|| first.and_then(|s| s.album.clone())).unwrap_or_default(),
            artist: album.and_then(|a| a.artist.clone()).or_else(|| first.and_then(|s| s.artist.clone())),
            year: album.and_then(|a| a.year).or_else(|| first.and_then(|s| s.year)),
            cover: Some(cover_of(
                id,
                album.and_then(|a| a.cover_art.as_deref()).or_else(|| first.and_then(|s| s.cover_art.as_deref())),
            )),
            logged_at,
            source,
            rating: stars,
            suggested: if stars.is_some() { None } else { suggest(rated_songs(id)) },
            note: None,
        });
    }
    if person.entries.len() > KEEP {
        person.entries.sort_by_key(|e| e.logged_at);
        let excess = person.entries.len() - KEEP;
        person.entries.drain(..excess);
    }
    person.ratings_read = Some(at);
    added
}

/// Read everything `username` rated in Navidrome, through their own sign-in, into
/// their diary. Nothing is sent to them about it. Returns how many albums were added.
///
/// # Errors
///
/// When Navidrome can't be read; the diary is left as it was.
pub async fn read_ratings(app: &AppState, username: &str) -> Result<usize, String> {
    let Some(client) = client_for(app, username) else { return Ok(0) };
    if !app.diaries.reading.lock().unwrap_or_else(PoisonError::into_inner).insert(username.to_owned()) {
        return Ok(0);
    }
    let result = read_rated(&client).await;
    app.diaries.reading.lock().unwrap_or_else(PoisonError::into_inner).remove(username);
    let (albums, songs) = result.map_err(|e| e.to_string())?;
    let added = app.diaries.with_person(username, |person| take_ratings(person, &albums, &songs, now()));
    tracing::info!(%username, albums = albums.len(), added, "read Navidrome's ratings into the diary");
    changed(app);
    Ok(added)
}

/// Everyone delune can read plays for.
fn people(app: &AppState) -> Vec<String> {
    let mut people = app.navidrome_keys.people();
    if let Some((_, own)) = &app.navidrome_account
        && !people.iter().any(|p| p.eq_ignore_ascii_case(own))
    {
        people.push(own.clone());
    }
    people
}

/// Start looking at plays and file ratings. Call once at startup.
pub fn start(app: &AppState) {
    if app.navidrome.is_none() {
        return;
    }
    let plays = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(PLAYS_EVERY);
        loop {
            every.tick().await;
            for username in people(&plays) {
                check_plays(&plays, &username).await;
            }
        }
    });
    let files = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut every = tokio::time::interval(FILES_EVERY);
        loop {
            every.tick().await;
            for username in people(&files) {
                if let Err(error) = read_ratings(&files, &username).await {
                    tracing::warn!(%error, %username, "couldn't read Navidrome's ratings");
                }
            }
            if let Err(error) = sync_files(&files).await {
                tracing::warn!(%error, "couldn't compare file ratings with Navidrome's");
            }
        }
    });
}

// ---- File ratings ----------------------------------------------------------------

/// What to do about one song's two ratings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Agree,
    /// Neither has one.
    Nothing,
    /// Give Navidrome the file's.
    FillNavidrome(u8),
    /// Give the file Navidrome's.
    FillFile(u8),
    /// Both rated, differently: Navidrome's wins, written over the file's.
    ReplaceFile(u8),
}

/// Fills the side that has no rating; when both differ, Navidrome's wins.
#[must_use]
pub const fn step(navidrome: Option<u8>, file: Option<u8>) -> Step {
    match (navidrome, file) {
        (None, None) => Step::Nothing,
        (None, Some(f)) => Step::FillNavidrome(f),
        (Some(n), None) => Step::FillFile(n),
        (Some(n), Some(f)) if n == f => Step::Agree,
        (Some(n), Some(_)) => Step::ReplaceFile(n),
    }
}

/// Write Navidrome's `stars` to the file, touching only its rating fields.
async fn write_file(path: PathBuf, stars: u8) -> Result<(), String> {
    tokio::task::spawn_blocking(move || delune_library::rating::replace(&path, stars))
        .await
        .map_err(|e| e.to_string())?
}

/// What matches a file to a song: album, disc, track and title, compared loosely.
fn match_key(album: Option<&str>, disc: Option<u32>, track: Option<u32>, title: &str) -> Option<String> {
    use crate::artwork::normalize;
    let title = normalize(title);
    if title.is_empty() {
        return None;
    }
    Some(format!("{}\u{1f}{}\u{1f}{}\u{1f}{title}", normalize(album.unwrap_or_default()), disc.unwrap_or(1), track?))
}

/// A file in the library: where it is, what it says it is, and its rating.
#[derive(Debug, Clone)]
struct LibraryFile {
    relative: String,
    key: Option<String>,
    rating: Option<u8>,
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<LibraryFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        // Hidden folders hold the trash and other tools' data.
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            walk(root, &path, out);
        } else if kind.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
        {
            let Ok(relative) = path.strip_prefix(root) else { continue };
            let tags = delune_library::rating::track_tags(&path).unwrap_or_default();
            let key = tags.title.as_deref().and_then(|t| match_key(tags.album.as_deref(), tags.disc, tags.track, t));
            let rating = delune_library::rating::read(&path).ok().flatten();
            out.push(LibraryFile { relative: relative.to_string_lossy().into_owned(), key, rating });
        }
    }
}

/// Whether the file at `relative` is in one of `folders` (or below one).
fn in_folders(relative: &str, folders: &BTreeSet<String>) -> bool {
    folders.iter().any(|folder| {
        let folder = folder.trim_end_matches('/');
        relative.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
    })
}

/// `relative` inside `root`, or `None` when it would lead anywhere else.
fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    path.components().all(|c| matches!(c, Component::Normal(_))).then(|| root.join(path))
}

/// Compare every file's rating with the owner's Navidrome ratings: fill in whichever
/// side has none, and where both differ write Navidrome's to the file.
///
/// # Errors
///
/// When Navidrome can't be read.
pub async fn sync_files(app: &AppState) -> Result<(), String> {
    let (Some(root), Some(client)) = (app.library.library_dir.clone(), app.navidrome.clone()) else {
        return Ok(());
    };
    if app.diaries.syncing.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = sync_files_with(app, &root, &client).await;
    app.diaries.syncing.store(false, Ordering::SeqCst);
    result
}

async fn sync_files_with(app: &AppState, root: &Path, client: &Client) -> Result<(), String> {
    let mut songs = Vec::new();
    for page in 0..PAGES {
        let batch = client.songs(page * PAGE, PAGE).await.map_err(|e| e.to_string())?;
        let short = batch.len() < usize::try_from(PAGE).unwrap_or(usize::MAX);
        songs.extend(batch);
        if short {
            break;
        }
    }
    let files = tokio::task::spawn_blocking({
        let root = root.to_owned();
        move || {
            let mut out = Vec::new();
            walk(&root, &root, &mut out);
            out
        }
    })
    .await
    .map_err(|e| e.to_string())?;

    // Only one-to-one matches: two files that look alike are left alone.
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        if let Some(key) = &f.key {
            by_key.entry(key.clone()).or_default().push(i);
        }
    }
    let mut song_keys: HashMap<String, usize> = HashMap::new();
    for s in &songs {
        if let Some(key) = match_key(s.album.as_deref(), s.disc_number, s.track, &s.title) {
            *song_keys.entry(key).or_default() += 1;
        }
    }

    // Files delune imported carry whoever shared them's ratings: those never reach
    // Navidrome. Downloads still remembered count too, for imports from before.
    let mut imported = app.diaries.imported_folders();
    imported.extend(app.downloads.list().into_iter().filter_map(|job| job.imported_to));
    imported.retain(|f| !f.is_empty());
    let ours = app.diaries.ours();

    let mut paths = BTreeMap::new();
    let (mut to_navidrome, mut to_files) = (0u32, 0u32);
    for song in &songs {
        let Some(key) = match_key(song.album.as_deref(), song.disc_number, song.track, &song.title) else { continue };
        let (Some([index]), Some(1)) = (by_key.get(&key).map(Vec::as_slice), song_keys.get(&key)) else { continue };
        let file = &files[*index];
        paths.insert(song.id.clone(), file.relative.clone());
        match step(rating(song.user_rating), file.rating) {
            Step::FillNavidrome(_) if in_folders(&file.relative, &imported) && !ours.contains(&file.relative) => {}
            Step::FillNavidrome(stars) => match client.set_rating(&song.id, stars).await {
                Ok(()) => to_navidrome += 1,
                Err(error) => tracing::debug!(%error, song = %song.id, "couldn't give Navidrome a file's rating"),
            },
            Step::FillFile(stars) | Step::ReplaceFile(stars) => {
                let Some(path) = inside(root, &file.relative) else { continue };
                match write_file(path, stars).await {
                    Ok(()) => to_files += 1,
                    Err(error) => tracing::debug!(%error, file = %file.relative, "couldn't rate a file"),
                }
            }
            Step::Agree | Step::Nothing => {}
        }
    }
    app.diaries.with_files(|sync| {
        sync.paths = paths;
        sync.last_run = now();
    });
    tracing::info!(
        songs = songs.len(),
        files = files.len(),
        to_navidrome,
        to_files,
        "compared file ratings with Navidrome's"
    );
    changed(app);
    Ok(())
}

/// The owner rated a song in delune: its file takes the rating too.
fn after_owner_rated(app: &AppState, song_id: &str, stars: u8) {
    let Some(root) = app.library.library_dir.clone() else { return };
    let Some(relative) = app.diaries.path_of(song_id) else { return };
    let Some(path) = inside(&root, &relative) else { return };
    tokio::spawn(async move {
        if let Err(error) = write_file(path, stars).await {
            tracing::debug!(%error, "couldn't rate a file");
        }
    });
}

// ---- Routes ----------------------------------------------------------------------

/// `GET /api/v1/diary`
#[utoipa::path(
    get,
    operation_id = "diary",
    path = "/api/v1/diary",
    tag = "diary",
    responses(
        (status = 200, description = "OK", body = delune_core::api::Diary),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Json<Diary> {
    let can_rate = client_for(&app, &user.username).is_some();
    // The first look reads what they already rated in Navidrome, in the background.
    if can_rate && app.diaries.ratings_read(&user.username).is_none() {
        let (app, username) = (app.clone(), user.username.clone());
        tokio::spawn(async move {
            if let Err(error) = read_ratings(&app, &username).await {
                tracing::warn!(%error, %username, "couldn't read Navidrome's ratings");
            }
        });
    }
    Json(Diary { entries: app.diaries.entries(&user.username), can_rate, file_sync: owns_files(&app, &user.username) })
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && !id.chars().any(char::is_control)
}

fn clean_note(note: Option<String>) -> Option<String> {
    note.map(|n| n.trim().chars().take(NOTE_CHARS).collect::<String>()).filter(|n| !n.is_empty())
}

/// `POST /api/v1/diary`: log an album by hand.
#[utoipa::path(
    post,
    operation_id = "diary_add",
    path = "/api/v1/diary",
    tag = "diary",
    request_body = delune_core::api::DiaryAdd,
    responses(
        (status = 201, description = "Logged", body = delune_core::api::DiaryEntry),
        (status = 400, description = "Not an album id", body = delune_core::api::ApiError),
        (status = 404, description = "No such album", body = delune_core::api::ApiError),
        (status = 409, description = "delune can't reach your Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn add(State(app): State<AppState>, user: CurrentUser, Json(body): Json<DiaryAdd>) -> Response {
    if !valid_id(&body.album_id) {
        return error(StatusCode::BAD_REQUEST, "bad-album", "That isn't an album.");
    }
    let Some(client) = client_for(&app, &user.username) else { return cant_rate() };
    let album = match client.album(&body.album_id).await {
        Ok(album) => album,
        Err(e) if e.is_not_found() => {
            return error(StatusCode::NOT_FOUND, "no-such-album", "That album isn't in the library.");
        }
        Err(_) => return error(StatusCode::BAD_GATEWAY, "navidrome", "Navidrome didn't answer."),
    };
    let entry = new_entry(&album, DiarySource::Added, true, clean_note(body.note));
    let Some((entry, _)) = app.diaries.log(&user.username, entry, true) else {
        return error(StatusCode::CONFLICT, "not-logged", "That album couldn't be logged.");
    };
    changed(&app);
    (StatusCode::CREATED, Json(entry)).into_response()
}

/// `PATCH /api/v1/diary/{id}`: change an entry's note.
#[utoipa::path(
    patch,
    operation_id = "diary_note",
    path = "/api/v1/diary/{id}",
    tag = "diary",
    params(("id" = String, Path)),
    request_body = delune_core::api::DiaryNote,
    responses(
        (status = 200, description = "OK", body = delune_core::api::DiaryEntry),
        (status = 404, description = "Not in your diary", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn note(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<DiaryNote>,
) -> Response {
    let note = clean_note(body.note);
    let updated = app.diaries.with_person(&user.username, |person| {
        let entry = person.entries.iter_mut().find(|e| e.id == id)?;
        entry.note = note;
        Some(entry.clone())
    });
    match updated {
        Some(entry) => {
            changed(&app);
            Json(entry).into_response()
        }
        None => error(StatusCode::NOT_FOUND, "no-such-entry", "That isn't in your diary."),
    }
}

/// `DELETE /api/v1/diary/{id}`
#[utoipa::path(
    delete,
    operation_id = "diary_remove",
    path = "/api/v1/diary/{id}",
    tag = "diary",
    params(("id" = String, Path)),
    responses(
        (status = 204, description = "Removed"),
        (status = 404, description = "Not in your diary", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let removed = app.diaries.with_person(&user.username, |person| {
        let before = person.entries.len();
        person.entries.retain(|e| e.id != id);
        person.entries.len() != before
    });
    if removed {
        changed(&app);
        StatusCode::NO_CONTENT.into_response()
    } else {
        error(StatusCode::NOT_FOUND, "no-such-entry", "That isn't in your diary.")
    }
}

/// `user`'s view of an album, remembered on their entries.
async fn view(app: &AppState, user: &CurrentUser, client: &Client, id: &str) -> Response {
    let album = match client.album(id).await {
        Ok(album) => album,
        Err(e) if e.is_not_found() => {
            return error(StatusCode::NOT_FOUND, "no-such-album", "That album isn't in the library.");
        }
        Err(e) if e.is_invalid_api_key() || e.is_bad_credentials() => return cant_rate(),
        Err(_) => return error(StatusCode::BAD_GATEWAY, "navidrome", "Navidrome didn't answer."),
    };
    let entry = app.diaries.entries(&user.username).into_iter().find(|e| e.album_id == album.id);
    let shown = album_view(&album, None);
    app.diaries.remember(&user.username, &album.id, shown.rating, shown.suggested);
    let entry = entry.map(|e| DiaryEntry { rating: shown.rating, suggested: shown.suggested, ..e });
    Json(DiaryAlbum { entry, ..shown }).into_response()
}

/// `GET /api/v1/diary/albums/{id}`
#[utoipa::path(
    get,
    operation_id = "diary_album",
    path = "/api/v1/diary/albums/{id}",
    tag = "diary",
    params(("id" = String, Path, description = "Navidrome's album id")),
    responses(
        (status = 200, description = "OK", body = delune_core::api::DiaryAlbum),
        (status = 404, description = "Not in the library", body = delune_core::api::ApiError),
        (status = 409, description = "delune can't reach your Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn album(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "no-such-album", "That album isn't in the library.");
    }
    let Some(client) = client_for(&app, &user.username) else { return cant_rate() };
    view(&app, &user, &client, &id).await
}

#[derive(Debug, Deserialize)]
pub struct AlbumNames {
    album: String,
    #[serde(default)]
    artist: Option<String>,
}

/// `GET /api/v1/diary/album?artist=…&album=…`: a library album by its names.
#[utoipa::path(
    get,
    operation_id = "diary_album_by_name",
    path = "/api/v1/diary/album",
    tag = "diary",
    params(
        ("album" = String, Query),
        ("artist" = Option<String>, Query),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::DiaryAlbum),
        (status = 404, description = "Not in the library", body = delune_core::api::ApiError),
        (status = 409, description = "delune can't reach your Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn album_by_name(
    State(app): State<AppState>,
    user: CurrentUser,
    Query(names): Query<AlbumNames>,
) -> Response {
    let Some(client) = client_for(&app, &user.username) else { return cant_rate() };
    let album = names.album.chars().take(300).collect::<String>();
    match find_album(&client, names.artist.as_deref(), &album).await {
        Some(id) => view(&app, &user, &client, &id).await,
        None => error(StatusCode::NOT_FOUND, "not-in-library", "That album isn't in the library."),
    }
}

fn checked_rating(rating: u8) -> Result<u8, Box<Response>> {
    if (1..=5).contains(&rating) {
        Ok(rating)
    } else {
        Err(Box::new(error(StatusCode::BAD_REQUEST, "bad-rating", "A rating is 1 to 5 stars.")))
    }
}

fn rating_failed(e: &delune_navidrome::Error) -> Response {
    if e.is_not_found() {
        error(StatusCode::NOT_FOUND, "not-found", "That isn't in the library.")
    } else if e.is_invalid_api_key() || e.is_bad_credentials() {
        cant_rate()
    } else {
        error(StatusCode::BAD_GATEWAY, "navidrome", "Navidrome didn't take the rating.")
    }
}

/// `PUT /api/v1/diary/albums/{id}/rating`: rate an album in Navidrome, as yourself.
#[utoipa::path(
    put,
    operation_id = "diary_rate_album",
    path = "/api/v1/diary/albums/{id}/rating",
    tag = "diary",
    params(("id" = String, Path, description = "Navidrome's album id")),
    request_body = delune_core::api::RatingUpdate,
    responses(
        (status = 200, description = "Rated", body = delune_core::api::DiaryAlbum),
        (status = 400, description = "Not 1 to 5", body = delune_core::api::ApiError),
        (status = 409, description = "delune can't reach your Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn rate_album(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<RatingUpdate>,
) -> Response {
    let stars = match checked_rating(body.rating) {
        Ok(stars) => stars,
        Err(response) => return *response,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "not-found", "That isn't in the library.");
    }
    let Some(client) = client_for(&app, &user.username) else { return cant_rate() };
    if let Err(e) = client.set_rating(&id, stars).await {
        return rating_failed(&e);
    }
    changed(&app);
    view(&app, &user, &client, &id).await
}

/// `PUT /api/v1/diary/songs/{id}/rating`: rate a song in Navidrome, as yourself.
#[utoipa::path(
    put,
    operation_id = "diary_rate_song",
    path = "/api/v1/diary/songs/{id}/rating",
    tag = "diary",
    params(("id" = String, Path, description = "Navidrome's song id")),
    request_body = delune_core::api::RatingUpdate,
    responses(
        (status = 204, description = "Rated"),
        (status = 400, description = "Not 1 to 5", body = delune_core::api::ApiError),
        (status = 409, description = "delune can't reach your Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn rate_song(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<RatingUpdate>,
) -> Response {
    let stars = match checked_rating(body.rating) {
        Ok(stars) => stars,
        Err(response) => return *response,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "not-found", "That isn't in the library.");
    }
    let Some(client) = client_for(&app, &user.username) else { return cant_rate() };
    if let Err(e) = client.set_rating(&id, stars).await {
        return rating_failed(&e);
    }
    if owns_files(&app, &user.username) {
        after_owner_rated(&app, &id, stars);
    }
    changed(&app);
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "diary_tests.rs"]
mod tests;
