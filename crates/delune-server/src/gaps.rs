//! The songs a library album lacks, and getting them.
//!
//! The album page shows the album's whole tracklist with the missing songs in their
//! places. What's missing is judged against the edition the library has: of an album's
//! listings on Deezer, the one its songs fit best, without the live versions and bonus
//! tracks an album is sold with later. Listings are kept for a week and looked up in the
//! background, so the page never waits for them; without one, nothing is missing.
//!
//! Getting them asks the usual sources by the usual rules. Soulseek: an album hunt after
//! only those files ([`crate::hunts`]), which retries, waits and falls back like any
//! other. Without Soulseek: the outside downloader, song by song, for someone who may use
//! it. Either way they join this album, and wait in Review when they would anyway.
//!
//! How each song is doing is read from the downloads and hunts themselves, whoever
//! started them, so nobody fetches a song that's already on its way. What nobody had is
//! kept over a restart, and so are the songs waiting for the outside downloader, which
//! then didn't arrive: like any fetch a restart stops, they're for someone to ask again.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use delune_core::api::{
    AlbumSong, AlbumSongs, ApiError, DownloadJob, ExternalMode, FileStatus, Hunt, HuntStatus, HuntTrack, JobStatus,
    LibraryMatch, LibraryState, LibraryTrack, SongState, SongsOnTheWay, TargetAlbum, TracklistState,
};
use delune_library::album_check::{self, ExpectedTrack, OfferedTrack};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::explore::sources::{self, ListedSong, Listing};
use crate::store::Database;

/// After a lookup that couldn't reach the catalogue, the next waits this long.
const RETRY_AFTER: Duration = Duration::from_secs(2 * 60);
/// A song that just joined says so this long. Navidrome may take a while to list it.
const ADDED_FOR: u64 = 10 * 60;
/// How long a fetch that got nothing is worth saying.
const MISSED_FOR: u64 = 24 * 60 * 60;
/// How often a fetch under way is looked at before the next song's turn.
const LOOK_EVERY: Duration = Duration::from_millis(400);
/// How long an album's files are taken at their word before they're read again.
const FILES_FRESH: Duration = Duration::from_secs(10 * 60);
/// Where what was asked for is saved.
const SAVED: &str = "gaps";

/// Albums whose missing songs were asked for.
#[derive(Debug, Default)]
pub struct Gaps {
    store: Option<Arc<Database>>,
    /// One press at a time, so two never start the same song.
    pressing: tokio::sync::Mutex<()>,
    asked: Mutex<HashMap<String, Asked>>,
    /// The outside downloader's turn at each album: one of its songs at a time.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    lookups: Mutex<Lookups>,
    /// How many songs an album has by its files' own word, and when they were read.
    stated: Mutex<HashMap<String, (Instant, Option<usize>)>>,
}

#[derive(Debug, Default)]
struct Lookups {
    running: HashSet<String>,
    failed: HashMap<String, Instant>,
}

/// The last time an album's missing songs were asked for.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Asked {
    /// When this last changed.
    at: u64,
    songs: HashSet<Place>,
    /// The ones the outside downloader hasn't finished with.
    queued: HashSet<Place>,
    not_found: HashSet<Place>,
}

impl Asked {
    fn old(&self) -> bool {
        self.queued.is_empty() && now().saturating_sub(self.at) >= MISSED_FOR
    }
}

/// A song's disc and number.
type Place = (u32, u32);

const fn place(song: &ListedSong) -> Place {
    (song.disc, song.position)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(album: &TargetAlbum) -> String {
    format!("{}\u{1f}{}", album.artist.to_lowercase(), album.album.to_lowercase())
}

fn same_album(a: &TargetAlbum, b: &TargetAlbum) -> bool {
    key(a) == key(b)
}

impl Gaps {
    /// What was asked for before a restart. Whatever the outside downloader hadn't finished
    /// didn't arrive.
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let mut asked: HashMap<String, Asked> = db.load(SAVED).unwrap_or_default();
        for album in asked.values_mut() {
            let stopped = std::mem::take(&mut album.queued);
            album.not_found.extend(stopped);
        }
        Self { store: Some(db.clone()), asked: Mutex::new(asked), ..Self::default() }
    }

    fn asked(&self, album: &TargetAlbum) -> Asked {
        lock(&self.asked).get(&key(album)).filter(|a| !a.old()).cloned().unwrap_or_default()
    }

    fn change(&self, album: &TargetAlbum, change: impl FnOnce(&mut Asked)) {
        let mut asked = lock(&self.asked);
        asked.retain(|_, a| !a.old());
        let album = asked.entry(key(album)).or_default();
        change(album);
        album.at = now();
        if let Some(db) = &self.store {
            db.save(SAVED, &*asked);
        }
    }

    /// `songs` of `album` are being got: by the outside downloader in its turn when
    /// `queued`. They count together with any still `coming`.
    fn ask(&self, album: &TargetAlbum, songs: &HashSet<Place>, coming: &HashSet<Place>, queued: bool) {
        self.change(album, |asked| {
            if asked.songs.is_disjoint(coming) {
                asked.songs.clear();
            }
            asked.songs.extend(songs.iter().chain(coming));
            asked.not_found.retain(|s| !songs.contains(s));
            if queued {
                asked.queued.extend(songs);
            }
        });
    }

    /// The outside downloader's turn at `album`, to wait for.
    fn turn(&self, album: &TargetAlbum) -> Arc<tokio::sync::Mutex<()>> {
        let mut turns = lock(&self.turns);
        turns.retain(|_, turn| Arc::strong_count(turn) > 1);
        turns.entry(key(album)).or_default().clone()
    }

    /// Nobody presses, and nothing else is fetched for an album, while this is held.
    pub(crate) async fn hold(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.pressing.lock().await
    }

    /// Nobody had these songs of `album`.
    pub(crate) fn not_found<'a>(&self, album: &TargetAlbum, songs: impl Iterator<Item = &'a HuntTrack>) {
        self.change(album, |asked| asked.not_found.extend(songs.map(|t| (t.disc, t.position))));
    }
}

// ---------------------------------------------------------------------------------
// What's missing

fn expected(songs: &[ListedSong]) -> Vec<ExpectedTrack> {
    songs
        .iter()
        .map(|s| ExpectedTrack {
            disc: s.disc.max(1),
            position: s.position,
            title: s.title.clone(),
            duration_secs: s.duration_secs,
        })
        .collect()
}

fn owned(tracks: &[LibraryTrack]) -> Vec<OfferedTrack> {
    tracks
        .iter()
        .map(|t| OfferedTrack {
            title: t.title.clone(),
            number: t.track,
            disc: t.disc,
            duration_secs: t.duration_secs,
            quality: None,
        })
        .collect()
}

fn to_expected(t: &HuntTrack) -> ExpectedTrack {
    ExpectedTrack { disc: t.disc.max(1), position: t.position, title: t.title.clone(), duration_secs: t.duration_secs }
}

/// Which of `tracks` the library's copy lacks.
fn lacking(library: &LibraryMatch, tracks: &[HuntTrack]) -> Vec<HuntTrack> {
    let wanted: Vec<ExpectedTrack> = tracks.iter().map(to_expected).collect();
    let have = album_check::pair(&wanted, &owned(&library.tracks));
    tracks.iter().zip(have).filter(|(_, have)| have.is_none()).map(|(t, _)| t.clone()).collect()
}

/// What's left for a hunt after only what its library album lacks.
pub(crate) enum Left {
    /// The library has them all.
    Nothing,
    /// Something else is getting them, or they wait in Review.
    Coming,
    Songs(Vec<HuntTrack>),
}

/// What `hunt` still has to get: what the library lacks that no other hunt or download has.
pub(crate) async fn left_for(app: &AppState, hunt: &Hunt) -> Left {
    let Some(target) = &hunt.target_album else { return Left::Songs(hunt.tracks.clone()) };
    let library = crate::library::lookup(app, Some(&target.artist), &target.album, None).await;
    let lacking =
        if library.state == LibraryState::InLibrary { lacking(&library, &hunt.tracks) } else { hunt.tracks.clone() };
    if lacking.is_empty() {
        return Left::Nothing;
    }
    let others = Progress::of(app, target, &lacking.iter().map(to_expected).collect::<Vec<_>>(), Some(&hunt.id));
    let left: Vec<HuntTrack> = (0..)
        .zip(lacking)
        .filter(|(i, t)| to_get(others.state(*i, (t.disc, t.position), false).0))
        .map(|(_, t)| t)
        .collect();
    if left.is_empty() { Left::Coming } else { Left::Songs(left) }
}

/// The songs of the edition the library has, going by which listing its songs fit best:
/// the one that leaves the fewest of them unexplained, then the one it lacks least of.
/// `None` when most of its songs are in none, so it's some other album.
fn edition<'a>(library: &[LibraryTrack], listings: &'a [Listing]) -> Option<Vec<&'a ListedSong>> {
    let have = owned(library);
    listings
        .iter()
        .filter_map(|listing| {
            let pairs = album_check::pair(&expected(&listing.songs), &have);
            let mut songs: Vec<(&ListedSong, bool)> =
                listing.songs.iter().zip(pairs.iter().map(Option::is_some)).collect();
            // Live versions, demos and bonus tracks after the album proper, when the library
            // has none of them: it has the plain edition, not a gap at the end.
            let extras = songs.iter().rev().take_while(|(s, have)| !have && album_check::marked_as_extra(&s.title));
            let extras = extras.count();
            if extras * 2 < songs.len() {
                songs.truncate(songs.len() - extras);
            }
            let matched = songs.iter().filter(|(_, have)| *have).count();
            let (unexplained, missing) = (have.len().saturating_sub(matched), songs.len() - matched);
            (matched > 0 && matched * 2 >= have.len())
                .then(|| ((unexplained, missing), songs.into_iter().map(|(s, _)| s).collect()))
        })
        .min_by_key(|(fit, _)| *fit)
        .map(|(_, songs)| songs)
}

/// How many of the listed songs count, given which the library has (`have`). A listing can
/// end in songs only a later edition has, with nothing to mark them as extras. When all
/// that's missing is at the end, and the files say themselves that they're the whole album,
/// it is.
async fn counted(app: &AppState, album: &TargetAlbum, have: &[Option<usize>], in_library: usize) -> usize {
    let end = have.iter().rposition(Option::is_some).map_or(0, |last| last + 1);
    let only_the_end = end < have.len() && have[..end].iter().all(Option::is_some);
    if only_the_end && stated(app, album, in_library).await == Some(in_library) { end } else { have.len() }
}

/// How many songs `album` has by its files' own word, when they agree and are all there.
async fn stated(app: &AppState, album: &TargetAlbum, in_library: usize) -> Option<usize> {
    let root = app.library.library_dir.clone()?;
    // Read again as soon as a song joins.
    let key = format!("{}\u{1f}{in_library}", key(album));
    {
        let mut read = lock(&app.gaps.stated);
        read.retain(|_, (at, _)| at.elapsed() < FILES_FRESH);
        if let Some((_, stated)) = read.get(&key) {
            return *stated;
        }
    }
    let ((template, options), album) = (app.naming.current(), album.clone());
    let stated = tokio::task::spawn_blocking(move || {
        use delune_library::merge;
        let found = merge::find_existing(&root, &template, &options, &album.artist, &album.album, None, None)?;
        merge::whole_by_its_tags(&root.join(found.folder))
    })
    .await
    .ok()
    .flatten();
    lock(&app.gaps.stated).insert(key, (Instant::now(), stated));
    stated
}

/// `album`'s listings, from what's kept, else looked up in the background.
fn listings(app: &AppState, album: &TargetAlbum) -> (TracklistState, Vec<Listing>) {
    match sources::kept_listings(app, &album.artist, &album.album) {
        Some(found) => (TracklistState::Known, found),
        None if look_up(app, album) => (TracklistState::Looking, Vec::new()),
        None => (TracklistState::Unknown, Vec::new()),
    }
}

/// Look `album` up in the background, once however many ask. False when the catalogue
/// couldn't be reached a moment ago.
fn look_up(app: &AppState, album: &TargetAlbum) -> bool {
    let key = key(album);
    {
        let mut lookups = lock(&app.gaps.lookups);
        lookups.failed.retain(|_, at| at.elapsed() < RETRY_AFTER);
        if lookups.failed.contains_key(&key) {
            return false;
        }
        if !lookups.running.insert(key.clone()) {
            return true;
        }
    }
    let (app, album) = (app.clone(), album.clone());
    tokio::spawn(async move {
        let found = sources::deezer_listings(&app, &album.artist, &album.album).await;
        let mut lookups = lock(&app.gaps.lookups);
        lookups.running.remove(&key);
        if found.is_err() {
            lookups.failed.insert(key, Instant::now());
        }
    });
    true
}

// ---------------------------------------------------------------------------------
// How each song is doing

/// A song that getting the missing ones is for: not here, and not coming either.
const fn to_get(state: SongState) -> bool {
    matches!(state, SongState::Missing | SongState::NotFound)
}

/// A song on its way.
const fn on_its_way(state: SongState) -> bool {
    matches!(state, SongState::Waiting | SongState::Getting | SongState::Here)
}

/// A library album as its page shows it.
struct Look {
    library: LibraryMatch,
    tracklist: TracklistState,
    songs: Vec<AlbumSong>,
    /// The songs to get if someone asks now.
    wanted: Vec<ListedSong>,
    getting: Option<SongsOnTheWay>,
}

impl Look {
    fn coming(&self) -> HashSet<Place> {
        self.songs.iter().filter(|s| on_its_way(s.state)).map(|s| (s.disc, s.position)).collect()
    }
}

async fn look(app: &AppState, artist: Option<&str>, album: &str) -> Look {
    let library = crate::library::lookup(app, artist, album, None).await;
    let nothing = |library| Look {
        library,
        tracklist: TracklistState::Unknown,
        songs: Vec::new(),
        wanted: Vec::new(),
        getting: None,
    };
    if library.state != LibraryState::InLibrary {
        return nothing(library);
    }
    let target = TargetAlbum {
        artist: library.artist.clone().or_else(|| artist.map(str::to_owned)).unwrap_or_default(),
        album: library.album.clone().unwrap_or_else(|| album.to_owned()),
    };
    let (mut tracklist, listings) = listings(app, &target);
    let songs = edition(&library.tracks, &listings);
    if songs.is_none() && tracklist == TracklistState::Known {
        tracklist = TracklistState::Unknown;
    }
    let mut listed: Vec<ListedSong> = songs.unwrap_or_default().into_iter().cloned().collect();
    let mut have = album_check::pair(&expected(&listed), &owned(&library.tracks));
    let counted = counted(app, &target, &have, library.tracks.len()).await;
    listed.truncate(counted);
    have.truncate(counted);
    let progress = Progress::of(app, &target, &expected(&listed), None);

    let mut wanted = Vec::new();
    let mut songs: Vec<AlbumSong> = Vec::with_capacity(listed.len());
    for (i, song) in listed.iter().enumerate() {
        let mine = have[i].map(|j| &library.tracks[j]);
        let (state, percent) = progress.state(i, place(song), mine.is_some());
        if to_get(state) {
            wanted.push(song.clone());
        }
        songs.push(AlbumSong {
            disc: song.disc,
            position: song.position,
            title: mine.map_or(&song.title, |t| &t.title).clone(),
            artist: song.artist.clone(),
            duration_secs: mine.and_then(|t| t.duration_secs).or(song.duration_secs),
            deezer_id: song.deezer_id,
            state,
            percent,
        });
    }
    let getting = progress.getting(&songs);
    // Songs the library has that the listing doesn't, in their own places.
    for (j, track) in library.tracks.iter().enumerate().filter(|(j, _)| !have.contains(&Some(*j))) {
        songs.push(AlbumSong {
            disc: track.disc.unwrap_or(1),
            position: track.track.unwrap_or_else(|| u32::try_from(j + 1).unwrap_or(1)),
            title: track.title.clone(),
            artist: None,
            duration_secs: track.duration_secs,
            deezer_id: None,
            state: SongState::Have,
            percent: None,
        });
    }
    songs.sort_by_key(|s| (s.disc, s.position));
    Look { library, tracklist, songs, wanted, getting }
}

/// What the downloads, the hunts and the last press say about an album's songs.
struct Progress {
    asked: Asked,
    /// Each song's newest download, and which of its files the song is.
    jobs: Vec<Option<(DownloadJob, usize, bool)>>,
    /// Songs a hunt is after, and whether it's at it or waiting for someone to share them.
    hunted: HashMap<Place, bool>,
}

impl Progress {
    /// How `wanted` are doing for `target`, by everything but the hunt `except`.
    fn of(app: &AppState, target: &TargetAlbum, wanted: &[ExpectedTrack], except: Option<&str>) -> Self {
        let mut hunted = HashMap::new();
        // A hunt for the album itself names it only as its own.
        let aim = |h: &Hunt| {
            h.target_album.clone().unwrap_or_else(|| TargetAlbum { artist: h.artist.clone(), album: h.album.clone() })
        };
        let hunts: Vec<Hunt> = app
            .hunts
            .snapshot()
            .into_iter()
            .filter(|h| except != Some(h.id.as_str()) && same_album(&aim(h), target))
            .collect();
        for hunt in &hunts {
            let busy = matches!(hunt.status, HuntStatus::Searching | HuntStatus::Downloading | HuntStatus::Checking);
            if busy || (hunt.only_missing && hunt.status == HuntStatus::Watching) {
                for track in &hunt.tracks {
                    *hunted.entry((track.disc, track.position)).or_default() |= busy;
                }
            }
        }
        let mut jobs: Vec<Option<(DownloadJob, usize, bool)>> = vec![None; wanted.len()];
        // Newest first.
        for job in app.downloads.list() {
            let its_hunt = job.hunt_id.as_ref().and_then(|id| hunts.iter().find(|h| &h.id == id));
            if !job.target_album.as_ref().map_or(its_hunt.is_some(), |t| same_album(t, target)) {
                continue;
            }
            let settled = app.downloads.settled(&job);
            for (i, file) in album_check::pair(wanted, &songs_in(&job)).into_iter().enumerate() {
                if let (Some(file), None) = (file, &jobs[i]) {
                    jobs[i] = Some((job.clone(), file, settled));
                }
            }
        }
        Self { asked: app.gaps.asked(target), jobs, hunted }
    }

    /// Where song `i` is, and how much of it has come.
    fn state(&self, i: usize, place: Place, have: bool) -> (SongState, Option<u8>) {
        let job = self.jobs[i].as_ref();
        let since = |at: u64| now().saturating_sub(at);
        let added =
            job.is_some_and(|(j, ..)| j.status == JobStatus::Imported && since(j.imported_at.unwrap_or(0)) < ADDED_FOR);
        if added {
            return (SongState::Added, None);
        }
        if have {
            return (SongState::Have, None);
        }
        if let Some((job, file, settled)) = job {
            match job.status {
                JobStatus::Ready if *settled => return (SongState::InReview, None),
                JobStatus::Ready => return (SongState::Here, None),
                // An outside downloader doesn't say how far it is.
                JobStatus::Downloading if crate::downloads::is_external(job) => return (SongState::Getting, None),
                JobStatus::Queued | JobStatus::Downloading => {
                    let file = &job.files[*file];
                    return match file.status {
                        FileStatus::Done => (SongState::Here, None),
                        FileStatus::Transferring => {
                            let percent = (file.bytes * 100).checked_div(file.size).unwrap_or(0).min(100);
                            (SongState::Getting, u8::try_from(percent).ok())
                        }
                        _ => (SongState::Waiting, None),
                    };
                }
                JobStatus::Imported | JobStatus::Failed | JobStatus::Cancelled => {}
            }
        }
        let hunted = self.hunted.get(&place);
        if self.asked.queued.contains(&place) || hunted == Some(&true) {
            return (SongState::Waiting, None);
        }
        let failed = job.is_some_and(|(j, ..)| j.status == JobStatus::Failed && since(j.created_at) < MISSED_FOR);
        if failed || hunted.is_some() || self.asked.not_found.contains(&place) {
            return (SongState::NotFound, None);
        }
        (SongState::Missing, None)
    }

    /// "1 of 3": of the songs asked for together, how many are here.
    fn getting(&self, songs: &[AlbumSong]) -> Option<SongsOnTheWay> {
        let coming: HashSet<Place> =
            songs.iter().filter(|s| on_its_way(s.state)).map(|s| (s.disc, s.position)).collect();
        // Nothing left to come but songs being checked still counts as on the way.
        if coming.is_empty() {
            return None;
        }
        let mut all = coming.clone();
        if !coming.is_disjoint(&self.asked.songs) {
            all.extend(&self.asked.songs);
        }
        let here = songs.iter().filter(|s| {
            all.contains(&(s.disc, s.position))
                && matches!(s.state, SongState::Here | SongState::Added | SongState::InReview | SongState::Have)
        });
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Some(SongsOnTheWay { done: count(here.count()), of: count(all.len()) })
    }
}

/// The songs a download holds or is after: one song by its title, or its files.
fn songs_in(job: &DownloadJob) -> Vec<OfferedTrack> {
    if crate::downloads::is_external(job) {
        return vec![OfferedTrack {
            title: job.title.clone(),
            number: None,
            disc: None,
            duration_secs: None,
            quality: None,
        }];
    }
    job.files.iter().map(|f| crate::hunts::offered_file(&job.folder, &f.path, None, None)).collect()
}

// ---------------------------------------------------------------------------------
// Getting them

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Soulseek,
    Downloader,
}

/// Where `user`'s missing songs come from: Soulseek, or while that isn't there the
/// outside downloader, for someone who may use it.
fn source(app: &AppState, user: &CurrentUser) -> Option<Source> {
    let online = |client: &delune_soulseek::Client| {
        matches!(*client.state().borrow(), delune_soulseek::SessionState::Online { .. })
    };
    match &app.soulseek {
        Some(client) if online(client) => Some(Source::Soulseek),
        _ if crate::external::may_fetch(app, user) => Some(Source::Downloader),
        Some(_) => Some(Source::Soulseek),
        None => None,
    }
}

fn answer(app: &AppState, user: &CurrentUser, look: Look) -> AlbumSongs {
    let allowed = user.permissions.search && user.permissions.download;
    AlbumSongs {
        library: look.library,
        tracklist: look.tracklist,
        songs: look.songs,
        can_get: allowed && source(app, user).is_some(),
        getting: look.getting,
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct SongsParams {
    artist: Option<String>,
    album: String,
}

/// `GET /api/v1/library/album/songs?artist=…&album=…`: a library album's whole tracklist,
/// with what's missing and how getting it is going. Never waits for the catalogue: while
/// `tracklist` is `looking`, ask again in a moment.
#[utoipa::path(
    get,
    operation_id = "library_album_songs",
    path = "/api/v1/library/album/songs",
    tag = "library",
    params(
        ("artist" = Option<String>, Query, description = "The album artist, when known"),
        ("album" = String, Query, description = "The album title"),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::AlbumSongs),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn songs(
    State(app): State<AppState>,
    user: CurrentUser,
    Query(params): Query<SongsParams>,
) -> Json<AlbumSongs> {
    let artist = params.artist.as_deref().map(str::trim).filter(|a| !a.is_empty());
    let look = look(&app, artist, params.album.trim()).await;
    Json(answer(&app, &user, look))
}

/// `POST /api/v1/library/album/missing`: get the songs a library album lacks. They join it,
/// whatever edition they name. Songs already on their way aren't asked for again.
#[utoipa::path(
    post,
    operation_id = "library_album_get_missing",
    path = "/api/v1/library/album/missing",
    tag = "library",
    request_body = delune_core::api::TargetAlbum,
    responses(
        (status = 202, description = "Getting them", body = delune_core::api::AlbumSongs),
        (status = 200, description = "Nothing to get, or all on their way", body = delune_core::api::AlbumSongs),
        (status = 400, description = "Not in the library", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 409, description = "Nowhere to get them from", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn get_missing(
    State(app): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(target): Json<TargetAlbum>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "download") {
        return denied;
    }
    let target = match crate::library::check_target(&app, &user, Some(target)).await {
        Ok(Some(target)) => target,
        Ok(None) => return error(StatusCode::BAD_REQUEST, "no-album", "Say which album."),
        Err(refused) => return *refused,
    };
    // Whoever presses second sees what the first started.
    let _one = app.gaps.pressing.lock().await;
    let now = look(&app, Some(&target.artist), &target.album).await;
    if now.wanted.is_empty() {
        return Json(answer(&app, &user, now)).into_response();
    }
    let Some(mut source) = source(&app, &user) else {
        return error(StatusCode::CONFLICT, "no-source", "There's nowhere to get songs from yet.");
    };
    // Their last search, still waiting. The outside downloader goes next, once, for someone
    // who may use it; then Soulseek again. Any other hunt keeps to the songs it has.
    let waiting = app.hunts.snapshot().into_iter().find(|h| {
        h.only_missing
            && h.status == HuntStatus::Watching
            && h.requested_by == user.username
            && h.target_album.as_ref().is_some_and(|t| same_album(t, &target))
    });
    if waiting.as_ref().is_some_and(|h| !h.fallback_tried) && crate::external::may_fetch(&app, &user) {
        source = Source::Downloader;
    }
    // Counted once for the album, however many songs or presses.
    let new_album = !crate::quotas::had_today(&app, &user.username, &target);
    if let Some(refused) = crate::quotas::refuse(&app, &user.username, new_album) {
        return refused;
    }
    let places: HashSet<Place> = now.wanted.iter().map(place).collect();
    match source {
        Source::Downloader => {
            let base = crate::external::callback_base(&app, &headers);
            if app.external.settings().mode == ExternalMode::Webhook && base.is_none() {
                return error(
                    StatusCode::CONFLICT,
                    "no-address",
                    "Set delune's address under Server, so the downloader can call back.",
                );
            }
            if let Some(hunt) = &waiting {
                app.hunts.update(&hunt.id, |h| h.fallback_tried = true);
            }
            app.gaps.ask(&target, &places, &now.coming(), true);
            spawn_fetches(&app, &user.username, &target, now.wanted, base, false);
        }
        Source::Soulseek => {
            let tracks: Vec<HuntTrack> = now
                .wanted
                .iter()
                .map(|s| HuntTrack {
                    disc: s.disc,
                    position: s.position,
                    title: s.title.clone(),
                    duration_secs: s.duration_secs,
                })
                .collect();
            app.gaps.ask(&target, &places, &now.coming(), false);
            if let Some(hunt) = &waiting {
                app.hunts.update(&hunt.id, |h| h.tracks = tracks);
                crate::hunts::search_again(&app, &hunt.id);
            } else if let Err(refused) = crate::hunts::hunt_missing(&app, &user.username, &target, tracks, new_album) {
                return *refused;
            }
        }
    }
    tracing::info!(album = %target.album, songs = places.len(), ?source, by = %user.username, "getting an album's missing songs");
    let look = look(&app, Some(&target.artist), &target.album).await;
    (StatusCode::ACCEPTED, Json(answer(&app, &user, look))).into_response()
}

/// Soulseek has none of what `hunt` is after: hand its songs to the outside downloader.
/// `limited` when it goes by itself, within the fallback's daily limit.
pub(crate) async fn fetch_for(app: &AppState, hunt: &Hunt, limited: bool) {
    let Some(target) = &hunt.target_album else { return };
    let _one = app.gaps.pressing.lock().await;
    let now = look(app, Some(&target.artist), &target.album).await;
    let (coming, mut wanted) = (now.coming(), now.wanted);
    wanted.retain(|s| hunt.tracks.iter().any(|t| (t.disc, t.position) == place(s)));
    if wanted.is_empty() {
        return;
    }
    app.gaps.ask(target, &wanted.iter().map(place).collect(), &coming, true);
    let base = crate::server_settings::public_url(app).map(|url| url.trim_end_matches('/').to_owned());
    spawn_fetches(app, &hunt.requested_by, target, wanted, base, limited);
}

/// Songs queued for the outside downloader. Any still left when this is dropped, however the
/// fetching ended, didn't arrive.
struct Queue {
    app: AppState,
    target: TargetAlbum,
    left: HashSet<Place>,
}

impl Queue {
    /// `song` is over; not found, unless its download says how it is.
    fn done(&mut self, song: Place, found: bool) {
        self.left.remove(&song);
        self.app.gaps.change(&self.target, |a| {
            a.queued.remove(&song);
            if !found {
                a.not_found.insert(song);
            }
        });
    }

    /// Someone stopped it: the rest aren't wanted, so they're missing as before.
    fn stop(mut self) {
        let left = std::mem::take(&mut self.left);
        self.app.gaps.change(&self.target, |a| a.queued.retain(|s| !left.contains(s)));
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        if !self.left.is_empty() {
            self.app.gaps.change(&self.target, |a| {
                a.queued.retain(|s| !self.left.contains(s));
                a.not_found.extend(&self.left);
            });
        }
    }
}

/// Fetch `songs`, queued already, with the outside downloader: one after another, each
/// joining the album before the next is checked against it. More songs of the same album
/// wait until these are done.
fn spawn_fetches(
    app: &AppState,
    username: &str,
    target: &TargetAlbum,
    songs: Vec<ListedSong>,
    base: Option<String>,
    limited: bool,
) {
    let left = songs.iter().map(place).collect();
    let mut queue = Queue { app: app.clone(), target: target.clone(), left };
    let (app, target, username) = (app.clone(), target.clone(), username.to_owned());
    tokio::spawn(async move {
        let turn = app.gaps.turn(&target);
        let _turn = turn.lock().await;
        for song in &songs {
            // It may have come another way meanwhile.
            let still = look(&app, Some(&target.artist), &target.album).await;
            let waiting = |s: &AlbumSong| (s.disc, s.position) == place(song) && s.state == SongState::Waiting;
            if !still.songs.iter().any(waiting) {
                queue.done(place(song), true);
                continue;
            }
            let started = if limited && !app.external.take_fallback() {
                Err("Over today's limit".to_owned())
            } else {
                crate::external::fetch_missing(&app, &username, song, &target, base.as_deref()).await
            };
            match started {
                Ok(job) => {
                    let ended = ended(&app, &job.id).await;
                    queue.done(place(song), true);
                    if ended == Some(JobStatus::Cancelled) {
                        return queue.stop();
                    }
                }
                Err(reason) => {
                    tracing::info!(song = %song.title, %reason, "a missing song wasn't fetched");
                    queue.done(place(song), false);
                }
            }
        }
    });
}

/// Why song `deezer_id` of `album` can't be fetched by itself now: it's on its way, or here
/// and waiting in Review. Hold [`Gaps::hold`] from asking this until it's started.
pub(crate) async fn already_coming(app: &AppState, album: &TargetAlbum, deezer_id: u64) -> Option<&'static str> {
    let look = look(app, Some(&album.artist), &album.album).await;
    match look.songs.iter().find(|s| s.deezer_id == Some(deezer_id))?.state {
        SongState::InReview => Some("It's waiting in Review."),
        state if on_its_way(state) => Some("It's already on its way."),
        _ => None,
    }
}

/// Waits until download `id` is over, and how it ended; `None` when it was removed.
async fn ended(app: &AppState, id: &str) -> Option<JobStatus> {
    loop {
        let job = app.downloads.get(id)?;
        if app.downloads.settled(&job) {
            return Some(job.status);
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each song a length of its own, as real ones are.
    fn length(title: &str) -> Option<u32> {
        u32::try_from(100 + title.len() * 10).ok()
    }

    fn listing(titles: &[&str]) -> Listing {
        let songs = (1..).zip(titles).map(|(position, title)| ListedSong {
            disc: 1,
            position,
            title: (*title).to_owned(),
            artist: None,
            duration_secs: length(title),
            deezer_id: Some(u64::from(position)),
        });
        Listing { songs: songs.collect() }
    }

    fn library(songs: &[(u32, &str)]) -> Vec<LibraryTrack> {
        let track = |(track, title): &(u32, &str)| LibraryTrack {
            title: (*title).to_owned(),
            track: Some(*track),
            disc: Some(1),
            duration_secs: length(title),
        };
        songs.iter().map(track).collect()
    }

    /// The titles of the edition `have` is, if it's any of `listings`.
    fn judged(have: &[(u32, &str)], listings: &[Listing]) -> Option<Vec<String>> {
        edition(&library(have), listings).map(|songs| songs.iter().map(|s| s.title.clone()).collect())
    }

    const PLAIN: [&str; 4] = ["Kettle On", "Morning Show", "Dishes", "Sign Off"];
    const WHOLE: [(u32, &str); 4] = [(1, "Kettle On"), (2, "Morning Show"), (3, "Dishes"), (4, "Sign Off")];

    #[test]
    fn a_whole_plain_album_lacks_no_bonus_songs() {
        let bonus = listing(&["Kettle On", "Morning Show", "Dishes", "Sign Off", "Late Show", "Encore"]);
        let live = listing(&["Kettle On", "Morning Show", "Dishes", "Sign Off", "Dishes (Live)", "Sign Off - Demo"]);
        // The bigger edition is listed first, as Deezer often does.
        assert_eq!(judged(&WHOLE, &[bonus, listing(&PLAIN)]).unwrap(), PLAIN);
        assert_eq!(judged(&WHOLE, std::slice::from_ref(&live)).unwrap(), PLAIN, "extras are only listed as such");
        assert_eq!(judged(&WHOLE[..3], &[live]).unwrap(), PLAIN, "a real gap is still one");
    }

    #[test]
    fn owning_a_bonus_song_means_having_that_edition() {
        let bonus = ["Kettle On", "Morning Show", "Dishes", "Sign Off", "Dishes (Live)", "Encore (Demo)"];
        let have = [(1, "Kettle On"), (2, "Morning Show"), (3, "Dishes"), (5, "Dishes (Live)"), (6, "Encore (Demo)")];
        assert_eq!(judged(&have, &[listing(&PLAIN), listing(&bonus)]).unwrap(), bonus);
    }

    #[test]
    fn another_album_or_a_live_album_is_not_judged() {
        assert_eq!(judged(&WHOLE, &[listing(&["One", "Two", "Three"])]), None);
        assert_eq!(judged(&WHOLE, &[]), None, "nothing to go by");
        let live: Vec<String> = PLAIN.iter().map(|t| format!("{t} (Live)")).collect();
        let live: Vec<&str> = live.iter().map(String::as_str).collect();
        assert_eq!(
            judged(&[(1, "Kettle On (Live)")], &[listing(&live)]).unwrap(),
            live,
            "a live album's own songs count"
        );
    }

    #[test]
    fn a_title_that_only_sounds_live_is_a_song() {
        for title in ["Live Lanterns", "Demolition Sale", "Captain Marrow (Reprise)", "Low Tide/Herons", "Mix Tape"] {
            assert!(!album_check::marked_as_extra(title), "{title}");
        }
        for title in ["Dishes (Live at the BBC)", "Dishes [Demo]", "Dishes - Acoustic", "Late Show (Bonus Track)"] {
            assert!(album_check::marked_as_extra(title), "{title}");
        }
    }
}
