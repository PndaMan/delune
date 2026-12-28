//! Album hunts: get the best complete copy of an album, and keep at it until one
//! arrives.
//!
//! A hunt starts from an album and its tracklist (from Deezer, or what most copies
//! on Soulseek agree on). It searches Soulseek and only considers folders that hold
//! every track of the release at one quality ([`delune_library::album_check`]),
//! takes the best of those by the preferred quality, and downloads it. If a file
//! fails, the person goes away or nothing moves for half an hour, the tracks that
//! arrived whole are kept and the next person is asked only for the rest, at the same
//! quality; when nobody has them, the next best whole copy is tried instead. A copy
//! that turns out not to be the whole album once its files are checked is thrown away.
//! That goes on up to [`MAX_SOURCES`] people; after that the hunt waits and searches
//! again on the wishlist's schedule, and Search again starts the same way.
//!
//! A hunt keeps at most one unfinished copy, and only its whole tracks. When it ends
//! (imported, stopped, removed from Review) nothing it fetched is left in staging; see
//! `downloads::forget_stopped`.
//!
//! When nobody has a complete copy, the closest ones are kept as options for someone
//! to pick from, and the hunt keeps looking meanwhile.
//!
//! Without a complete FLAC copy on Soulseek, free and legal sources are looked at too
//! ([`crate::free_flac`]); what they have is only offered, and fetched when someone
//! asks.
//!
//! With the outside downloader set up as a fallback ([`crate::external`]), a hunt
//! that finds no usable copy hands its album over once, within a daily limit; what
//! it fetches waits in Review, its track count checked.
//!
//! A hunt can also be for only the songs a library album lacks ([`crate::gaps`]): then the
//! person with the most of them is asked for those files alone, and they join the album.
//!
//! Everything a hunt downloads still goes through Review (ADR 0005). Hunts are saved
//! under the `hunts` key and pick up where they were after a restart.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, AttemptOutcome, Candidate, DownloadJob, DownloadJobRequest, FileStatus, FreeSource, Hunt, HuntAttempt,
    HuntBatch, HuntOption, HuntPick, HuntRequest, HuntStatus, HuntTrack, HuntVia, JobStatus, NotificationKind,
    PreferredQuality, QualityTier, RequestedFile, ReviewReport, ReviewState,
};
use delune_library::album_check::{self, Assessment, ExpectedTrack, OfferedTrack};
use delune_resolve::query::{album_queries, without_phrase};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::notifications::Notifier;
use crate::store::Database;

pub(crate) mod prep;

/// People a hunt tries before it waits for the wishlist's schedule.
pub const MAX_SOURCES: usize = 5;
/// A download where nothing arrives for this long has stalled.
pub const STALL: Duration = Duration::from_secs(30 * 60);
/// A person whose copy failed isn't asked again for this long.
const TRIED_FOR: u64 = 24 * 60 * 60;
/// Search results are reused for the next source this long, instead of searching again.
const RESULTS_FRESH: Duration = Duration::from_secs(10 * 60);
/// Closest copies kept for someone to pick from.
const OPTIONS: usize = 5;
/// Hunts one person may have going at once.
const MAX_ACTIVE: usize = 300;
/// Albums one batch may start.
const MAX_BATCH: usize = 200;
/// Hunts searching at once; the rest wait their turn, so a long playlist doesn't
/// flood Soulseek.
const SEARCHING_AT_ONCE: usize = 2;
/// How often a running download is looked at.
const WATCH_EVERY: Duration = Duration::from_secs(20);

/// Every hunt, and the search results each last saw.
#[derive(Debug)]
pub struct Hunts {
    store: Option<Arc<Database>>,
    items: Mutex<Vec<Hunt>>,
    searching: Semaphore,
    results: Mutex<HashMap<String, (Instant, Vec<Candidate>)>>,
    /// Hunts someone has already been told need a pick.
    notified: Mutex<HashSet<String>>,
}

impl Default for Hunts {
    fn default() -> Self {
        Self {
            store: None,
            items: Mutex::default(),
            searching: Semaphore::new(SEARCHING_AT_ONCE),
            results: Mutex::default(),
            notified: Mutex::default(),
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Hunts {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let items = db.load("hunts").unwrap_or_default();
        Self { store: Some(db.clone()), items: Mutex::new(items), ..Self::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Hunt>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, items: &[Hunt]) {
        if let Some(db) = &self.store {
            db.save("hunts", items);
        }
    }

    /// Every hunt, newest first.
    #[must_use]
    pub fn snapshot(&self) -> Vec<Hunt> {
        let mut items = self.lock().clone();
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        items
    }

    /// Add a hunt as it is, for tests.
    #[cfg(test)]
    pub(crate) fn insert(&self, hunt: Hunt) {
        self.lock().push(hunt);
    }

    /// Every search waits while this is held, for tests.
    #[cfg(test)]
    pub(crate) async fn hold_searches(&self) -> tokio::sync::SemaphorePermit<'_> {
        self.searching.acquire_many(u32::try_from(SEARCHING_AT_ONCE).unwrap()).await.unwrap()
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<Hunt> {
        self.lock().iter().find(|h| h.id == id).cloned()
    }

    /// Change one hunt and save; the hunt as it is afterwards.
    pub(crate) fn update(&self, id: &str, change: impl FnOnce(&mut Hunt)) -> Option<Hunt> {
        let mut items = self.lock();
        let hunt = items.iter_mut().find(|h| h.id == id)?;
        change(hunt);
        let hunt = hunt.clone();
        self.save(&items);
        Some(hunt)
    }

    /// The hunt waiting on download `job_id`.
    fn by_job(&self, job_id: &str) -> Option<Hunt> {
        self.lock().iter().find(|h| h.download_id.as_deref() == Some(job_id)).cloned()
    }

    /// The waiting hunt searched longest ago, and when that was, for the wishlist's turn.
    pub(crate) fn next_watch(&self) -> Option<(String, u64)> {
        self.lock()
            .iter()
            .filter(|h| matches!(h.status, HuntStatus::NeedsPick | HuntStatus::Watching))
            .min_by_key(|h| h.last_searched.unwrap_or(0))
            .map(|h| (h.id.clone(), h.last_searched.unwrap_or(0)))
    }

    fn remember(&self, id: &str, candidates: Vec<Candidate>) {
        self.results.lock().unwrap_or_else(PoisonError::into_inner).insert(id.to_owned(), (Instant::now(), candidates));
    }

    fn recent(&self, id: &str) -> Option<Vec<Candidate>> {
        let results = self.results.lock().unwrap_or_else(PoisonError::into_inner);
        results.get(id).filter(|(at, _)| at.elapsed() < RESULTS_FRESH).map(|(_, c)| c.clone())
    }
}

const fn active(status: HuntStatus) -> bool {
    !matches!(status, HuntStatus::Done | HuntStatus::Cancelled)
}

/// Whether an album hunt that's still going looks after this download: starting it
/// again by hand would race the hunt for it.
pub(crate) fn looks_after(app: &AppState, job: &DownloadJob) -> bool {
    job.hunt_id.as_deref().and_then(|id| app.hunts.get(id)).is_some_and(|h| active(h.status))
}

fn to_expected(t: &HuntTrack) -> ExpectedTrack {
    ExpectedTrack { disc: t.disc.max(1), position: t.position, title: t.title.clone(), duration_secs: t.duration_secs }
}

fn expected(hunt: &Hunt) -> Vec<ExpectedTrack> {
    hunt.tracks.iter().map(to_expected).collect()
}

/// The whole release a hunt's download must hold, when `job_id` is a hunt's: its
/// tracklist, empty when none was found. `None` for other downloads.
pub(crate) fn release_of_job(app: &AppState, job_id: &str) -> Option<Vec<ExpectedTrack>> {
    let hunt = app.downloads.get(job_id)?.hunt_id.and_then(|id| app.hunts.get(&id))?;
    Some(expected(&hunt))
}

/// What a folder's audio files say about themselves. Files in a disc folder ("CD2")
/// take their disc from it.
fn offered(candidate: &Candidate) -> Vec<OfferedTrack> {
    candidate
        .files
        .iter()
        .filter(|f| f.audio)
        .map(|f| offered_file(&candidate.folder, &f.path, f.duration_secs, f.quality))
        .collect()
}

/// What one shared file in folder `top` says about itself, its disc taken from a disc
/// folder it's in.
pub(crate) fn offered_file(
    top: &str,
    path: &str,
    duration_secs: Option<u32>,
    quality: Option<delune_core::Quality>,
) -> OfferedTrack {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let mut track = OfferedTrack::from_file_name(name, duration_secs, quality);
    let folder = path.rsplit_once(['\\', '/']).map_or("", |(folder, _)| folder);
    let last = folder.rsplit(['\\', '/']).next().unwrap_or_default();
    if folder != top && crate::search::is_disc_folder(last) {
        track.disc = last.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok();
    }
    track
}

/// Albums on several discs are shared as one folder per disc. Put each person's disc
/// folders of one album back together, as one candidate for the album folder.
#[must_use]
pub fn join_discs(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut discs: HashMap<(String, String), Vec<Candidate>> = HashMap::new();
    for candidate in candidates {
        let (top, last) = candidate.folder.rsplit_once(['\\', '/']).unwrap_or(("", &candidate.folder));
        if !top.is_empty() && crate::search::is_disc_folder(last) {
            discs.entry((candidate.username.clone(), top.to_owned())).or_default().push(candidate);
        } else {
            out.push(candidate);
        }
    }
    for ((username, folder), mut parts) in discs {
        if parts.len() == 1 {
            out.extend(parts);
            continue;
        }
        parts.sort_by(|a, b| a.folder.cmp(&b.folder));
        let mut joined = parts[0].clone();
        let (title, parent) = crate::search::display_names(&folder);
        joined.id = format!("{username}\u{1f}{folder}");
        joined.folder = folder;
        joined.title = title;
        joined.parent = parent;
        joined.files = parts.iter().flat_map(|p| p.files.clone()).collect();
        joined.audio_files = parts.iter().map(|p| p.audio_files).sum();
        joined.total_bytes = parts.iter().map(|p| p.total_bytes).sum();
        joined.duration_secs = parts.iter().map(|p| p.duration_secs).sum();
        joined.has_cover = parts.iter().any(|p| p.has_cover);
        let qualities: Vec<_> = joined.files.iter().filter_map(|f| f.quality).collect();
        joined.mixed_quality = !album_check::same_quality(qualities.iter().copied());
        if let Some(worst) = qualities.iter().copied().min_by_key(delune_core::Quality::rank) {
            joined.quality = Some(worst);
            joined.quality_label = Some(worst.to_string());
            joined.quality_rank = worst.rank();
        }
        out.push(joined);
    }
    out
}

/// What a hunt does with one search's results.
#[derive(Debug, Default)]
pub struct Choice {
    /// The best complete copy, if there is one.
    pub best: Option<Candidate>,
    /// Otherwise the closest copies.
    pub options: Vec<HuntOption>,
}

/// Pick the best complete copy among `candidates`, leaving out the people in `tried`.
/// Complete copies are ordered by the preferred quality, then exact tracklists over
/// ones with extras, then quality and how soon and fast the person can send.
#[must_use]
pub fn choose<S: std::hash::BuildHasher>(
    hunt: &Hunt,
    expected: &[ExpectedTrack],
    candidates: &[Candidate],
    tried: &HashSet<(String, String), S>,
    preferred: PreferredQuality,
) -> Choice {
    let mut assessed: Vec<(&Candidate, Assessment)> = candidates
        .iter()
        .filter(|c| c.audio_files > 0 && !tried.contains(&(c.username.clone(), c.folder.clone())))
        .filter(|c| hunt.min_quality.at_least_lossless().accepts(QualityTier::of(c.quality)))
        .map(|c| (c, album_check::assess(expected, &offered(c))))
        .collect();
    let complete = |a: &Assessment| a.complete();
    let pref = |c: &Candidate| preferred.score(QualityTier::of(c.quality));
    if assessed.iter().any(|(_, a)| complete(a)) {
        assessed.retain(|(_, a)| complete(a));
        assessed.sort_by(|(a, x), (b, y)| {
            pref(b).cmp(&pref(a)).then(y.exact().cmp(&x.exact())).then(Candidate::compare_in(a, b, 1))
        });
        return Choice { best: assessed.first().map(|(c, _)| (*c).clone()), options: Vec::new() };
    }
    assessed.retain(|(_, a)| a.matched > 0);
    assessed.sort_by(|(a, x), (b, y)| y.closeness().cmp(&x.closeness()).then(Candidate::compare_in(a, b, 1)));
    let options = assessed
        .into_iter()
        .take(OPTIONS)
        .map(|(c, a)| HuntOption {
            candidate: c.clone(),
            matched: u32::try_from(a.matched).unwrap_or(u32::MAX),
            expected: u32::try_from(a.expected).unwrap_or(u32::MAX),
            problems: a.describe(),
        })
        .collect();
    Choice { best: None, options }
}

/// For a hunt after only the songs its album lacks: whoever has the most of them, lossless
/// and at one quality, with just those files, and which songs they are. The album's own
/// quality `have` comes first, so it doesn't end up mixed, then the preferred one.
#[must_use]
pub fn choose_missing<S: std::hash::BuildHasher>(
    hunt: &Hunt,
    candidates: &[Candidate],
    tried: &HashSet<(String, String), S>,
    have: Option<delune_core::Quality>,
    preferred: PreferredQuality,
) -> Option<(Candidate, Vec<HuntTrack>)> {
    let wanted = expected(hunt);
    let found = candidates
        .iter()
        .filter(|c| !tried.contains(&(c.username.clone(), c.folder.clone())))
        .filter(|c| hunt.min_quality.at_least_lossless().accepts(QualityTier::of(c.quality)))
        .filter_map(|c| {
            let audio: Vec<_> = c.files.iter().filter(|f| f.audio).collect();
            let picks: Vec<(usize, usize)> = album_check::pair_to_fetch(&wanted, &offered(c))
                .into_iter()
                .enumerate()
                .filter_map(|(i, j)| Some((i, j?)))
                .collect();
            let files: Vec<_> = picks.iter().map(|&(_, j)| audio[j].clone()).collect();
            let one_quality = album_check::same_quality(files.iter().filter_map(|f| f.quality));
            if files.is_empty() || !one_quality {
                return None;
            }
            let tracks: Vec<HuntTrack> = picks.iter().map(|&(i, _)| hunt.tracks[i].clone()).collect();
            Some((Candidate { files, ..c.clone() }, tracks))
        });
    let like_the_rest = |c: &Candidate| {
        have.zip(c.files.first().and_then(|f| f.quality)).is_some_and(|(a, b)| album_check::same_quality([a, b]))
    };
    let pref = |c: &Candidate| preferred.score(QualityTier::of(c.quality));
    found.min_by(|(a, x), (b, y)| {
        y.len()
            .cmp(&x.len())
            .then(like_the_rest(b).cmp(&like_the_rest(a)))
            .then(pref(b).cmp(&pref(a)))
            .then(Candidate::compare_in(a, b, 1))
    })
}

/// When there's no FLAC at all: the best lossy copies, for someone to get anyway.
/// Never started on their own. Most complete first, then the highest bitrate.
#[must_use]
pub fn lossy_options<S: std::hash::BuildHasher>(
    expected: &[ExpectedTrack],
    candidates: &[Candidate],
    tried: &HashSet<(String, String), S>,
) -> Vec<HuntOption> {
    let mut assessed: Vec<(&Candidate, Assessment)> = candidates
        .iter()
        .filter(|c| c.audio_files > 0 && !tried.contains(&(c.username.clone(), c.folder.clone())))
        .filter(|c| c.quality.is_some_and(|q| !q.codec.is_lossless()))
        .map(|c| (c, album_check::assess(expected, &offered(c))))
        .filter(|(_, a)| a.matched > 0)
        .collect();
    assessed.sort_by(|(a, x), (b, y)| {
        y.complete()
            .cmp(&x.complete())
            .then(y.closeness().cmp(&x.closeness()))
            // Bitrate, weighed by codec (Opus 256 sounds better than MP3 320).
            .then(b.quality_rank.cmp(&a.quality_rank))
            .then(Candidate::compare_in(a, b, 1))
    });
    assessed
        .into_iter()
        .take(OPTIONS)
        .map(|(c, a)| HuntOption {
            candidate: c.clone(),
            matched: u32::try_from(a.matched).unwrap_or(u32::MAX),
            expected: u32::try_from(a.expected).unwrap_or(u32::MAX),
            problems: a.describe(),
        })
        .collect()
}

/// Whether copies turned up but every one was lossy (Opus, MP3, AAC...).
#[must_use]
pub fn lossy_only(hunt: &Hunt, candidates: &[Candidate]) -> bool {
    let wanted = hunt.min_quality.at_least_lossless();
    let audio = || candidates.iter().filter(|c| c.audio_files > 0);
    audio().next().is_some() && !audio().any(|c| wanted.accepts(QualityTier::of(c.quality)))
}

/// People and folders this hunt shouldn't ask again yet.
fn tried(hunt: &Hunt) -> HashSet<(String, String)> {
    let since = now().saturating_sub(TRIED_FOR);
    hunt.attempts
        .iter()
        .filter(|a| a.outcome != AttemptOutcome::Running && a.started_at >= since)
        .map(|a| (a.username.clone(), a.folder.clone()))
        .collect()
}

/// Soulseek copies that failed lately, not counting ones someone picked themselves, nor
/// the outside downloader. A search again from the start ([`search_again`]) clears the
/// count, as it clears [`tried`]: it gets every try a new hunt gets.
fn failures(hunt: &Hunt) -> usize {
    let since = now().saturating_sub(TRIED_FOR);
    hunt.attempts
        .iter()
        .filter(|a| {
            !a.picked
                && a.external.is_none()
                && a.started_at >= since
                && matches!(a.outcome, AttemptOutcome::Failed | AttemptOutcome::Stalled | AttemptOutcome::Faulty)
        })
        .count()
}

// ---------------------------------------------------------------------------------
// Tracklists

/// A Deezer album's tracks, with discs and lengths.
pub(crate) async fn deezer_tracks(app: &AppState, id: u64) -> Option<Vec<HuntTrack>> {
    // Kept a week, shared with Explore's picks: a tracklist seldom changes.
    crate::explore::sources::deezer_songs(app, id).await.ok().filter(|tracks| !tracks.is_empty())
}

/// The album on Deezer: its id, title, artist, year and cover.
async fn deezer_album(app: &AppState, artist: &str, album: &str) -> Option<(u64, Option<u16>, Option<String>)> {
    let (best, full, _) = crate::music::find_album(app, Some(artist), album).await?;
    let id = best.get("id").and_then(Value::as_u64)?;
    let year = full
        .as_ref()
        .and_then(|f| f.get("release_date"))
        .and_then(Value::as_str)
        .and_then(|d| d.get(..4))
        .and_then(|y| y.parse().ok());
    let cover = best.get("cover_xl").or_else(|| best.get("cover_medium")).and_then(Value::as_str).map(str::to_owned);
    Some((id, year, cover))
}

/// The tracklist a finished download is checked against: its hunt's, or the album's
/// on Deezer going by the tags. Empty when unknown.
pub(crate) async fn expected_tracks(app: &AppState, job_id: &str, report: &ReviewReport) -> Vec<ExpectedTrack> {
    let hunt = app.downloads.get(job_id).and_then(|job| job.hunt_id).and_then(|id| app.hunts.get(&id));
    if let Some(hunt) = hunt {
        return expected(&hunt);
    }
    if report.album.is_empty() {
        return Vec::new();
    }
    let artist = Some(report.album_artist.as_str()).filter(|a| !a.is_empty());
    let Some((best, _, _)) = crate::music::find_album(app, artist, &report.album).await else { return Vec::new() };
    let Some(id) = best.get("id").and_then(Value::as_u64) else { return Vec::new() };
    deezer_tracks(app, id).await.unwrap_or_default().iter().map(to_expected).collect()
}

// ---------------------------------------------------------------------------------
// The engine

/// Start (or carry on with) hunt `id` in the background.
pub fn launch(app: &AppState, id: &str) {
    let (app, id) = (app.clone(), id.to_owned());
    tokio::spawn(async move { search_and_start(&app, &id, false).await });
}

/// Pick saved hunts back up. Call once at startup, after downloads resume.
pub fn start(app: &AppState) {
    // Downloads that ended while delune was down (a fetch can't carry on after a
    // restart) end their hunts' copies before anything is picked back up.
    reconcile(app);
    for hunt in app.hunts.snapshot() {
        match hunt.status {
            HuntStatus::Searching if hunt.looking_up => prep::resume(app, &hunt),
            // Stopped by a restart during an approved request's lookup, before the
            // approval was taken into account: it gets its search after all.
            HuntStatus::Cancelled if hunt.message.as_deref() == Some(prep::NOT_ALLOWED) => prep::reopen(app, &hunt),
            HuntStatus::Searching => launch(app, &hunt.id),
            HuntStatus::Downloading => {
                // A free source's or fallback fetch ends on its own; see `job_changed`.
                if let Some(job) = hunt.download_id.clone()
                    && !fetching_free(&hunt)
                    && !fetching_external(&hunt)
                {
                    watch_download(app, &hunt.id, &job);
                }
            }
            _ => {}
        }
    }
}

/// Look up the tracklist on Deezer when the hunt has none yet, or only a guess. A
/// lookup that fails is tried again on the next search.
async fn fill_tracklist(app: &AppState, hunt: &Hunt) -> Hunt {
    if !hunt.tracks.is_empty() && !hunt.tracks_guessed {
        return hunt.clone();
    }
    let (id, year, cover) = match hunt.deezer_id {
        Some(id) => (id, None, None),
        None => match deezer_album(app, &hunt.artist, &hunt.album).await {
            Some(found) => found,
            None => return hunt.clone(),
        },
    };
    let tracks = deezer_tracks(app, id).await;
    app.hunts
        .update(&hunt.id, |h| {
            h.deezer_id = Some(id);
            h.year = h.year.or(year);
            h.cover = h.cover.clone().or_else(|| crate::artwork::safe_cover(cover.as_deref()));
            if let Some(tracks) = tracks {
                h.tracks = tracks;
                h.tracks_guessed = false;
            }
        })
        .unwrap_or_else(|| hunt.clone())
}

/// `hunt` matched to its album on Deezer, looking it up when it isn't yet (filling the
/// tracklist too when it has none), so the integrations get the links and codes they
/// fetch by. Unchanged when Deezer doesn't know it.
async fn identified(app: &AppState, hunt: &Hunt) -> Hunt {
    if hunt.deezer_id.is_some() {
        return hunt.clone();
    }
    let filled = fill_tracklist(app, hunt).await;
    if filled.deezer_id.is_some() {
        return filled;
    }
    // It had a tracklist already, so fill_tracklist didn't ask.
    let Some((id, year, cover)) = deezer_album(app, &hunt.artist, &hunt.album).await else { return filled };
    app.hunts
        .update(&hunt.id, |h| {
            h.deezer_id = Some(id);
            h.year = h.year.or(year);
            h.cover = h.cover.clone().or_else(|| crate::artwork::safe_cover(cover.as_deref()));
        })
        .unwrap_or(filled)
}

/// The searches a hunt makes, best first ([`album_queries`]). A search holding a
/// phrase Soulseek won't search for is made without it, when enough is left.
fn hunt_queries(hunt: &Hunt, excluded: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for query in album_queries(&hunt.artist, &hunt.album) {
        let query = match excluded(&query) {
            None => Some(query),
            Some(phrase) => without_phrase(&query, &phrase).filter(|q| excluded(q).is_none()),
        };
        if let Some(query) = query
            && !out.iter().any(|q| q.eq_ignore_ascii_case(&query))
        {
            out.push(query);
        }
    }
    out
}

/// Folders a search turned up that could be the hunt's album: from the artist, or
/// with every length reported so the tracklist check can tell a cover from the
/// real thing. Searches without the artist's name also find tributes and covers.
fn from_the_artist(hunt: &Hunt, candidate: &Candidate) -> bool {
    let lower = hunt.artist.to_lowercase();
    if lower.is_empty() || lower == "various artists" || lower == "various" {
        return true;
    }
    let audio = || candidate.files.iter().filter(|f| f.audio);
    audio().any(|f| album_check::names_artist(&f.path, &hunt.artist)) || audio().all(|f| f.duration_secs.is_some())
}

/// Search Soulseek for the hunt's album: the normal way, or with the wishlist's
/// allowance when it's a hunt that's been waiting.
///
/// Searches go from exact to broad ([`hunt_queries`]) until one turns up a complete
/// copy; what each finds is kept, so the closest copies can still be offered.
pub(crate) async fn search(
    app: &AppState,
    client: &delune_soulseek::Client,
    hunt: &Hunt,
    wishlist: bool,
) -> Vec<Candidate> {
    let mut queries = hunt_queries(hunt, |q| client.excluded_phrase(q));
    if wishlist {
        queries.truncate(1);
    }
    let expected = expected(hunt);
    let preferred = app.automation.preferred_quality();
    let mut found: Vec<Candidate> = Vec::new();
    for query in queries {
        let search = if wishlist { client.wishlist_search(&query) } else { client.search(&query).await };
        let mut search = match search {
            Ok(search) => search,
            Err(error) => {
                tracing::debug!(%error, %query, "hunt search didn't start");
                break;
            }
        };
        while let Some(response) = search.next().await {
            for candidate in crate::search::candidates(&response) {
                if from_the_artist(hunt, &candidate) && !found.iter().any(|c| c.id == candidate.id) {
                    found.push(candidate);
                }
            }
        }
        // Without a tracklist there's no telling what's complete: anything will do.
        if expected.is_empty() && !found.is_empty() {
            break;
        }
        let joined = join_discs(found.clone());
        let whole = if hunt.only_missing {
            choose_missing(hunt, &joined, &tried(hunt), None, preferred)
                .is_some_and(|(_, found)| found.len() == hunt.tracks.len())
        } else {
            choose(hunt, &expected, &joined, &tried(hunt), preferred).best.is_some()
        };
        if whole {
            break;
        }
        tracing::debug!(%query, found = found.len(), "no complete copy yet; searching more broadly");
    }
    let mut found = join_discs(found);
    let names: Vec<&str> = found.iter().map(|c| c.username.as_str()).collect();
    let history = app.db.peers(&names);
    for candidate in &mut found {
        candidate.peer = history.get(&candidate.username).cloned();
    }
    found
}

/// Find the best complete copy and start downloading it, or list the closest ones.
async fn search_and_start(app: &AppState, id: &str, wishlist: bool) {
    let Some(hunt) = app.hunts.get(id) else { return };
    let Some(client) = app.soulseek.clone() else {
        app.hunts.update(id, |h| {
            h.status = HuntStatus::Watching;
            h.message = Some("Soulseek isn't set up, so nothing can be searched.".into());
        });
        changed(app);
        return;
    };
    if resume_download(app, &hunt) {
        return;
    }
    let hunt = if hunt.only_missing {
        // Some may have come another way since.
        let Some(hunt) = still_missing(app, &hunt).await else { return };
        hunt
    } else {
        fill_tracklist(app, &hunt).await
    };

    let candidates = if let Some(candidates) = app.hunts.recent(id).filter(|_| !wishlist) {
        candidates
    } else {
        let Ok(_turn) = app.hunts.searching.acquire().await else { return };
        // Someone may have cancelled it while it waited its turn.
        if !app.hunts.get(id).is_some_and(|h| active(h.status)) {
            return;
        }
        let found = search(app, &client, &hunt, wishlist).await;
        app.hunts.remember(id, found.clone());
        found
    };

    let mut hunt = app.hunts.get(id).unwrap_or(hunt);
    if !active(hunt.status) {
        return;
    }
    if hunt.tracks.is_empty() || hunt.tracks_guessed {
        // A guess only ever grows: fewer tracks would let a partial copy pass as whole.
        let agreed = album_check::consensus(&candidates.iter().map(offered).collect::<Vec<_>>());
        if agreed.len() > hunt.tracks.len() {
            let tracks: Vec<HuntTrack> = agreed
                .iter()
                .map(|t| HuntTrack {
                    disc: t.disc,
                    position: t.position,
                    title: t.title.clone(),
                    duration_secs: t.duration_secs,
                })
                .collect();
            hunt = app
                .hunts
                .update(id, |h| {
                    h.tracks = tracks;
                    h.tracks_guessed = true;
                    h.message = Some("Not on Deezer, so the tracklist is a guess.".into());
                })
                .unwrap_or(hunt);
        }
    }

    // A copy started while this searched (a pick, a free copy): that one carries on.
    if app.hunts.get(id).is_some_and(|h| resume_download(app, &h)) {
        return;
    }
    // Tracks already here are kept: finishing that copy beats fetching a whole new one.
    if let Some(partial) = partial_of(app, &hunt)
        && finish_partial(app, id, &partial, &candidates).await
    {
        return;
    }
    let preferred = app.automation.preferred_quality();
    if hunt.only_missing {
        start_missing(app, &hunt, &candidates, preferred).await;
        return;
    }
    let choice = choose(&hunt, &expected(&hunt), &candidates, &tried(&hunt), preferred);
    if let Some(best) = choice.best {
        start_attempt(app, id, &best, false);
        return;
    }
    let nobody = candidates.is_empty();
    let has_options = !choice.options.is_empty();
    let no_flac = lossy_only(&hunt, &candidates);
    let options = if no_flac { lossy_options(&expected(&hunt), &candidates, &tried(&hunt)) } else { choice.options };
    let hunt = app.hunts.update(id, |h| {
        h.last_searched = Some(now());
        h.options = options;
        h.status = if has_options { HuntStatus::NeedsPick } else { HuntStatus::Watching };
        // Nothing is downloading for it now (see `resume_download`): no copy id left behind
        // to refuse a pick with.
        h.download_id = None;
        h.no_flac = no_flac;
        // A few words; the status ("Pick a copy", "Waiting") says the rest.
        h.message = (!no_flac && !has_options)
            .then(|| if nobody { "Nobody is sharing it yet".into() } else { "No complete copy yet".into() });
    });
    tracing::info!(%id, options = hunt.as_ref().map_or(0, |h| h.options.len()), "hunt found no complete copy");
    changed(app);
    if let Some(hunt) = hunt {
        settled(app, &hunt);
    }
    let (app, id) = (app.clone(), id.to_owned());
    tokio::spawn(async move {
        fall_back(&app, &id).await;
        look_for_free(&app, &id).await;
    });
}

/// Hunt `hunt`, after only what its library album lacks, as that is now; `None` when there's
/// nothing for it to do: the library has them all, or something else is getting them.
async fn still_missing(app: &AppState, hunt: &Hunt) -> Option<Hunt> {
    let (status, message) = match crate::gaps::left_for(app, hunt).await {
        crate::gaps::Left::Songs(left) => {
            // Any it was given meanwhile stay.
            return app.hunts.update(&hunt.id, |h| h.tracks.retain(|t| left.contains(t) || !hunt.tracks.contains(t)));
        }
        crate::gaps::Left::Nothing => (HuntStatus::Done, prep::IN_LIBRARY),
        // It looks again on the wishlist's schedule, in case they don't arrive.
        crate::gaps::Left::Coming => (HuntStatus::Watching, "Already on their way"),
    };
    app.hunts.update(&hunt.id, |h| {
        // Stopped, or got a copy, meanwhile: that stands.
        if matches!(h.status, HuntStatus::Searching | HuntStatus::Watching) {
            h.status = status;
            h.message = Some(message.into());
        }
    });
    changed(app);
    None
}

/// Download the songs `hunt`'s album lacks from whoever has the most of them; any nobody
/// has are said to be missing still. With none at all it waits, like any hunt.
async fn start_missing(app: &AppState, hunt: &Hunt, candidates: &[Candidate], preferred: PreferredQuality) {
    // Some may have come, or been asked for another way, during the search.
    let Some(hunt) = &still_missing(app, hunt).await else { return };
    let have = match &hunt.target_album {
        Some(target) => crate::library::lookup(app, Some(&target.artist), &target.album, None).await.quality,
        None => None,
    };
    let id = hunt.id.as_str();
    if app.hunts.get(id).is_none_or(|h| !active(h.status) || resume_download(app, &h)) {
        return;
    }
    if let Some((best, found)) = choose_missing(hunt, candidates, &tried(hunt), have, preferred) {
        if let Some(target) = &hunt.target_album {
            app.gaps.not_found(target, hunt.tracks.iter().filter(|t| !found.contains(t)));
        }
        app.hunts.update(id, |h| h.tracks = found);
        start_attempt(app, id, &best, false);
        return;
    }
    let no_flac = lossy_only(hunt, candidates);
    let updated = app.hunts.update(id, |h| {
        h.last_searched = Some(now());
        h.status = HuntStatus::Watching;
        h.download_id = None;
        h.no_flac = no_flac;
        h.message = (!no_flac).then(|| "Nobody is sharing the missing songs yet".into());
    });
    changed(app);
    if let Some(hunt) = updated {
        settled(app, &hunt);
    }
    let (app, id) = (app.clone(), id.to_owned());
    tokio::spawn(async move { fall_back(&app, &id).await });
}

/// The hunt's current download is from the outside downloader.
fn fetching_external(hunt: &Hunt) -> bool {
    hunt.download_id
        .as_deref()
        .is_some_and(|job| hunt.attempts.iter().rev().any(|a| a.job_id == job && a.external.is_some()))
}

/// The tracks a download should hold when it's a hunt's fallback fetch.
pub(crate) fn fallback_track_count(app: &AppState, job_id: &str) -> Option<usize> {
    let hunt = app.hunts.by_job(job_id)?;
    hunt.attempts.iter().any(|a| a.job_id == job_id && a.external.is_some()).then_some(hunt.tracks.len())
}

/// The hunt found nothing usable: hand the album to the outside downloader, if
/// that's switched on as a fallback. Only ever once per hunt, whether it starts or is
/// refused, so a refusal is never retried in a loop. Copies someone may pick are left
/// to them (they can still fetch by hand, [`fetch_external`]).
pub(crate) async fn fall_back(app: &AppState, id: &str) {
    let Some(hunt) = app.hunts.get(id) else { return };
    let pickable = someone_may_pick(app, &hunt.requested_by);
    let open_mode = app.accounts.mode() == delune_core::api::AuthMode::Open;
    // The integrations go first, in the admin's order; the outside downloader after them.
    if to_integrations(app, id, pickable, open_mode).await {
        return;
    }
    let Some(hunt) = app.hunts.get(id) else { return };
    let settings = app.external.settings();
    let mut claimed = false;
    app.hunts.update(id, |h| {
        if crate::external::fallback_wanted(&settings, open_mode, h, pickable) {
            h.fallback_tried = true;
            claimed = true;
        }
    });
    if !claimed {
        return;
    }
    // Someone handing it over by hand right now goes instead.
    let Some(_claim) = app.external.claim(id) else { return };
    if hunt.only_missing {
        crate::gaps::fetch_for(app, &hunt, true).await;
        return;
    }
    if let Err(NoFetch::Refused(_, _, reason)) = hand_over(app, id, false).await {
        tracing::info!(%id, %reason, "fallback fetch refused");
        app.hunts.update(id, |h| {
            h.attempts.push(external_attempt(&settings.name, String::new(), AttemptOutcome::Failed, Some(reason)));
        });
        changed(app);
    }
}

/// Hand hunt `id`, by itself, to the integrations switched on and connected that
/// haven't had it: true when one took it. Each takes one of today's fetches now, as it's
/// handed over; one over today's limit is left out, and the hunt goes to it on a later
/// day (it keeps waiting, with nothing said). When none has room the hunt isn't handed
/// over at all, and the outside downloader may go instead.
async fn to_integrations(app: &AppState, id: &str, pickable: bool, open_mode: bool) -> bool {
    let Some(hunt) = app.hunts.get(id) else { return false };
    if !crate::integrations::wanted(&hunt, open_mode, pickable)
        || crate::integrations::for_hunt(app, &hunt).is_empty()
        || crate::quotas::refuse(app, &hunt.requested_by, false).is_some()
    {
        return false;
    }
    // Someone handing it over by hand right now goes instead.
    let Some(_claim) = app.external.claim(id) else { return false };
    let Some(hunt) = app.hunts.get(id).filter(|h| crate::integrations::wanted(h, open_mode, pickable)) else {
        return false;
    };
    let candidates = crate::integrations::for_hunt(app, &hunt);
    let slots = crate::integrations::Reserved::take(&app.integrations, &candidates);
    if slots.providers().is_empty() {
        return false;
    }
    // As by hand: an album delune can identify still reaches them.
    let hunt = identified(app, &hunt).await;
    let meta = fetch_metadata(app, &hunt).await;
    // Unless it moved on meanwhile; then the slots go back, and it isn't marked as
    // tried, so the services get it once it's waiting again. Every candidate waits until
    // it has really run (the fetch takes each off as it does).
    start_integrations(app, id, slots, meta, Handover::ByItself(candidates)).is_some()
}

/// How a hunt is handed to the integrations, for marking it in the same change that
/// starts its job.
enum Handover {
    /// By itself, to these candidates.
    ByItself(Vec<delune_core::Provider>),
    /// By hand, to this one service.
    ByHand(delune_core::Provider),
}

/// What a downloader is told about hunt `hunt`'s album.
async fn fetch_metadata(app: &AppState, hunt: &Hunt) -> crate::external::Metadata {
    let (upc, isrcs) = match hunt.deezer_id {
        Some(deezer) => crate::explore::sources::deezer_codes(app, deezer).await,
        None => (None, Vec::new()),
    };
    crate::external::Metadata {
        artist: Some(hunt.artist.clone()),
        album: Some(hunt.album.clone()),
        deezer_id: hunt.deezer_id,
        upc,
        isrcs,
        track_count: Some(hunt.tracks.len()).filter(|n| *n > 0 && !hunt.tracks_guessed),
        ..crate::external::Metadata::default()
    }
}

/// Start the integrations' fetch for hunt `id`, already claimed, unless someone
/// picked a copy or stopped it meanwhile. Copies on offer are kept aside. It's marked as
/// tried in the same change, with the services that haven't really had it waiting; by
/// hand, the integrations don't go by themselves afterwards, but that service still
/// gets it if its run never happens.
fn start_integrations(
    app: &AppState,
    id: &str,
    slots: crate::integrations::Reserved,
    meta: crate::external::Metadata,
    handover: Handover,
) -> Option<Hunt> {
    let hunt = app.hunts.get(id).filter(|h| h.download_id.is_none() && active(h.status))?;
    let job = crate::integrations::start(app, &hunt, slots, meta);
    let name = job.username.clone();
    let hunt = app.hunts.update(id, |h| {
        h.attempts.push(external_attempt(&name, job.id.clone(), AttemptOutcome::Running, None));
        h.status = HuntStatus::Downloading;
        h.download_id = Some(job.id.clone());
        if !h.options.is_empty() {
            h.kept_options = std::mem::take(&mut h.options);
        }
        h.free_offer = None;
        h.message = None;
        h.integrations_tried = true;
        // Added to what's waiting, never in its place: a service passed over this time
        // (it needs reconnecting, say) still waits for the hunt.
        let handed = match handover {
            Handover::ByItself(candidates) => candidates,
            Handover::ByHand(provider) => vec![provider],
        };
        for provider in handed {
            if !h.integrations_waiting.contains(&provider) {
                h.integrations_waiting.push(provider);
            }
        }
    });
    changed(app);
    hunt
}

/// Why the outside downloader wasn't handed a hunt's album.
#[derive(Debug)]
pub(crate) enum NoFetch {
    /// Not set up, or it moved on meanwhile: nothing worth saying.
    Off,
    /// Worth saying, with the status and code to answer with.
    Refused(StatusCode, &'static str, String),
    /// Over the download limit, as [`crate::quotas`] answers it.
    Quota(Box<Response>),
}

/// `POST /api/v1/hunts/{id}/external`, and a new hunt `via: external`: fetch the album
/// with the outside downloader now. By hand it may go again after a fetch that missed
/// (within the daily limit); either way the fallback won't go by itself afterwards.
pub(crate) async fn fetch_external(app: &AppState, id: &str) -> Result<Hunt, NoFetch> {
    let Some(_claim) = app.external.claim(id) else {
        return Err(NoFetch::Refused(StatusCode::CONFLICT, "busy", "It's already being handed over.".to_owned()));
    };
    let Some(mut hunt) = app.hunts.get(id) else { return Err(NoFetch::Off) };
    if hunt.deezer_id.is_none() && !hunt.only_missing {
        hunt = fill_tracklist(app, &hunt).await;
    }
    let settings = app.external.settings();
    let open_mode = app.accounts.mode() == delune_core::api::AuthMode::Open;
    if let Some((status, code, reason)) = crate::external::fetch_refusal(&settings, open_mode, &hunt) {
        return Err(NoFetch::Refused(status, code, reason));
    }
    if let Some(refused) = crate::quotas::refuse(app, &hunt.requested_by, false) {
        return Err(NoFetch::Quota(Box::new(refused)));
    }
    let mut refusal = None;
    let tried_before = hunt.fallback_tried;
    app.hunts.update(id, |h| {
        refusal = crate::external::fetch_refusal(&settings, open_mode, h);
        if refusal.is_none() {
            h.fallback_tried = true;
        }
    });
    if let Some((status, code, reason)) = refusal {
        return Err(NoFetch::Refused(status, code, reason));
    }
    if hunt.only_missing {
        crate::gaps::fetch_for(app, &hunt, false).await;
        return app.hunts.get(id).ok_or(NoFetch::Off);
    }
    let result = hand_over(app, id, true).await;
    if result.is_err() {
        // Not started: as it was, so a fallback that already went never goes again.
        app.hunts.update(id, |h| h.fallback_tried = tried_before);
    }
    result
}

/// Hand hunt `id`, already claimed (`fallback_tried`), to the outside downloader:
/// within today's limit and, unless someone asked by hand (`manual`, whose quota was
/// checked already), the owner's download limit. Copies on offer are kept aside.
async fn hand_over(app: &AppState, id: &str, manual: bool) -> Result<Hunt, NoFetch> {
    let Some(hunt) = app.hunts.get(id) else { return Err(NoFetch::Off) };
    let settings = app.external.settings();
    if !manual && crate::quotas::refuse(app, &hunt.requested_by, false).is_some() {
        return Err(NoFetch::Refused(StatusCode::FORBIDDEN, "over-quota", "Over the download limit".to_owned()));
    }
    if !app.external.take_fallback() {
        return Err(NoFetch::Refused(
            StatusCode::TOO_MANY_REQUESTS,
            "over-limit",
            format!("Over today's limit of {}", settings.fallback_per_day),
        ));
    }
    let meta = fetch_metadata(app, &hunt).await;
    // Someone may have picked a copy or stopped it meanwhile.
    if !app.hunts.get(id).is_some_and(|h| h.download_id.is_none() && active(h.status)) {
        return Err(NoFetch::Off);
    }
    match crate::external::start_fallback(app, &hunt, meta) {
        Ok(job) => {
            let hunt = app.hunts.update(id, |h| {
                h.attempts.push(external_attempt(&settings.name, job.id.clone(), AttemptOutcome::Running, None));
                h.status = HuntStatus::Downloading;
                h.download_id = Some(job.id.clone());
                // Kept aside, not thrown away: they're back on offer if the fetch fails.
                if !h.options.is_empty() {
                    h.kept_options = std::mem::take(&mut h.options);
                }
                h.free_offer = None;
                h.message = None;
            });
            changed(app);
            hunt.ok_or(NoFetch::Off)
        }
        Err(crate::external::NotStarted::Refused(reason)) => {
            Err(NoFetch::Refused(StatusCode::CONFLICT, "no-address", reason))
        }
        Err(crate::external::NotStarted::Off) => Err(NoFetch::Off),
    }
}

/// Hunt `hunt`'s fetch with the outside downloader `name` didn't work out (its job's
/// `error`): the copies kept aside are back on offer, and the reason is a line, not
/// its status, in the downloader's own words when it said why
/// ([`crate::external::missed_line`]).
fn fetch_missed(hunt: &mut Hunt, name: &str, error: Option<&str>, last_line: Option<&str>) {
    hunt.download_id = None;
    hunt.options = std::mem::take(&mut hunt.kept_options);
    hunt.status = if hunt.options.is_empty() { HuntStatus::Watching } else { HuntStatus::NeedsPick };
    hunt.message = Some(crate::external::missed_line(name, error, last_line));
}

fn external_attempt(name: &str, job_id: String, outcome: AttemptOutcome, reason: Option<String>) -> HuntAttempt {
    HuntAttempt {
        username: name.to_owned(),
        folder: String::new(),
        quality_label: None,
        job_id,
        outcome,
        reason,
        picked: false,
        started_at: now(),
        free: None,
        external: Some(name.to_owned()),
    }
}

/// The hunt's copy that's still on its way, if any: its download is queued or downloading.
fn running_download(app: &AppState, hunt: &Hunt) -> Option<String> {
    let id = hunt.download_id.as_deref()?;
    let job = app.downloads.get(id)?;
    matches!(job.status, JobStatus::Queued | JobStatus::Downloading).then(|| id.to_owned())
}

/// A hunt about to search while its copy is still downloading (a restart, or a search
/// that came round again): it stays Downloading and watches that copy, so it never
/// shows "Pick a copy" and a download at once. True when it did.
fn resume_download(app: &AppState, hunt: &Hunt) -> bool {
    let Some(job) = running_download(app, hunt) else { return false };
    // Already Downloading means its watcher is running; a second would give up twice.
    if hunt.status != HuntStatus::Downloading {
        app.hunts.update(&hunt.id, |h| {
            h.status = HuntStatus::Downloading;
            h.options.clear();
            h.message = None;
        });
        changed(app);
        watch_download(app, &hunt.id, &job);
    }
    true
}

/// The hunt's current download is from a free source.
fn fetching_free(hunt: &Hunt) -> bool {
    hunt.download_id
        .as_deref()
        .is_some_and(|job| hunt.attempts.iter().rev().any(|a| a.job_id == job && a.free.is_some()))
}

/// No complete FLAC on Soulseek: look for the album free elsewhere, now and then.
/// A find is offered once, with one notification; nothing is fetched until someone
/// asks.
pub(crate) async fn look_for_free(app: &AppState, id: &str) {
    let Some(hunt) = app.hunts.get(id) else { return };
    let waiting = matches!(hunt.status, HuntStatus::Watching | HuntStatus::NeedsPick);
    if !waiting || hunt.free_offer.is_some() || hunt.download_id.is_some() || hunt.tracks.is_empty() {
        return;
    }
    if !app.free.due(id) {
        return;
    }
    let tracks = expected(&hunt);
    let album = crate::free_flac::FreeAlbum { artist: &hunt.artist, title: &hunt.album, tracks: &tracks };
    let Some(offer) = crate::free_flac::look(app, album, &hunt.free_declined).await else { return };
    let source = offer.source;
    let offered = app.hunts.update(id, |h| {
        let still = matches!(h.status, HuntStatus::Watching | HuntStatus::NeedsPick)
            && h.free_offer.is_none()
            && h.download_id.is_none()
            && !h.free_declined.contains(&source);
        if still {
            h.free_offer = Some(offer);
        }
    });
    let Some(hunt) = offered.filter(|h| h.free_offer.as_ref().is_some_and(|o| o.source == source)) else { return };
    tracing::info!(%id, source = crate::free_flac::source_name(source), "found the album free");
    let detail = match source {
        FreeSource::InternetArchive => "Free FLAC on Internet Archive",
        FreeSource::Bandcamp => "Free on Bandcamp",
    };
    app.notifications.notify_about(
        &hunt.requested_by,
        NotificationKind::FreeFlac,
        hunt.album.clone(),
        Some(detail.to_owned()),
        "/downloads",
        hunt_about(&hunt).hunt(id),
    );
    crate::events::changed(app, crate::events::Topic::Notifications);
    changed(app);
}

/// Download `candidate` for hunt `id`. `picked` when someone chose it themselves.
fn start_attempt(app: &AppState, id: &str, candidate: &Candidate, picked: bool) {
    let Some(hunt) = app.hunts.get(id) else { return };
    let request = DownloadJobRequest {
        username: candidate.username.clone(),
        folder: candidate.folder.clone(),
        title: hunt.album.clone(),
        parent: Some(hunt.artist.clone()),
        files: candidate.files.iter().map(|f| RequestedFile { path: f.path.clone(), size: f.size }).collect(),
        // The hunt holds its album, if it has one.
        target_album: None,
    };
    let attempt = |job_id: String, outcome, reason| HuntAttempt {
        username: candidate.username.clone(),
        folder: candidate.folder.clone(),
        quality_label: candidate.quality_label.clone(),
        job_id,
        outcome,
        reason,
        picked,
        started_at: now(),
        free: None,
        external: None,
    };
    match crate::downloads::begin_with(app, request, &hunt.requested_by, Some(id.to_owned())) {
        Ok(job) => {
            tracing::info!(%id, from = %candidate.username, folder = %candidate.folder, "hunt downloading");
            // A whole new copy: whatever the last one left is no use now.
            let (app2, hunt_id, keep) = (app.clone(), id.to_owned(), job.id.clone());
            tokio::spawn(async move { crate::downloads::forget_stopped(&app2, &hunt_id, Some(&keep)).await });
            let updated = app.hunts.update(id, |h| {
                h.attempts.push(attempt(job.id.clone(), AttemptOutcome::Running, None));
                h.status = HuntStatus::Downloading;
                h.no_flac = false;
                h.download_id = Some(job.id.clone());
                h.options.clear();
                h.free_offer = None;
                h.last_searched = Some(now());
                h.message = None;
            });
            changed(app);
            if let Some(hunt) = updated {
                settled(app, &hunt);
            }
            watch_download(app, id, &job.id);
        }
        Err((_, _, message)) => {
            app.hunts.update(id, |h| h.attempts.push(attempt(String::new(), AttemptOutcome::Failed, Some(message))));
            next_source(app, id);
        }
    }
}

/// Watch a hunt's download until it arrives or has to be given up on.
fn watch_download(app: &AppState, id: &str, job_id: &str) {
    let (app, id, job_id) = (app.clone(), id.to_owned(), job_id.to_owned());
    tokio::spawn(async move {
        let mut progress = (0u64, Instant::now());
        loop {
            tokio::time::sleep(WATCH_EVERY).await;
            if app.hunts.get(&id).and_then(|h| h.download_id) != Some(job_id.clone()) {
                return;
            }
            let Some(job) = app.downloads.get(&job_id) else {
                give_up(&app, &id, &job_id, AttemptOutcome::Failed, "It was removed from Downloads.".into(), false)
                    .await;
                return;
            };
            match verdict(&job, &mut progress) {
                Verdict::Wait => {}
                Verdict::Arrived => return,
                Verdict::Stopped => {
                    app.hunts.update(&id, |h| {
                        finish_attempt(h, &job_id, AttemptOutcome::Failed, Some("Stopped.".into()));
                        h.status = HuntStatus::Cancelled;
                        h.download_id = None;
                        h.message = Some("Stopped from Downloads.".into());
                    });
                    changed(&app);
                    return;
                }
                Verdict::GiveUp(outcome, reason) => {
                    app.downloads.cancel(&job_id);
                    // Tracks that arrived whole stay: the next copy only brings the rest.
                    let keep = job.files.iter().any(|f| f.status == FileStatus::Done);
                    give_up(&app, &id, &job_id, outcome, reason, !keep).await;
                    return;
                }
            }
        }
    });
}

/// What to do about a hunt's download, looked at now.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Wait,
    /// Every file is here; the review check takes it from there.
    Arrived,
    /// Someone stopped it.
    Stopped,
    GiveUp(AttemptOutcome, String),
}

/// `progress` is the bytes last seen and when they last grew.
fn verdict(job: &DownloadJob, progress: &mut (u64, Instant)) -> Verdict {
    match job.status {
        JobStatus::Ready | JobStatus::Imported => return Verdict::Arrived,
        JobStatus::Cancelled => return Verdict::Stopped,
        JobStatus::Failed => return Verdict::GiveUp(AttemptOutcome::Failed, failure_reason(job)),
        JobStatus::Queued | JobStatus::Downloading => {}
    }
    // One failed file means this copy won't be whole; don't wait for the rest.
    if job.files.iter().any(|f| f.status == FileStatus::Failed) {
        return Verdict::GiveUp(AttemptOutcome::Failed, failure_reason(job));
    }
    // Waiting for one of delune's own download slots isn't the person's fault.
    if job.bytes != progress.0 || job.waiting_for_slot.is_some() {
        *progress = (job.bytes, Instant::now());
    } else if progress.1.elapsed() >= STALL {
        return Verdict::GiveUp(AttemptOutcome::Stalled, "Nothing arrived for half an hour.".into());
    }
    Verdict::Wait
}

fn failure_reason(job: &DownloadJob) -> String {
    job.files
        .iter()
        .find(|f| f.status == FileStatus::Failed)
        .and_then(|f| f.error.clone())
        .or_else(|| job.error.clone())
        .map_or_else(|| "A file couldn't be downloaded.".to_owned(), |e| capitalise(&e))
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

fn finish_attempt(hunt: &mut Hunt, job_id: &str, outcome: AttemptOutcome, reason: Option<String>) {
    if let Some(attempt) = hunt.attempts.iter_mut().rev().find(|a| a.job_id == job_id) {
        attempt.outcome = outcome;
        attempt.reason = reason;
    }
}

/// This copy didn't work out: throw it away and move on to the next person.
async fn give_up(app: &AppState, id: &str, job_id: &str, outcome: AttemptOutcome, reason: String, discard: bool) {
    tracing::info!(%id, job = %job_id, ?outcome, %reason, "hunt moving on from a copy");
    app.hunts.update(id, |h| {
        finish_attempt(h, job_id, outcome, Some(reason));
        h.download_id = None;
        h.status = HuntStatus::Searching;
    });
    if discard {
        crate::downloads::discard(app, job_id).await;
    } else {
        // One unfinished copy per hunt, and only its whole tracks.
        crate::downloads::forget_stopped(app, id, Some(job_id)).await;
        app.downloads.trim(&app.data_dir, job_id).await;
    }
    next_source(app, id);
}

/// The hunt's last copy, stopped part way with some tracks whole: what a next copy
/// only has to finish.
fn partial_of(app: &AppState, hunt: &Hunt) -> Option<DownloadJob> {
    if hunt.download_id.is_some() {
        return None;
    }
    let last = hunt.attempts.iter().rev().find(|a| !a.job_id.is_empty() && a.free.is_none())?;
    app.downloads.get(&last.job_id).filter(|job| {
        job.hunt_id.as_deref() == Some(hunt.id.as_str())
            && !crate::downloads::is_external(job)
            && matches!(job.status, JobStatus::Failed | JobStatus::Cancelled)
            && job.files.iter().any(|f| f.status == FileStatus::Done)
    })
}

/// The best copy that has every one of `missing` at the `kept` quality, and the files
/// to fetch from it, leaving out the people in `tried`.
#[must_use]
pub fn pick_fill<S: std::hash::BuildHasher>(
    missing: &[ExpectedTrack],
    kept: delune_core::Quality,
    candidates: &[Candidate],
    tried: &HashSet<(String, String), S>,
) -> Option<(Candidate, Vec<RequestedFile>)> {
    let mut usable: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.audio_files > 0 && !tried.contains(&(c.username.clone(), c.folder.clone())))
        .collect();
    usable.sort_by(|a, b| Candidate::compare_in(a, b, 1));
    usable.into_iter().find_map(|c| {
        let audio: Vec<_> = c.files.iter().filter(|f| f.audio).collect();
        let picks = album_check::fill_in(missing, &offered(c), kept)?;
        let files = picks.iter().map(|&j| RequestedFile { path: audio[j].path.clone(), size: audio[j].size }).collect();
        Some((c.clone(), files))
    })
}

/// Finish hunt `id`'s stopped copy from someone else, fetching only the tracks it
/// lacks. True when that's on its way.
async fn finish_partial(app: &AppState, id: &str, partial: &DownloadJob, candidates: &[Candidate]) -> bool {
    let Some(hunt) = app.hunts.get(id) else { return false };
    let (data_dir, job) = (app.data_dir.clone(), partial.clone());
    let needed = tokio::task::spawn_blocking(move || crate::downloads::still_needed(&data_dir, &job)).await;
    let Ok(Some((missing, kept))) = needed else { return false };
    let Some((candidate, files)) = pick_fill(&missing, kept, candidates, &tried(&hunt)) else { return false };
    match crate::downloads::fill(app, &partial.id, &candidate.username, &candidate.folder, &files).await {
        Ok(job) => {
            tracing::info!(%id, from = %candidate.username, tracks = files.len(), "hunt finishing a copy");
            let updated = app.hunts.update(id, |h| {
                h.attempts.push(HuntAttempt {
                    username: candidate.username.clone(),
                    folder: candidate.folder.clone(),
                    quality_label: candidate.quality_label.clone(),
                    job_id: job.id.clone(),
                    outcome: AttemptOutcome::Running,
                    reason: None,
                    picked: false,
                    started_at: now(),
                    free: None,
                    external: None,
                });
                h.status = HuntStatus::Downloading;
                h.no_flac = false;
                h.download_id = Some(job.id.clone());
                h.options.clear();
                h.free_offer = None;
                h.last_searched = Some(now());
                h.message = None;
            });
            changed(app);
            if let Some(hunt) = updated {
                settled(app, &hunt);
            }
            watch_download(app, id, &job.id);
            true
        }
        Err(reason) => {
            tracing::info!(%id, %reason, "couldn't finish the copy; looking for a whole one");
            false
        }
    }
}

/// Try the next person, or wait for the wishlist's schedule after too many failures.
fn next_source(app: &AppState, id: &str) {
    let Some(hunt) = app.hunts.get(id) else { return };
    if failures(&hunt) >= MAX_SOURCES {
        let hunt = app.hunts.update(id, |h| {
            h.status = HuntStatus::Watching;
            h.download_id = None;
            h.last_searched = Some(now());
            h.message = Some(format!("{MAX_SOURCES} copies didn't work out"));
        });
        changed(app);
        if let Some(hunt) = hunt {
            settled(app, &hunt);
        }
        let (app, id) = (app.clone(), id.to_owned());
        tokio::spawn(async move { fall_back(&app, &id).await });
        return;
    }
    app.hunts.update(id, |h| h.status = HuntStatus::Searching);
    changed(app);
    launch(app, id);
}

/// A download finished its review check. For a hunt's download, check it's the whole
/// album: a faulty copy the hunt chose itself is thrown away and the next one tried.
/// True when the download may go on to be imported automatically.
pub async fn checked(app: &AppState, job_id: &str) -> bool {
    let Some(hunt) = app.hunts.by_job(job_id) else { return true };
    let attempt = hunt.attempts.iter().rev().find(|a| a.job_id == job_id);
    let external = attempt.is_some_and(|a| a.external.is_some());
    // An outside downloader's copy is never thrown away for its faults: it was the
    // last resort, so it waits in Review with them flagged.
    let picked = attempt.is_some_and(|a| a.picked) || external;
    let free = attempt.and_then(|a| a.free);
    let review = app.downloads.review(job_id);
    let faults = match &review {
        Some((_, ReviewState::Ready, Some(checked))) => checked.report.faults.clone(),
        _ => vec!["Its files couldn't be checked".to_owned()],
    };
    if !faults.is_empty() && !picked {
        give_up(app, &hunt.id, job_id, AttemptOutcome::Faulty, faults.join(". "), true).await;
        return false;
    }
    // Checked again (a restart, new naming settings): it's been said already.
    let again = hunt.status == HuntStatus::Review && attempt.is_some_and(|a| a.outcome == AttemptOutcome::Ready);
    app.hunts.update(&hunt.id, |h| {
        finish_attempt(h, job_id, AttemptOutcome::Ready, None);
        h.status = HuntStatus::Review;
        h.message = None;
        h.kept_options.clear();
    });
    let tracks = hunt.tracks.len();
    // A playlist's albums are summed up once the whole playlist is done.
    let tell = if hunt.playlist.is_some() { Notifier::record } else { Notifier::notify_about };
    if !again {
        tell(
            &app.notifications,
            &hunt.requested_by,
            NotificationKind::ReviewReady,
            hunt.album.clone(),
            Some(if faults.is_empty() && hunt.only_missing {
                format!("{tracks} missing {}, ready for review", if tracks == 1 { "song" } else { "songs" })
            } else if faults.is_empty() {
                format!("All {tracks} tracks, ready for review")
            } else if external {
                "Needs a look in Review".to_owned()
            } else {
                "Your pick, ready for review".to_owned()
            }),
            "/review",
            hunt_about(&hunt),
        );
    }
    crate::events::changed(app, crate::events::Topic::Notifications);
    changed(app);
    if let Some(hunt) = app.hunts.get(&hunt.id) {
        playlist_done(app, &hunt);
    }
    // A free source's or outside downloader's copy always waits in Review for someone
    // to look at.
    free.is_none() && !external
}

/// A download's status changed: a hunt's copy that was imported is done, and one
/// removed from Review ends the hunt.
pub fn job_changed(app: &AppState, job: &DownloadJob) {
    let Some(hunt) = app.hunts.by_job(&job.id) else { return };
    // A free source's or fallback fetch that didn't work out: back to waiting for Soulseek.
    if (fetching_free(&hunt) || fetching_external(&hunt))
        && hunt.status == HuntStatus::Downloading
        && matches!(job.status, JobStatus::Failed | JobStatus::Cancelled)
    {
        let stopped = job.status == JobStatus::Cancelled;
        fetch_failed(app, &hunt, &job.id, job.error.as_deref(), job.last_line.as_deref(), stopped);
        return;
    }
    let status = match (hunt.status, job.status) {
        (_, JobStatus::Imported) => HuntStatus::Done,
        // Every file is here; the review check decides whether it's the album.
        (HuntStatus::Downloading, JobStatus::Ready) => HuntStatus::Checking,
        // Removed from Review, or while it was being checked for it.
        (HuntStatus::Review | HuntStatus::Checking, JobStatus::Cancelled) => HuntStatus::Cancelled,
        _ => return,
    };
    app.hunts.update(&hunt.id, |h| {
        h.status = status;
        if status == HuntStatus::Cancelled {
            h.download_id = None;
            // Still being checked, it was in Downloads, not Review yet.
            let from = if hunt.status == HuntStatus::Checking { "Downloads" } else { "Review" };
            h.message = Some(format!("Removed from {from}."));
        }
    });
    changed(app);
    if status == HuntStatus::Done {
        // Explore stops offering it, and a newer pick takes its place.
        crate::explore::changed(app);
    }
    // The hunt is over: nothing it left part way is wanted.
    let (app, hunt_id) = (app.clone(), hunt.id.clone());
    tokio::spawn(async move { crate::downloads::forget_stopped(&app, &hunt_id, None).await });
}

/// Hunt `hunt`'s free or fallback fetch, job `job_id`, ended without the album
/// (`error`, and the downloader's `last_line`): back to waiting for Soulseek, with any
/// copies kept aside on offer again. `stopped` when a person stopped it: then the
/// integrations don't take it up again by themselves. Otherwise, after the integrations
/// or the outside downloader missed, whoever is left is asked: the outside downloader
/// (once), or a service that hasn't really had it yet (cut off by a restart, say).
fn fetch_failed(
    app: &AppState,
    hunt: &Hunt,
    job_id: &str,
    error: Option<&str>,
    last_line: Option<&str>,
    stopped: bool,
) {
    let reason = error.map_or_else(|| "Stopped.".to_owned(), str::to_owned);
    let external = hunt.attempts.iter().rev().find(|a| a.job_id == job_id).and_then(|a| a.external.clone());
    let updated = app.hunts.update(&hunt.id, |h| {
        finish_attempt(h, job_id, AttemptOutcome::Failed, Some(reason));
        if stopped {
            h.integrations_waiting.clear();
        }
        if let Some(name) = &external {
            fetch_missed(h, name, error, last_line);
        } else {
            h.download_id = None;
            h.status = HuntStatus::Watching;
        }
    });
    changed(app);
    // Each is asked only once, and a service that can't be used now isn't in the
    // source order, so this never hands it over again and again.
    if let Some(hunt) = updated
        && !stopped
        && external.is_some()
        && hunt.integrations_tried
        && (!hunt.fallback_tried || !hunt.integrations_waiting.is_empty())
        && let Ok(runtime) = tokio::runtime::Handle::try_current()
    {
        let (app, id) = (app.clone(), hunt.id.clone());
        runtime.spawn(async move { fall_back(&app, &id).await });
    }
}

/// Bring every hunt that's still going in line with its download as that is now. A
/// fetch cut off by a restart, a download that's gone, or a status change missed while
/// delune was busy must never leave a hunt saying Downloading for a copy that ended,
/// or Review for one already in the library.
pub fn reconcile(app: &AppState) {
    for hunt in app.hunts.snapshot() {
        let Some(job_id) = hunt.download_id.clone().filter(|_| active(hunt.status)) else { continue };
        match app.downloads.get(&job_id) {
            Some(job) => job_changed(app, &job),
            None if hunt.status == HuntStatus::Downloading && (fetching_free(&hunt) || fetching_external(&hunt)) => {
                fetch_failed(app, &hunt, &job_id, Some("It was removed from Downloads."), None, false);
            }
            // A Soulseek copy's watcher notices by itself.
            None => {}
        }
    }
}

/// The wishlist's turn went to a waiting hunt: search again with its allowance.
pub(crate) async fn watch_once(app: &AppState, id: &str) {
    app.hunts.update(id, |h| h.last_searched = Some(now()));
    search_and_start(app, id, true).await;
}

/// A hunt stopped searching. A single album tells its owner straight away when it
/// needs a pick or every copy failed; a playlist's albums are summed up by
/// [`playlist_done`] once the last of them settles.
fn settled(app: &AppState, hunt: &Hunt) {
    if hunt.playlist.is_some() {
        if hunt.status == HuntStatus::NeedsPick {
            app.notifications.record(
                &hunt.requested_by,
                NotificationKind::PickACopy,
                hunt.album.clone(),
                Some(
                    hunt.playlist
                        .as_ref()
                        .map_or_else(|| "Pick a copy".to_owned(), |p| format!("Pick a copy, from {p}")),
                ),
                "/downloads",
                hunt_about(hunt),
            );
        }
        playlist_done(app, hunt);
        return;
    }
    let mut notified = app.hunts.notified.lock().unwrap_or_else(PoisonError::into_inner);
    if notified.contains(&hunt.id) {
        return;
    }
    let (kind, title, detail) = match hunt.status {
        HuntStatus::NeedsPick => (NotificationKind::PickACopy, hunt.album.clone(), Some("Pick a copy".to_owned())),
        HuntStatus::Watching if failures(hunt) >= MAX_SOURCES => {
            (NotificationKind::DownloadFailed, hunt.album.clone(), Some("Not found yet, still looking".to_owned()))
        }
        _ => return,
    };
    notified.insert(hunt.id.clone());
    drop(notified);
    if kind == NotificationKind::PickACopy && !may_pick(app, &hunt.requested_by) {
        pick_for(app, hunt, title);
    } else {
        app.notifications.notify_about(&hunt.requested_by, kind, title, detail, "/downloads", hunt_about(hunt));
    }
    crate::events::changed(app, crate::events::Topic::Notifications);
}

/// Whether anyone may pick a copy of `owner`'s hunt: they themselves, or someone
/// who manages delune and may ([`pick_for`]).
fn someone_may_pick(app: &AppState, owner: &str) -> bool {
    may_pick(app, owner) || app.accounts.managers().iter().any(|m| may_pick(app, m))
}

/// Whether `username` may pick a copy themselves, as [`pick`] asks.
fn may_pick(app: &AppState, username: &str) -> bool {
    app.accounts.person(username).is_some_and(|p| p.permissions.search && p.permissions.download)
}

/// Hunt `hunt` needs a pick its owner can't make (an approved request's, for someone
/// who may only ask): the people who manage delune and may download pick it, and the
/// owner hears it's being looked at.
fn pick_for(app: &AppState, hunt: &Hunt, title: String) {
    let owner = hunt.requested_by.as_str();
    for manager in app.accounts.managers().into_iter().filter(|m| m != owner && may_pick(app, m)) {
        app.notifications.notify_about(
            &manager,
            NotificationKind::PickACopy,
            title.clone(),
            Some(format!("Pick a copy for {owner}")),
            "/downloads",
            hunt_about(hunt).by(owner),
        );
    }
    app.notifications.record(
        owner,
        NotificationKind::RequestApproved,
        title,
        Some("Being looked at".to_owned()),
        "/downloads",
        hunt_about(hunt),
    );
}

/// The album a hunt is for, with its cover.
fn hunt_about(hunt: &Hunt) -> crate::notifications::About {
    crate::notifications::About::album(Some(&hunt.artist), &hunt.album).cover(hunt.cover.as_deref())
}

/// How a playlist's hunts ended up, once none of them is still busy.
#[derive(Debug, Default, PartialEq, Eq)]
struct PlaylistTally {
    ready: usize,
    pick: usize,
    missing: usize,
}

fn tally(batch: &[&Hunt]) -> Option<PlaylistTally> {
    let busy = |h: &&&Hunt| matches!(h.status, HuntStatus::Searching | HuntStatus::Downloading | HuntStatus::Checking);
    if batch.is_empty() || batch.iter().any(|h| busy(&h)) {
        return None;
    }
    let mut tally = PlaylistTally::default();
    for hunt in batch {
        match hunt.status {
            HuntStatus::Review | HuntStatus::Done => tally.ready += 1,
            HuntStatus::NeedsPick => tally.pick += 1,
            HuntStatus::Watching => tally.missing += 1,
            _ => {}
        }
    }
    Some(tally)
}

/// The one notification for a playlist: sent when the last of its albums settles.
fn playlist_done(app: &AppState, hunt: &Hunt) {
    let Some(playlist) = hunt.playlist.as_deref() else { return };
    let items = app.hunts.snapshot();
    let batch: Vec<&Hunt> = items
        .iter()
        .filter(|h| h.requested_by == hunt.requested_by && h.playlist.as_deref() == Some(playlist))
        .filter(|h| h.status != HuntStatus::Cancelled)
        .collect();
    let Some(tally) = tally(&batch) else { return };
    // Once per batch: adding the playlist again (new hunts) makes a new one.
    let newest = batch.iter().map(|h| h.created_at).max().unwrap_or_default();
    let key = format!("playlist:{}:{playlist}:{newest}:{}", hunt.requested_by, batch.len());
    {
        let mut notified = app.hunts.notified.lock().unwrap_or_else(PoisonError::into_inner);
        if !notified.insert(key) {
            return;
        }
    }
    let mut parts = Vec::new();
    if tally.ready > 0 {
        parts.push(format!("{} ready", tally.ready));
    }
    if tally.pick > 0 {
        parts.push(format!("{} to pick", tally.pick));
    }
    if tally.missing > 0 {
        parts.push(format!("{} not found yet", tally.missing));
    }
    let link = if tally.ready > 0 { "/review" } else { "/downloads" };
    app.notifications.notify(
        &hunt.requested_by,
        NotificationKind::PlaylistDone,
        playlist.to_owned(),
        Some(parts.join(", ")),
        link,
    );
    crate::events::changed(app, crate::events::Topic::Notifications);
}

pub(crate) fn changed(app: &AppState) {
    crate::events::changed(app, crate::events::Topic::Hunts);
}

// ---------------------------------------------------------------------------------
// Routes

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Get only `tracks`, what the library's `target` lacks and nothing else is getting, for
/// `username`. Always a hunt of its own: an earlier one may have the rest in Review.
pub(crate) fn hunt_missing(
    app: &AppState,
    username: &str,
    target: &delune_core::api::TargetAlbum,
    tracks: Vec<HuntTrack>,
    new_album: bool,
) -> Result<Hunt, Box<Response>> {
    let request = HuntRequest {
        artist: target.artist.clone(),
        album: target.album.clone(),
        year: None,
        cover: None,
        deezer_id: None,
        tracks,
        min_quality: delune_core::api::MinQuality::Lossless,
        playlist: None,
        again: true,
        via: HuntVia::Soulseek,
        target_album: Some(target.clone()),
    };
    let (_, hunt) = add_hunt(app, username, request, Some(OnlyMissing { new_album }))?;
    launch(app, &hunt.id);
    changed(app);
    Ok(hunt)
}

/// Make a hunt from a request, or return the one already going for that album.
pub(crate) fn create_hunt(app: &AppState, username: &str, request: HuntRequest) -> Result<(bool, Hunt), Box<Response>> {
    add_hunt(app, username, request, None)
}

/// A hunt after only what a library album lacks.
#[derive(Clone, Copy)]
struct OnlyMissing {
    /// Whether it counts towards the day's albums: the album's first does.
    new_album: bool,
}

fn add_hunt(
    app: &AppState,
    username: &str,
    request: HuntRequest,
    only_missing: Option<OnlyMissing>,
) -> Result<(bool, Hunt), Box<Response>> {
    let (artist, album) = (request.artist.trim().to_owned(), request.album.trim().to_owned());
    if artist.is_empty() || album.is_empty() {
        return Err(Box::new(error(StatusCode::BAD_REQUEST, "no-album", "Say which album, and by whom.")));
    }
    // Taken before the hunts, so the two locks are never held together.
    let jobs = app.downloads.list();
    let mut items = app.hunts.lock();
    let same = |h: &&Hunt| {
        h.requested_by == username
            && active(h.status)
            && !h.only_missing
            && h.artist.eq_ignore_ascii_case(&artist)
            && h.album.eq_ignore_ascii_case(&album)
    };
    if only_missing.is_none()
        && let Some(existing) = items.iter().find(same)
    {
        return Ok((false, existing.clone()));
    }
    if let Some(message) =
        crate::quotas::refusal_with(app, username, &jobs, &items, only_missing.is_none_or(|m| m.new_album))
    {
        return Err(Box::new(crate::quotas::response(&message)));
    }
    if items.iter().filter(|h| h.requested_by == username && active(h.status)).count() >= MAX_ACTIVE {
        return Err(Box::new(error(
            StatusCode::CONFLICT,
            "too-many-hunts",
            "You're already getting a lot of albums. Let some finish first.",
        )));
    }
    let hunt = Hunt {
        id: crate::store::new_id("h"),
        artist,
        album,
        year: request.year,
        cover: crate::artwork::safe_cover(request.cover.as_deref()),
        tracks: request.tracks,
        requested_by: username.to_owned(),
        created_at: now(),
        status: HuntStatus::Searching,
        min_quality: request.min_quality.at_least_lossless(),
        attempts: Vec::new(),
        options: Vec::new(),
        download_id: None,
        playlist: request.playlist,
        message: None,
        last_searched: None,
        no_flac: false,
        deezer_id: request.deezer_id,
        tracks_guessed: false,
        free_offer: None,
        free_declined: Vec::new(),
        looking_up: false,
        fallback_tried: false,
        integrations_tried: false,
        integrations_waiting: Vec::new(),
        kept_options: Vec::new(),
        target_album: request.target_album,
        only_missing: only_missing.is_some(),
    };
    items.push(hunt.clone());
    app.hunts.save(&items);
    Ok((true, hunt))
}

/// Whether the library already has every track of the album asked for, at the
/// quality asked for or better, unless the request says to get it again. If the
/// library can't be checked, it doesn't; if no tracklist can be found, having the
/// album at all counts. A copy below the quality asked for is worth upgrading.
pub(crate) async fn in_library(app: &AppState, request: &HuntRequest) -> bool {
    if request.again || request.artist.trim().is_empty() || request.album.trim().is_empty() {
        return false;
    }
    let (artist, album) = (request.artist.trim(), request.album.trim());
    let found = crate::library::lookup(app, Some(artist), album, None).await;
    if found.state != delune_core::api::LibraryState::InLibrary
        || !crate::library::good_enough(&found, request.min_quality.at_least_lossless())
    {
        return false;
    }
    if request.tracks.is_empty()
        && let Some((id, _, _)) = deezer_album(app, artist, album).await
        && let Some(tracks) = deezer_tracks(app, id).await
    {
        return crate::library::has_whole(&found, &tracks, None);
    }
    crate::library::has_whole(&found, &request.tracks, None)
}

/// Fill in the tracklist from Deezer when the client named the album there.
pub(crate) async fn with_deezer(app: &AppState, mut request: HuntRequest) -> HuntRequest {
    if request.tracks.is_empty()
        && let Some(id) = request.deezer_id
    {
        // [`in_library`] reads the library next: start that now, so it's ready (a
        // lookup is kept a minute) by the time the tracklist is.
        let (artist, album) = (request.artist.trim().to_owned(), request.album.trim().to_owned());
        let warm = async {
            if !request.again && !artist.is_empty() && !album.is_empty() {
                crate::library::lookup(app, Some(&artist), &album, None).await;
            }
        };
        let (tracks, ()) = tokio::join!(deezer_tracks(app, id), warm);
        request.tracks = tracks.unwrap_or_default();
    }
    request
}

/// `GET /api/v1/hunts`: yours, or everyone's if you may approve.
#[utoipa::path(
    get,
    operation_id = "hunts_list",
    path = "/api/v1/hunts",
    tag = "hunts",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::Hunt>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<Hunt>> {
    Json(app.hunts.snapshot().into_iter().filter(|h| user.can_see(Some(&h.requested_by))).collect())
}

/// `POST /api/v1/hunts`: get the best complete copy of an album.
#[utoipa::path(
    post,
    operation_id = "hunts_create",
    path = "/api/v1/hunts",
    tag = "hunts",
    request_body = delune_core::api::HuntRequest,
    responses(
        (status = 201, description = "Started, `looking_up` until it's searched for", body = delune_core::api::Hunt),
        (status = 200, description = "Already going", body = delune_core::api::Hunt),
        (status = 400, description = "Bad request", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 409, description = "Too many going, or already in the library", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn create(State(app): State<AppState>, user: CurrentUser, Json(request): Json<HuntRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "download") {
        return denied;
    }
    let mut request = request;
    request.target_album = match crate::library::check_target(&app, &user, request.target_album).await {
        Ok(target) => target,
        Err(refused) => return *refused,
    };
    if request.via == HuntVia::External {
        if let Some(denied) = user.refuse_unless(|p| p.settings, "fetch with the outside downloader") {
            return denied;
        }
        let settings = app.external.settings();
        if !crate::external::ready(&settings) || app.accounts.mode() == delune_core::api::AuthMode::Open {
            return error(StatusCode::CONFLICT, "no-command", "No downloader is set up.");
        }
    }
    // One album asked for by hand: "already in your library" is the answer straight
    // away (before any quota), so the client can offer to get it anyway. A library
    // that's slow to say is asked again in the background, like the tracklist.
    let have = tokio::time::timeout(prep::ASK_LIBRARY_FOR, in_library(&app, &request)).await.unwrap_or(false);
    if have {
        return error(StatusCode::CONFLICT, "in-library", "That album's already in your library.");
    }
    match prep::insert(&app, &user.username, &request) {
        Ok((true, hunt)) => {
            prep::look_up(&app, &user.username, vec![(hunt.id.clone(), request)], None);
            changed(&app);
            (StatusCode::CREATED, Json(hunt)).into_response()
        }
        Ok((false, hunt)) => Json(hunt).into_response(),
        Err(response) => *response,
    }
}

/// `POST /api/v1/hunts/batch`: many albums at once, such as a playlist's.
#[utoipa::path(
    post,
    operation_id = "hunts_create_many",
    path = "/api/v1/hunts/batch",
    tag = "hunts",
    request_body = Vec<delune_core::api::HuntRequest>,
    responses(
        (status = 200, description = "OK", body = delune_core::api::HuntBatch),
        (status = 400, description = "Bad request", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 409, description = "Too many going", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn create_many(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(requests): Json<Vec<HuntRequest>>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "download") {
        return denied;
    }
    if requests.len() > MAX_BATCH {
        return error(
            StatusCode::BAD_REQUEST,
            "too-many-albums",
            &format!("That's more than {MAX_BATCH} albums. Start them in smaller groups."),
        );
    }
    // Every album goes in now; each is looked up in the background, then searched for.
    let mut result = HuntBatch { started: 0, already: 0, in_library: 0 };
    let mut fresh = Vec::new();
    for mut request in requests {
        request.target_album = match crate::library::check_target(&app, &user, request.target_album).await {
            Ok(target) => target,
            Err(refused) if fresh.is_empty() && result.already == 0 => return *refused,
            Err(_) => break,
        };
        match prep::insert(&app, &user.username, &request) {
            Ok((true, hunt)) => {
                result.started += 1;
                fresh.push((hunt.id, request));
            }
            Ok((false, _)) => result.already += 1,
            Err(response) if fresh.is_empty() && result.already == 0 => return *response,
            Err(_) => break,
        }
    }
    prep::look_up(&app, &user.username, fresh, None);
    changed(&app);
    Json(result).into_response()
}

fn owned(app: &AppState, user: &CurrentUser, id: &str) -> Result<Hunt, Box<Response>> {
    app.hunts
        .get(id)
        .filter(|h| user.can_see(Some(&h.requested_by)))
        .ok_or_else(|| Box::new(error(StatusCode::NOT_FOUND, "no-such-hunt", "That album isn't being looked for.")))
}

/// `POST /api/v1/hunts/{id}/pick`: download one of the closest copies anyway.
#[utoipa::path(
    post,
    operation_id = "hunts_pick",
    path = "/api/v1/hunts/{id}/pick",
    tag = "hunts",
    params(("id" = String, Path)),
    request_body = delune_core::api::HuntPick,
    responses(
        (status = 200, description = "Downloading it", body = delune_core::api::Hunt),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn pick(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(pick): Json<HuntPick>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "download") {
        return denied;
    }
    let hunt = match owned(&app, &user, &id) {
        Ok(hunt) => hunt,
        Err(response) => return *response,
    };
    // Only a copy that's really on its way stops a pick; an id left from one that ended doesn't.
    if running_download(&app, &hunt).is_some() {
        return error(StatusCode::CONFLICT, "already-downloading", "A copy of this is already downloading.");
    }
    let Some(option) = hunt.options.iter().find(|o| o.candidate.id == pick.candidate_id) else {
        return error(StatusCode::NOT_FOUND, "no-such-copy", "That copy isn't on offer any more. Search again.");
    };
    // The album was counted when the hunt began; this puts it on the way again.
    if hunt.requested_by == user.username
        && let Some(refused) = crate::quotas::refuse(&app, &user.username, false)
    {
        return refused;
    }
    start_attempt(&app, &id, &option.candidate.clone(), true);
    match app.hunts.get(&id) {
        Some(hunt) if hunt.download_id.is_some() => Json(hunt).into_response(),
        _ => error(StatusCode::CONFLICT, "download-failed", "That copy couldn't be started. Try another."),
    }
}

/// `POST /api/v1/hunts/{id}/external`: fetch the album with the outside downloader
/// now, instead of waiting on Soulseek, or again after a fetch that missed. The copies
/// on offer are kept and come back if it fails. What it gets always waits in Review.
#[utoipa::path(
    post,
    operation_id = "hunts_fetch_external",
    path = "/api/v1/hunts/{id}/external",
    tag = "hunts",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "Fetching it", body = delune_core::api::Hunt),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "No downloader, busy, or not on Deezer", body = delune_core::api::ApiError),
        (status = 429, description = "Over today's limit", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn external(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "fetch with the outside downloader") {
        return denied;
    }
    if let Err(response) = owned(&app, &user, &id) {
        return *response;
    }
    match fetch_external(&app, &id).await {
        Ok(hunt) => Json(hunt).into_response(),
        Err(NoFetch::Refused(status, code, reason)) => error(status, code, &reason),
        Err(NoFetch::Quota(response)) => *response,
        Err(NoFetch::Off) => error(StatusCode::CONFLICT, "busy", "It's already downloading, or found a copy."),
    }
}

/// `POST /api/v1/hunts/{id}/integrations/{provider}`: fetch the album with one
/// integration now, by hand ("Fetch with Deezer"). Its copy waits in Review.
#[utoipa::path(
    post,
    operation_id = "hunts_fetch_integration",
    path = "/api/v1/hunts/{id}/integrations/{provider}",
    tag = "hunts",
    params(("id" = String, Path), ("provider" = delune_core::Provider, Path, description = "deezer, qobuz, tidal or youtube-music")),
    responses(
        (status = 200, description = "Fetching it", body = delune_core::api::Hunt),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Not connected, or busy", body = delune_core::api::ApiError),
        (status = 429, description = "Over today's limit", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn integration(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath((id, provider)): UrlPath<(String, String)>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "fetch with an integration") {
        return denied;
    }
    if app.accounts.mode() == delune_core::api::AuthMode::Open {
        return error(StatusCode::FORBIDDEN, "needs-sign-in", "Integrations need sign-in: connect Navidrome first.");
    }
    let Some(provider) = crate::integrations::provider_from_slug(&provider) else {
        return error(StatusCode::NOT_FOUND, "not-an-integration", "delune has no integration for that service.");
    };
    let hunt = match owned(&app, &user, &id) {
        Ok(hunt) => hunt,
        Err(response) => return *response,
    };
    if !app.integrations.in_order().contains(&provider) {
        return error(
            StatusCode::CONFLICT,
            "not-connected",
            &format!("{} isn't connected. Connect it in Settings → Integrations.", provider.name()),
        );
    }
    // Today's fetch is taken now; refused below, or stopped before it runs, it's given back.
    let slots = crate::integrations::Reserved::take(&app.integrations, &[provider]);
    if slots.providers().is_empty() {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "over-limit",
            &format!("Over today's limit for {}.", provider.name()),
        );
    }
    let waiting = matches!(hunt.status, HuntStatus::Watching | HuntStatus::NeedsPick);
    if hunt.download_id.is_some() || !waiting || hunt.only_missing {
        return error(StatusCode::CONFLICT, "busy", "It's already downloading, or found a copy.");
    }
    if let Some(refused) = crate::quotas::refuse(&app, &hunt.requested_by, false) {
        return refused;
    }
    let Some(_claim) = app.external.claim(&id) else {
        return error(StatusCode::CONFLICT, "busy", "It's already being handed over.");
    };
    // By hand it may go again; the integrations won't go by themselves afterwards
    // (marked once its job starts).
    let hunt = identified(&app, &hunt).await;
    let meta = fetch_metadata(&app, &hunt).await;
    tracing::info!(%id, by = %user.username, provider = crate::integrations::slug(provider), "fetching with an integration by hand");
    match start_integrations(&app, &id, slots, meta, Handover::ByHand(provider)) {
        Some(hunt) => Json(hunt).into_response(),
        None => error(StatusCode::CONFLICT, "busy", "It's already downloading, or found a copy."),
    }
}

/// `POST /api/v1/hunts/{id}/retry`: search again now.
#[utoipa::path(
    post,
    operation_id = "hunts_retry",
    path = "/api/v1/hunts/{id}/retry",
    tag = "hunts",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "Searching", body = delune_core::api::Hunt),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn retry(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "download") {
        return denied;
    }
    let hunt = match owned(&app, &user, &id) {
        Ok(hunt) => hunt,
        Err(response) => return *response,
    };
    if !matches!(hunt.status, HuntStatus::NeedsPick | HuntStatus::Watching | HuntStatus::Cancelled) {
        return error(StatusCode::CONFLICT, "busy", "It's already being looked for or downloaded.");
    }
    // A cancelled hunt stopped counting; any other was counted when it began.
    if hunt.requested_by == user.username
        && let Some(refused) = crate::quotas::refuse(&app, &user.username, hunt.status == HuntStatus::Cancelled)
    {
        return refused;
    }
    Json(search_again(&app, &id)).into_response()
}

/// Search for hunt `id` from the start: everyone may be asked again.
pub(crate) fn search_again(app: &AppState, id: &str) -> Option<Hunt> {
    app.hunts.results.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    let hunt = app.hunts.update(id, |h| {
        h.status = HuntStatus::Searching;
        h.message = None;
        for attempt in &mut h.attempts {
            attempt.started_at = 0;
        }
    });
    app.hunts.notified.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    launch(app, id);
    changed(app);
    hunt
}

/// The hunt, when `user` asked for it or is an admin: only they may act on a free
/// copy. 404 for a hunt they can't see, 403 for one they can but didn't ask for.
fn requested(app: &AppState, user: &CurrentUser, id: &str) -> Result<Hunt, Box<Response>> {
    let hunt = owned(app, user, id)?;
    if user.admin || hunt.requested_by == user.username {
        Ok(hunt)
    } else {
        Err(Box::new(error(
            StatusCode::FORBIDDEN,
            "not-allowed",
            "Only whoever asked for it, or an admin, can do that.",
        )))
    }
}

/// `POST /api/v1/hunts/{id}/free`: get the free copy on offer. It goes through the
/// album check and waits in Review, like any other copy.
#[utoipa::path(
    post,
    operation_id = "hunts_get_free",
    path = "/api/v1/hunts/{id}/free",
    tag = "hunts",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "Downloading it", body = delune_core::api::Hunt),
        (status = 403, description = "Not whoever asked for it nor an admin, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Nothing to get, or already downloading", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn get_free(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    match take_free(&app, &user, &id) {
        Ok(hunt) => Json(hunt).into_response(),
        Err(response) => *response,
    }
}

/// Start fetching hunt `id`'s free copy for `user`: the hunt as it is afterwards.
pub(crate) fn take_free(app: &AppState, user: &CurrentUser, id: &str) -> Result<Hunt, Box<Response>> {
    let hunt = requested(app, user, id)?;
    let fail = |status, code: &str, message: &str| Err(Box::new(error(status, code, message)));
    if hunt.download_id.is_some() {
        return fail(StatusCode::CONFLICT, "already-downloading", "A copy of this is already downloading.");
    }
    let Some(offer) = hunt.free_offer.clone() else {
        return fail(StatusCode::CONFLICT, "no-free-copy", "There's no free copy of this on offer.");
    };
    if offer.source != FreeSource::InternetArchive {
        return fail(StatusCode::CONFLICT, "open-it-there", "That one is only to be had on its own page.");
    }
    if hunt.requested_by == user.username
        && let Some(refused) = crate::quotas::refuse(app, &user.username, false)
    {
        return Err(Box::new(refused));
    }
    let tracks = expected(&hunt);
    let album = crate::free_flac::FreeAlbum { artist: &hunt.artist, title: &hunt.album, tracks: &tracks };
    let job = match crate::free_flac::get(app, &offer, album, &hunt.requested_by, Some(id)) {
        Ok(job) => job,
        Err(crate::free_flac::NotFetchable::OpenItThere) => {
            return fail(StatusCode::CONFLICT, "open-it-there", "That one is only to be had on its own page.");
        }
        Err(crate::free_flac::NotFetchable::Unknown) => {
            return fail(StatusCode::CONFLICT, "no-free-copy", "There's no free copy of this on offer.");
        }
    };
    tracing::info!(%id, job = %job.id, by = %user.username, "getting the free copy");
    let updated = app.hunts.update(id, |h| {
        h.attempts.push(HuntAttempt {
            username: crate::free_flac::source_name(offer.source).to_owned(),
            folder: offer.url.clone(),
            quality_label: Some("FLAC".to_owned()),
            job_id: job.id.clone(),
            outcome: AttemptOutcome::Running,
            reason: None,
            picked: true,
            started_at: now(),
            free: Some(offer.source),
            external: None,
        });
        h.status = HuntStatus::Downloading;
        h.download_id = Some(job.id.clone());
        h.free_offer = None;
        h.message = None;
    });
    changed(app);
    updated.map_or_else(|| fail(StatusCode::NOT_FOUND, "no-such-hunt", "That album isn't being looked for."), Ok)
}

/// `DELETE /api/v1/hunts/{id}/free`: not now. That source isn't offered for this
/// album again; another one may be, and the hunt keeps watching Soulseek.
#[utoipa::path(
    delete,
    operation_id = "hunts_decline_free",
    path = "/api/v1/hunts/{id}/free",
    tag = "hunts",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "Declined", body = delune_core::api::Hunt),
        (status = 403, description = "Not whoever asked for it nor an admin", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Nothing on offer", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn decline_free(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let hunt = match requested(&app, &user, &id) {
        Ok(hunt) => hunt,
        Err(response) => return *response,
    };
    let Some(offer) = hunt.free_offer else {
        return error(StatusCode::CONFLICT, "no-free-copy", "There's no free copy of this on offer.");
    };
    let updated = app.hunts.update(&id, |h| {
        h.free_offer = None;
        if !h.free_declined.contains(&offer.source) {
            h.free_declined.push(offer.source);
        }
    });
    changed(&app);
    Json(updated).into_response()
}

/// `DELETE /api/v1/hunts/{id}`: stop looking. A copy downloading is stopped and
/// thrown away; one already in Review stays there.
#[utoipa::path(
    delete,
    operation_id = "hunts_remove",
    path = "/api/v1/hunts/{id}",
    tag = "hunts",
    params(("id" = String, Path)),
    responses(
        (status = 204, description = "Done"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let Some(hunt) = app.hunts.get(&id).filter(|h| user.can_remove(Some(&h.requested_by))) else {
        return error(StatusCode::NOT_FOUND, "no-such-hunt", "That album isn't being looked for.");
    };
    {
        let mut items = app.hunts.lock();
        items.retain(|h| h.id != id);
        app.hunts.save(&items);
    }
    if matches!(hunt.status, HuntStatus::Downloading | HuntStatus::Checking)
        && let Some(job) = &hunt.download_id
    {
        app.downloads.cancel(job);
        crate::downloads::discard(&app, job).await;
    }
    // Nor is anything it left part way.
    crate::downloads::forget_stopped(&app, &id, None).await;
    changed(&app);
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod edge_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use delune_core::api::{CandidateFile, MinQuality};
    use delune_core::{Codec, Quality};

    const CD: Quality = Quality::lossless(Codec::Flac, 16, 44_100);
    const HIRES: Quality = Quality::lossless(Codec::Flac, 24, 96_000);
    const MP3: Quality = Quality::lossy(Codec::Mp3, 320);

    fn hunt(tracks: &[(&str, u32)]) -> Hunt {
        Hunt {
            id: "h1".into(),
            artist: "Pink Floyd".into(),
            album: "Animals".into(),
            year: None,
            cover: None,
            tracks: tracks
                .iter()
                .enumerate()
                .map(|(i, (t, d))| HuntTrack {
                    disc: 1,
                    position: u32::try_from(i + 1).unwrap(),
                    title: (*t).into(),
                    duration_secs: Some(*d),
                })
                .collect(),
            requested_by: "aidan".into(),
            created_at: 0,
            status: HuntStatus::Searching,
            min_quality: MinQuality::Any,
            attempts: Vec::new(),
            options: Vec::new(),
            download_id: None,
            playlist: None,
            message: None,
            last_searched: None,
            no_flac: false,
            deezer_id: None,
            tracks_guessed: false,
            free_offer: None,
            free_declined: Vec::new(),
            looking_up: false,
            fallback_tried: false,
            integrations_tried: false,
            integrations_waiting: Vec::new(),
            kept_options: Vec::new(),
            target_album: None,
            only_missing: false,
        }
    }

    #[test]
    fn a_playlist_is_summed_up_only_when_nothing_is_busy() {
        let with = |status| Hunt { status, playlist: Some("Road trip".into()), ..hunt(&[]) };
        let (review, pick, gone, busy) = (
            with(HuntStatus::Review),
            with(HuntStatus::NeedsPick),
            with(HuntStatus::Watching),
            with(HuntStatus::Checking),
        );
        assert_eq!(tally(&[&review, &pick, &busy]), None, "still checking one");
        assert_eq!(tally(&[]), None);
        assert_eq!(tally(&[&review, &review, &pick, &gone]), Some(PlaylistTally { ready: 2, pick: 1, missing: 1 }));
    }

    #[test]
    fn a_playlist_sends_one_notification_and_its_albums_stay_quiet() {
        let app = AppState::default();
        let mut first =
            Hunt { id: "a".into(), status: HuntStatus::NeedsPick, playlist: Some("Road trip".into()), ..hunt(&[]) };
        let second = Hunt { id: "b".into(), status: HuntStatus::Searching, ..first.clone() };
        app.hunts.lock().extend([first.clone(), second]);

        settled(&app, &first);
        let inbox = app.notifications.inbox("aidan").items;
        assert_eq!(inbox.len(), 1, "the pick is recorded");
        assert_eq!(inbox[0].kind, NotificationKind::PickACopy);

        app.hunts.update("b", |h| h.status = HuntStatus::Review);
        first.status = HuntStatus::NeedsPick;
        settled(&app, &first);
        settled(&app, &first);
        let inbox = app.notifications.inbox("aidan").items;
        let done: Vec<_> = inbox.iter().filter(|n| n.kind == NotificationKind::PlaylistDone).collect();
        assert_eq!(done.len(), 1, "one summary, however often it settles");
        assert_eq!(done[0].title, "Road trip");
        assert_eq!(done[0].detail.as_deref(), Some("1 ready, 1 to pick"));
        assert_eq!(done[0].link.as_deref(), Some("/review"));
    }

    #[test]
    fn a_pick_someone_who_may_only_ask_cant_make_goes_to_admins() {
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        accounts.signed_in("sam", false);
        accounts.signed_in("ada", true);
        accounts.set_person_permissions(
            "sam",
            delune_core::api::Permissions { request: true, ..delune_core::api::Permissions::NONE },
        );
        let app = AppState { accounts, ..AppState::default() };
        let stuck = Hunt { status: HuntStatus::NeedsPick, requested_by: "sam".into(), ..hunt(&[]) };
        app.hunts.lock().push(stuck.clone());

        settled(&app, &stuck);
        let ada = app.notifications.inbox("ada").items;
        assert_eq!(ada.len(), 1);
        assert_eq!((ada[0].kind, ada[0].detail.as_deref()), (NotificationKind::PickACopy, Some("Pick a copy for sam")));
        let sam = app.notifications.inbox("sam").items;
        assert_eq!(sam.len(), 1);
        assert_ne!(sam[0].kind, NotificationKind::PickACopy, "nothing Sam could act on");
        assert_eq!(sam[0].detail.as_deref(), Some("Being looked at"));

        // Someone who may download picks for themselves, as before.
        let own = Hunt { id: "h2".into(), status: HuntStatus::NeedsPick, requested_by: "ada".into(), ..hunt(&[]) };
        settled(&app, &own);
        let ada = app.notifications.inbox("ada").items;
        assert_eq!(ada.len(), 2);
        assert!(ada.iter().any(|n| n.detail.as_deref() == Some("Pick a copy")));
    }

    #[test]
    fn a_single_album_says_when_every_copy_failed_once() {
        let app = AppState::default();
        let failed = |n: usize| {
            HuntAttempt {
            username: format!("peer{n}"),
            ..serde_json::from_value(serde_json::json!({
                "username": "x", "folder": "f", "quality_label": null, "job_id": "j", "outcome": "failed", "reason": null, "picked": false, "started_at": now()
            }))
            .unwrap()
        }
        };
        let gave_up =
            Hunt { status: HuntStatus::Watching, attempts: (0..MAX_SOURCES).map(failed).collect(), ..hunt(&[]) };
        settled(&app, &gave_up);
        settled(&app, &gave_up);
        let inbox = app.notifications.inbox("aidan").items;
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].kind, NotificationKind::DownloadFailed);
        assert_eq!(inbox[0].title, "Animals");
        assert_eq!(inbox[0].detail.as_deref(), Some("Not found yet, still looking"));
    }

    const ANIMALS: &[(&str, u32)] = &[
        ("Pigs on the Wing 1", 85),
        ("Dogs", 1023),
        ("Pigs (Three Different Ones)", 680),
        ("Sheep", 620),
        ("Pigs on the Wing 2", 86),
    ];

    fn folder(user: &str, folder: &str, names: &[&str], quality: Quality) -> Candidate {
        let files: Vec<CandidateFile> = names
            .iter()
            .enumerate()
            .map(|(i, n)| CandidateFile {
                path: format!("{folder}\\{n}"),
                name: (*n).into(),
                size: 1000,
                audio: true,
                quality: Some(quality),
                quality_label: Some(quality.to_string()),
                duration_secs: ANIMALS.get(i).map(|(_, d)| *d),
            })
            .collect();
        Candidate {
            id: format!("{user}\u{1f}{folder}"),
            username: user.into(),
            folder: folder.into(),
            title: folder.rsplit('\\').next().unwrap().into(),
            parent: None,
            audio_files: u32::try_from(files.len()).unwrap(),
            total_bytes: 0,
            duration_secs: None,
            quality: Some(quality),
            quality_label: Some(quality.to_string()),
            quality_rank: quality.rank(),
            mixed_quality: false,
            has_cover: false,
            free_slot: true,
            avg_speed: 1000,
            queue_length: 0,
            peer: None,
            files,
        }
    }

    #[test]
    fn searches_leave_out_phrases_soulseek_refuses() {
        let mut h = hunt(&[]);
        h.album = "Wish You Were Here (2011 Remaster)".into();
        assert_eq!(
            hunt_queries(&h, |_| None),
            ["Pink Floyd Wish You Were Here", "Wish You Were Here", "Pink Floyd Wish You"]
        );
        let refused = |q: &str| q.to_lowercase().contains("pink floyd").then(|| "pink floyd".to_owned());
        assert_eq!(hunt_queries(&h, refused), ["Wish You Were Here", "Wish You"], "without the refused artist");
    }

    #[test]
    fn folders_from_someone_else_need_lengths_to_be_checked() {
        let h = hunt(ANIMALS);
        let ours = folder("u", "Music\\Pink Floyd - Animals", WHOLE, CD);
        assert!(from_the_artist(&h, &ours));
        let mut cover = folder("u", "Music\\Tribute Band - Animals", WHOLE, CD);
        assert!(from_the_artist(&h, &cover), "every length is there to check");
        cover.files[0].duration_secs = None;
        assert!(!from_the_artist(&h, &cover));
    }

    const WHOLE: &[&str] = &[
        "01 - Pigs on the Wing 1.flac",
        "02 - Dogs.flac",
        "03 - Pigs (Three Different Ones).flac",
        "04 - Sheep.flac",
        "05 - Pigs on the Wing 2.flac",
    ];

    #[test]
    fn takes_the_best_complete_copy_over_a_better_fragment() {
        let h = hunt(ANIMALS);
        let fragment = folder("hires", "@@a\\Animals", &WHOLE[..3], HIRES);
        let whole = folder("cd", "@@b\\Animals", WHOLE, CD);
        let choice = choose(&h, &expected(&h), &[fragment, whole], &HashSet::new(), PreferredQuality::Highest);
        assert_eq!(choice.best.unwrap().username, "cd");
    }

    #[test]
    fn preferred_quality_decides_between_complete_copies() {
        let h = hunt(ANIMALS);
        let found = [folder("cd", "@@b\\Animals", WHOLE, CD), folder("hires", "@@a\\Animals", WHOLE, HIRES)];
        let best = |p| choose(&h, &expected(&h), &found, &HashSet::new(), p).best.unwrap().username;
        assert_eq!(best(PreferredQuality::Highest), "hires");
        assert_eq!(best(PreferredQuality::Cd), "cd");
    }

    #[test]
    fn an_exact_copy_beats_one_with_extras() {
        let h = hunt(ANIMALS);
        let mut extra = WHOLE.to_vec();
        extra.push("06 - Dogs (Live 1977).flac");
        let found = [folder("extra", "@@a\\Animals", &extra, CD), folder("exact", "@@b\\Animals", WHOLE, CD)];
        let choice = choose(&h, &expected(&h), &found, &HashSet::new(), PreferredQuality::Highest);
        assert_eq!(choice.best.unwrap().username, "exact");
    }

    #[test]
    fn mixed_quality_and_tried_people_are_left_out() {
        let h = hunt(ANIMALS);
        let mut mixed = folder("mixed", "@@a\\Animals", WHOLE, CD);
        mixed.files[0].quality = Some(HIRES);
        let tried_one = folder("tried", "@@b\\Animals", WHOLE, CD);
        let tried: HashSet<_> = [("tried".to_owned(), "@@b\\Animals".to_owned())].into();
        let choice = choose(&h, &expected(&h), &[mixed, tried_one], &tried, PreferredQuality::Highest);
        assert!(choice.best.is_none());
        assert_eq!(choice.options.len(), 1);
        assert_eq!(choice.options[0].candidate.username, "mixed");
        assert_eq!(choice.options[0].problems, vec!["The tracks aren't all the same quality".to_owned()]);
    }

    #[test]
    fn without_a_complete_copy_the_closest_are_offered() {
        let h = hunt(ANIMALS);
        let three = folder("three", "@@a\\Animals", &WHOLE[..3], CD);
        // Lossy copies aren't options; that's "Get anyway" for hunts with no FLAC.
        let four = folder("four", "@@b\\Animals", &WHOLE[..4], HIRES);
        let choice = choose(&h, &expected(&h), &[three, four], &HashSet::new(), PreferredQuality::Highest);
        assert!(choice.best.is_none());
        let order: Vec<_> = choice.options.iter().map(|o| o.candidate.username.as_str()).collect();
        assert_eq!(order, ["four", "three"]);
        assert_eq!(choice.options[0].matched, 4);
        assert_eq!(choice.options[0].problems, vec!["Missing 1 track: Pigs on the Wing 2".to_owned()]);
    }

    #[test]
    fn the_minimum_quality_holds() {
        let mut h = hunt(ANIMALS);
        h.min_quality = MinQuality::Lossless;
        let choice = choose(
            &h,
            &expected(&h),
            &[folder("mp3", "@@a\\Animals", WHOLE, MP3)],
            &HashSet::new(),
            PreferredQuality::Highest,
        );
        assert!(choice.best.is_none());
        assert!(choice.options.is_empty());
    }

    /// After only the missing songs: whoever has the most of them, and only those files.
    #[test]
    fn missing_songs_come_alone_from_whoever_has_most() {
        let mut h = hunt(ANIMALS);
        h.tracks = vec![h.tracks[1].clone(), h.tracks[3].clone()];
        let pick = |copies: &[Candidate], have| {
            choose_missing(&h, copies, &HashSet::new(), have, PreferredQuality::Highest)
                .map(|(c, found)| (c.username, c.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), found.len()))
        };
        let one = folder("one", "@@o\\Animals", &WHOLE[..3], HIRES);
        let (cd, hires) = (folder("cd", "@@c\\Animals", WHOLE, CD), folder("hires", "@@h\\Animals", WHOLE, HIRES));
        let both = vec!["02 - Dogs.flac".to_owned(), "04 - Sheep.flac".to_owned()];
        assert_eq!(pick(&[one.clone(), cd.clone()], None), Some(("cd".into(), both.clone(), 2)));
        assert_eq!(pick(&[hires.clone(), cd.clone()], Some(CD)), Some(("cd".into(), both.clone(), 2)), "like the rest");
        assert_eq!(pick(&[cd, hires], None), Some(("hires".into(), both, 2)));
        assert_eq!(pick(&[one], None), Some(("one".into(), vec!["02 - Dogs.flac".to_owned()], 1)), "some beat none");
        assert_eq!(pick(&[folder("m", "@@m\\Animals", WHOLE, MP3)], None), None, "never lossy");
    }

    /// Only the missing files are downloaded, for the album they're missing from; a song
    /// nobody has is said to be missing still, and with nobody at all the hunt waits.
    #[tokio::test]
    async fn a_hunt_for_missing_songs_downloads_nothing_else() {
        // A Soulseek that's never online, with a password nobody chose.
        let mut secret = [0u8; 16];
        getrandom::fill(&mut secret).unwrap();
        let mut config = delune_soulseek::Config::new("nobody", hex::encode(secret));
        config.server = "127.0.0.1:9".into();
        let app = AppState { soulseek: Some(delune_soulseek::Client::start(config)), ..AppState::default() };
        let album = delune_core::api::TargetAlbum { artist: "Pink Floyd".into(), album: "Animals".into() };
        let mut h = hunt(ANIMALS);
        h.only_missing = true;
        h.target_album = Some(album);
        h.tracks = vec![h.tracks[1].clone(), h.tracks[4].clone()];
        app.hunts.insert(h.clone());

        start_missing(&app, &h, &[], PreferredQuality::Highest).await;
        let waiting = app.hunts.get("h1").unwrap();
        assert_eq!(waiting.status, HuntStatus::Watching);
        assert!(waiting.options.is_empty() && waiting.download_id.is_none());

        // Someone with the first four songs: "Dogs", and not the last.
        let some = folder("cd", "@@c\\Animals", &WHOLE[..4], CD);
        start_missing(&app, &h, &[some], PreferredQuality::Highest).await;
        let started = app.hunts.get("h1").unwrap();
        assert_eq!(started.status, HuntStatus::Downloading);
        assert_eq!(
            started.tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["Dogs"],
            "all it's checked for"
        );
        let job = app.downloads.get(&started.download_id.unwrap()).unwrap();
        assert_eq!(job.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["02 - Dogs.flac"]);
        assert!(looks_after(&app, &job));
    }

    #[test]
    fn a_hunt_never_settles_for_lossy() {
        let h = hunt(ANIMALS);
        assert_eq!(h.min_quality, MinQuality::Any, "even one asking for any quality");
        let opus = Quality::lossy(delune_core::Codec::Opus, 256);
        let lossy = [folder("o", "@@o\\Animals", WHOLE, opus), folder("m", "@@m\\Animals", WHOLE, MP3)];
        let choice = choose(&h, &expected(&h), &lossy, &HashSet::new(), PreferredQuality::Highest);
        assert!(choice.best.is_none() && choice.options.is_empty());
        assert!(lossy_only(&h, &lossy), "says there's no FLAC");

        let mixed = [lossy[0].clone(), folder("f", "@@f\\Animals", WHOLE, CD)];
        let choice = choose(&h, &expected(&h), &mixed, &HashSet::new(), PreferredQuality::Highest);
        assert_eq!(choice.best.map(|c| c.username), Some("f".into()));
        assert!(!lossy_only(&h, &mixed) && !lossy_only(&h, &[]), "FLAC there, or nothing at all");
        assert_eq!(MinQuality::Any.at_least_lossless(), MinQuality::Lossless);
        assert_eq!(MinQuality::HiRes.at_least_lossless(), MinQuality::HiRes);
    }

    const TWELVE: &[(&str, u32)] = &[
        ("A", 200),
        ("B", 200),
        ("C", 200),
        ("D", 200),
        ("E", 200),
        ("F", 200),
        ("G", 200),
        ("H", 200),
        ("I", 200),
        ("J", 200),
        ("K", 200),
        ("L", 200),
    ];

    fn names(titles: &[&str]) -> Vec<String> {
        titles.iter().zip(1..).map(|(t, n)| format!("{n:02} - {t}.flac")).collect()
    }

    #[test]
    fn the_playlist_songs_alone_are_never_the_album() {
        let h = hunt(TWELVE);
        let two = names(&["A", "B"]);
        let mut whole = names(&TWELVE.iter().map(|(t, _)| *t).collect::<Vec<_>>());
        whole.push("13 - M (Demo).flac".into());
        let (two, whole): (Vec<&str>, Vec<&str>) =
            (two.iter().map(String::as_str).collect(), whole.iter().map(String::as_str).collect());
        let pair = folder("pair", "@@a\\Y", &two, HIRES);
        let mut extras = folder("whole", "@@b\\Y", &whole, CD);
        // Lengths unknown, as many peers report them.
        extras.files.iter_mut().for_each(|f| f.duration_secs = None);
        let choice = choose(&h, &expected(&h), std::slice::from_ref(&pair), &HashSet::new(), PreferredQuality::Highest);
        assert!(choice.best.is_none(), "two songs of twelve");
        assert_eq!(choice.options[0].matched, 2);
        let choice = choose(&h, &expected(&h), &[pair, extras], &HashSet::new(), PreferredQuality::Highest);
        assert_eq!(choice.best.map(|c| c.username).as_deref(), Some("whole"), "12 of 12 with an extra wins");
    }

    #[tokio::test]
    async fn a_copy_missing_tracks_never_finishes_the_hunt() {
        let app = AppState::default();
        let mut h = hunt(TWELVE);
        h.status = HuntStatus::Downloading;
        h.download_id = Some("j".into());
        h.attempts.push(HuntAttempt {
            username: "u".into(),
            folder: "f".into(),
            quality_label: None,
            job_id: "j".into(),
            outcome: AttemptOutcome::Running,
            reason: None,
            picked: false,
            started_at: now(),
            free: None,
            external: None,
        });
        app.hunts.lock().push(h);
        let mut three = crate::review::tests::checked_with(&["A", "B", "C"]);
        let release = expected(&app.hunts.get("h1").unwrap());
        crate::review::apply_faults(
            &mut three,
            &crate::review::Album { expected: &release, had: &[], whole: true },
            false,
        );
        app.downloads.insert_checked(job(JobStatus::Ready, &[FileStatus::Done], 10), Some(three));
        assert_eq!(release_of_job(&app, "j").map(|r| r.len()), Some(12));

        assert!(!checked(&app, "j").await, "not imported");
        let after = app.hunts.get("h1").unwrap();
        assert!(!matches!(after.status, HuntStatus::Review | HuntStatus::Done), "{:?}", after.status);
        assert_eq!(after.attempts[0].outcome, AttemptOutcome::Faulty);
        assert!(after.attempts[0].reason.as_deref().is_some_and(|r| r.starts_with("Missing 9 tracks")));
        assert!(app.downloads.get("j").is_none(), "the partial copy is thrown away");
    }

    #[test]
    fn without_flac_the_best_lossy_copies_wait_to_be_picked() {
        let h = hunt(ANIMALS);
        let opus = Quality::lossy(Codec::Opus, 256);
        let found = [
            folder("mp3-part", "@@a\\Animals", &WHOLE[..4], MP3),
            folder("opus", "@@b\\Animals", WHOLE, opus),
            folder("mp3", "@@c\\Animals", WHOLE, MP3),
        ];
        assert!(lossy_only(&h, &found));
        let choice = choose(&h, &expected(&h), &found, &HashSet::new(), PreferredQuality::Highest);
        assert!(choice.best.is_none(), "never started on its own");
        let options = lossy_options(&expected(&h), &found, &HashSet::new());
        let order: Vec<_> = options.iter().map(|o| o.candidate.username.as_str()).collect();
        // Whole first, then how good the bitrate is for the codec: Opus 256 beats MP3 320.
        assert_eq!(order, ["opus", "mp3", "mp3-part"]);
        assert_eq!(options[0].candidate.quality_label.as_deref(), Some("Opus 256"));
        assert_eq!(options[1].candidate.quality_label.as_deref(), Some("MP3 320"));
    }

    #[test]
    fn disc_folders_join_into_one_album() {
        let one = folder("moon", "@@a\\The Wall\\CD1", &["01 - In the Flesh.flac"], CD);
        let two = folder("moon", "@@a\\The Wall\\CD2", &["01 - Hey You.flac"], CD);
        let other = folder("sun", "@@b\\The Wall\\CD1", &["01 - In the Flesh.flac"], CD);
        let mut joined = join_discs(vec![one, two, other]);
        joined.sort_by(|a, b| a.username.cmp(&b.username));
        assert_eq!(joined.len(), 2);
        assert_eq!(joined[0].folder, "@@a\\The Wall");
        assert_eq!(joined[0].audio_files, 2);
        assert_eq!(joined[0].title, "The Wall");
        assert_eq!(joined[1].folder, "@@b\\The Wall\\CD1", "a lone disc folder stays as it is");
        let discs: Vec<_> = offered(&joined[0]).iter().map(|t| t.disc).collect();
        assert_eq!(discs, [Some(1), Some(2)]);
    }

    fn job(status: JobStatus, files: &[FileStatus], bytes: u64) -> DownloadJob {
        DownloadJob {
            id: "j".into(),
            username: "u".into(),
            folder: "f".into(),
            title: "t".into(),
            parent: None,
            created_at: 0,
            status,
            files: files
                .iter()
                .map(|s| delune_core::api::JobFile {
                    path: "p".into(),
                    name: "n".into(),
                    size: 10,
                    status: *s,
                    bytes: 0,
                    place_in_queue: None,
                    error: Some("peer went away".into()),
                })
                .collect(),
            bytes,
            total_bytes: 10,
            review: ReviewState::Waiting,
            requested_by: None,
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: Some("h1".into()),
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        }
    }

    #[test]
    fn a_copy_that_failed_part_way_is_finished_from_someone_with_the_same_quality() {
        // Dogs and Sheep didn't arrive; the CD-quality tracks that did stay.
        let missing = vec![
            ExpectedTrack { disc: 1, position: 2, title: "Dogs".into(), duration_secs: None },
            ExpectedTrack { disc: 1, position: 4, title: "Sheep".into(), duration_secs: None },
        ];
        let found = [
            folder("hires", "@@h\\Animals", WHOLE, HIRES),
            folder("tried", "@@t\\Animals", WHOLE, CD),
            folder("half", "@@x\\Animals", &WHOLE[..2], CD),
            folder("cd", "@@c\\Animals", WHOLE, CD),
        ];
        let tried: HashSet<(String, String)> = [("tried".to_owned(), "@@t\\Animals".to_owned())].into();
        let (from, files) = pick_fill(&missing, CD, &found, &tried).expect("someone has both at CD quality");
        assert_eq!(from.username, "cd", "never hi-res into a CD album, nor a copy without Sheep");
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["@@c\\Animals\\02 - Dogs.flac", "@@c\\Animals\\04 - Sheep.flac"], "only what's missing");
        assert!(pick_fill(&missing, MP3, &found, &tried).is_none());
    }

    /// A copy that fails part way keeps only its whole tracks, and once the hunt is
    /// stopped nothing it fetched is left: no partial files, no staging folders.
    #[tokio::test]
    async fn a_failed_then_stopped_hunt_leaves_nothing_behind() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let data_dir = std::env::temp_dir().join(format!("delune-hunt-sweep-{}", std::process::id()));
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let app = AppState { accounts, data_dir: data_dir.clone(), ..AppState::default() };
        let attempt = |job: &str| HuntAttempt {
            username: "u".into(),
            folder: "f".into(),
            quality_label: None,
            job_id: job.into(),
            outcome: AttemptOutcome::Running,
            reason: None,
            picked: false,
            started_at: now(),
            free: None,
            external: None,
        };
        let mut h = hunt(ANIMALS);
        h.requested_by = "sam".into();
        h.status = HuntStatus::Downloading;
        h.download_id = Some("j".into());
        h.attempts = vec![attempt("old"), attempt("lost"), attempt("j")];
        app.hunts.lock().push(h);
        let file = |name: &str, status| delune_core::api::JobFile {
            path: format!("f\\{name}"),
            name: name.into(),
            size: 10,
            status,
            bytes: 0,
            place_in_queue: None,
            error: None,
        };
        let stopped = |id: &str, files| DownloadJob { id: id.into(), files, ..job(JobStatus::Failed, &[], 0) };
        app.downloads.insert_checked(
            stopped("j", vec![file("01 - Pigs.flac", FileStatus::Done), file("02 - Dogs.flac", FileStatus::Failed)]),
            None,
        );
        app.downloads.insert_checked(stopped("old", vec![file("01 - Pigs.flac", FileStatus::Done)]), None);
        app.downloads.insert_checked(stopped("lost", vec![file("01 - Pigs.flac", FileStatus::Failed)]), None);
        for (job, names) in [
            ("j", &["01 - Pigs.flac", "02 - Dogs.flac.part"][..]),
            ("old", &["01 - Pigs.flac"]),
            ("lost", &["01 - Pigs.flac.part"]),
        ] {
            let staging = crate::downloads::staging_dir(&data_dir, job);
            std::fs::create_dir_all(&staging).unwrap();
            for name in names {
                std::fs::write(staging.join(name), "bytes").unwrap();
            }
        }
        let left = |job: &str| -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(crate::downloads::staging_dir(&data_dir, job))
                .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            names.sort();
            names
        };

        // Nothing whole came: that copy goes, staged files and all.
        give_up(&app, "h1", "lost", AttemptOutcome::Failed, "Gone.".into(), true).await;
        assert!(app.downloads.get("lost").is_none() && left("lost").is_empty());
        // Part of it came: only the whole tracks stay, and only this copy's.
        give_up(&app, "h1", "j", AttemptOutcome::Failed, "Gone.".into(), false).await;
        assert_eq!(left("j"), ["01 - Pigs.flac"], "no partial file");
        assert!(app.downloads.get("old").is_none() && left("old").is_empty(), "one unfinished copy per hunt");
        let partial = partial_of(&app, &app.hunts.get("h1").unwrap()).map(|j| j.id);
        assert_eq!(partial.as_deref(), Some("j"), "kept for the next copy to finish");

        let request = Request::builder()
            .method("DELETE")
            .uri("/api/v1/hunts/h1")
            .header("authorization", format!("Bearer {sams}"))
            .body(Body::empty())
            .unwrap();
        let response = crate::router(app.clone()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(app.downloads.get("j").is_none());
        let staged = std::fs::read_dir(data_dir.join("staging")).map_or(0, Iterator::count);
        assert_eq!(staged, 0, "a stopped hunt leaves nothing in staging");
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    /// Each step a hunt takes reaches clients: downloading, checking, then Review.
    #[tokio::test]
    async fn every_step_of_a_hunt_is_announced() {
        let app = AppState::default();
        let mut heard = app.changes.subscribe();
        let mut h = hunt(&[("A", 1)]);
        h.status = HuntStatus::Downloading;
        h.download_id = Some("j".into());
        app.hunts.lock().push(h);

        job_changed(&app, &job(JobStatus::Downloading, &[FileStatus::Transferring], 5));
        assert!(heard.try_recv().is_err(), "still downloading: nothing new");

        job_changed(&app, &job(JobStatus::Ready, &[FileStatus::Done], 10));
        assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Checking);
        assert_eq!(heard.try_recv().unwrap(), crate::events::Topic::Hunts);

        app.hunts.update("h1", |h| h.status = HuntStatus::Review);
        job_changed(&app, &job(JobStatus::Ready, &[FileStatus::Done], 10));
        assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Review, "a late Ready doesn't undo Review");
        assert!(heard.try_recv().is_err());

        job_changed(&app, &job(JobStatus::Imported, &[FileStatus::Done], 10));
        assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Done);
        assert_eq!(heard.try_recv().unwrap(), crate::events::Topic::Hunts);
    }

    #[test]
    fn one_failed_file_gives_up_on_the_copy_straight_away() {
        let mut progress = (0, Instant::now());
        let running = job(JobStatus::Downloading, &[FileStatus::Failed, FileStatus::Transferring], 5);
        assert_eq!(verdict(&running, &mut progress), Verdict::GiveUp(AttemptOutcome::Failed, "Peer went away".into()));
    }

    #[test]
    fn half_an_hour_without_progress_is_a_stall() {
        let queued = job(JobStatus::Queued, &[FileStatus::Queued], 0);
        let mut progress = (0, Instant::now());
        assert_eq!(verdict(&queued, &mut progress), Verdict::Wait);
        let mut long_ago = (0, Instant::now().checked_sub(STALL).unwrap());
        assert!(matches!(verdict(&queued, &mut long_ago), Verdict::GiveUp(AttemptOutcome::Stalled, _)));
        // Bytes arriving resets the clock.
        let mut moving = (0, Instant::now().checked_sub(STALL).unwrap());
        let arriving = job(JobStatus::Downloading, &[FileStatus::Transferring], 7);
        assert_eq!(verdict(&arriving, &mut moving), Verdict::Wait);
        assert_eq!(moving.0, 7);
    }

    #[test]
    fn failures_count_only_copies_delune_chose() {
        let mut h = hunt(ANIMALS);
        let attempt = |outcome, picked| HuntAttempt {
            username: "u".into(),
            folder: "f".into(),
            quality_label: None,
            job_id: "j".into(),
            outcome,
            reason: None,
            picked,
            started_at: now(),
            free: None,
            external: None,
        };
        h.attempts = vec![
            attempt(AttemptOutcome::Failed, false),
            attempt(AttemptOutcome::Faulty, true),
            attempt(AttemptOutcome::Stalled, false),
            attempt(AttemptOutcome::Running, false),
        ];
        assert_eq!(failures(&h), 2);
        assert_eq!(tried(&h).len(), 1, "the same person and folder count once; running ones don't count");
    }

    #[tokio::test]
    async fn hunts_are_private_and_need_the_right_to_download() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        let app = AppState { accounts, ..AppState::default() };
        let mut seeded = hunt(&[("Dogs", 1023)]);
        seeded.requested_by = "sam".into();
        seeded.status = HuntStatus::NeedsPick;
        app.hunts.lock().push(seeded);
        let router = crate::router(app.clone());
        let call = |method: &str, uri: &str, token: Option<&str>, body: &str| {
            let mut request = Request::builder().method(method).uri(uri).header("content-type", "application/json");
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            let request = request.body(Body::from(body.to_owned())).unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap() }
        };

        assert_eq!(call("GET", "/api/v1/hunts", None, "").await.status(), StatusCode::UNAUTHORIZED);
        for (token, count) in [(&sams, 1), (&anns, 0)] {
            let response = call("GET", "/api/v1/hunts", Some(token), "").await;
            let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
            assert_eq!(serde_json::from_slice::<Vec<Hunt>>(&body).unwrap().len(), count, "only your own");
        }
        for (method, uri, body) in [
            ("POST", "/api/v1/hunts/h1/pick", r#"{"candidate_id":"x"}"#),
            ("POST", "/api/v1/hunts/h1/retry", ""),
            ("DELETE", "/api/v1/hunts/h1", ""),
        ] {
            assert_eq!(call(method, uri, Some(&anns), body).await.status(), StatusCode::NOT_FOUND, "{uri}");
        }
        assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::NeedsPick, "untouched by a stranger");
        let empty = call(
            "POST",
            "/api/v1/hunts",
            Some(&sams),
            r#"{"artist":" ","album":"x","year":null,"cover":null,"deezer_id":null,"tracks":[],"min_quality":"any","playlist":null}"#,
        );
        assert_eq!(empty.await.status(), StatusCode::BAD_REQUEST);
    }

    /// A copy id left on a hunt from a download that's gone doesn't stop a pick: only a copy
    /// still on its way does.
    #[tokio::test]
    async fn a_pick_is_refused_only_while_a_copy_is_really_downloading() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let app = AppState { accounts, ..AppState::default() };
        let mut seeded = hunt(&[("Dogs", 1023)]);
        seeded.requested_by = "sam".into();
        seeded.status = HuntStatus::NeedsPick;
        seeded.download_id = Some("gone".into());
        app.hunts.lock().push(seeded);
        assert_eq!(running_download(&app, &app.hunts.get("h1").unwrap()), None);
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/hunts/h1/pick")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {sams}"))
            .body(Body::from(r#"{"candidate_id":"x"}"#))
            .unwrap();
        let response = crate::router(app.clone()).oneshot(request).await.unwrap();
        // Not 409 already-downloading: it got as far as looking for the copy picked.
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn albums_the_library_has_whole_are_skipped_and_counted() {
        use axum::body::Body;
        use axum::http::Request;
        use delune_core::api::{LibraryMatch, LibraryState, LibraryTrack};
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let credentials = delune_navidrome::Credentials { username: "x".into(), password: "x".into() };
        let navidrome = delune_navidrome::Client::new("http://navidrome.invalid", credentials).ok();
        let app = AppState { navidrome, accounts, ..AppState::default() };
        let track = |t: &&str| LibraryTrack { title: (*t).into(), track: None, disc: None, duration_secs: None };
        let has = |titles: &[&str]| LibraryMatch {
            state: if titles.is_empty() { LibraryState::NotInLibrary } else { LibraryState::InLibrary },
            album: None,
            artist: None,
            year: None,
            tracks: titles.iter().map(track).collect(),
            quality_label: None,
            quality: None,
            navidrome_link: None,
        };
        crate::library::remember(&app, "Burial", "Untrue", has(&["Archangel", "Near Dark"]));
        crate::library::remember(&app, "Burial", "Kindred", has(&["Kindred"]));
        crate::library::remember(&app, "Burial", "Rival Dealer", has(&[]));
        let request = |album: &str, tracks: &[&str], again: bool| {
            let tracks: Vec<HuntTrack> = (1..)
                .zip(tracks)
                .map(|(position, t)| HuntTrack { disc: 1, position, title: (*t).into(), duration_secs: None })
                .collect();
            serde_json::json!({ "artist": "Burial", "album": album, "tracks": tracks, "again": again })
        };
        let router = crate::router(app.clone());
        let call = |uri: &str, body: serde_json::Value| {
            let request = Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {sams}"))
                .body(Body::from(body.to_string()))
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
                (status, serde_json::from_slice::<serde_json::Value>(&body).unwrap())
            }
        };

        // Every album starts at once, the library looked at in the background. Room for them all.
        app.accounts.set_person_quota("sam", delune_core::api::Quota { albums_per_day: None, at_once: None });
        let settled = |id: String| {
            let app = app.clone();
            async move {
                for _ in 0..250 {
                    match app.hunts.get(&id).unwrap() {
                        hunt if !hunt.looking_up => return hunt,
                        _ => tokio::time::sleep(Duration::from_millis(20)).await,
                    }
                }
                panic!("never looked up");
            }
        };
        let id_of = |album: &str| app.hunts.snapshot().into_iter().find(|h| h.album == album).unwrap().id;
        let batch = serde_json::json!([
            request("Untrue", &["Archangel", "Near Dark"], false),
            request("Kindred", &["Kindred", "Loner", "Ashtray Wasp"], false),
            request("Rival Dealer", &["Rival Dealer"], false),
        ]);
        let (status, body) = call("/api/v1/hunts/batch", batch).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, serde_json::json!({ "started": 3, "already": 0, "in_library": 0 }));
        let done = |hunt: &Hunt| hunt.status == HuntStatus::Done && hunt.message.as_deref() == Some(prep::IN_LIBRARY);
        assert!(done(&settled(id_of("Untrue")).await), "had whole: done, saying why");
        assert!(!done(&settled(id_of("Kindred")).await), "part-had albums are got whole");
        assert!(!done(&settled(id_of("Rival Dealer")).await));
        let (status, body) = call("/api/v1/hunts", request("Untrue", &["Archangel", "Near Dark"], false)).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("in-library")), "one album asks");
        let (status, body) = call("/api/v1/hunts", request("Untrue", &["Archangel", "Near Dark"], true)).await;
        assert_eq!(status, StatusCode::CREATED);
        assert!(!done(&settled(body["id"].as_str().unwrap().to_owned()).await), "unless asked to get it again");

        // What the library has, at what quality, against the quality asked for.
        let at = |title: &str, quality: delune_core::Quality| LibraryMatch {
            quality_label: Some(quality.to_string()),
            quality: Some(quality),
            ..has(&[title])
        };
        let flac = delune_core::Quality::lossless(delune_core::Codec::Flac, 16, 44_100);
        let mp3 = delune_core::Quality::lossy(delune_core::Codec::Mp3, 320);
        crate::library::remember(&app, "Burial", "Street Halo", at("Street Halo", mp3));
        crate::library::remember(&app, "Burial", "Antidawn", at("Antidawn", flac));
        crate::library::remember(&app, "Burial", "Tunes", at("Tunes", flac));
        let wanting = |album: &str, min: &str| {
            let mut body = request(album, &[album], false);
            body["min_quality"] = min.into();
            body
        };
        for (album, min, had) in
            [("Street Halo", "lossless", false), ("Antidawn", "hi-res", false), ("Tunes", "lossless", true)]
        {
            let (status, _) = call("/api/v1/hunts", wanting(album, min)).await;
            let expected = if had { StatusCode::CONFLICT } else { StatusCode::CREATED };
            assert_eq!(status, expected, "{album} at {min}");
        }
    }

    /// A stand-in for the Internet Archive with one netlabel album, which says "slow
    /// down" to the first search. Counts searches and keeps the User-Agent last seen.
    async fn fake_archive() -> (String, Arc<std::sync::atomic::AtomicUsize>, Arc<Mutex<String>>) {
        use axum::routing::get;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let searches = Arc::new(AtomicUsize::new(0));
        let agent = Arc::new(Mutex::new(String::new()));
        let (counted, seen) = (searches.clone(), agent.clone());
        let router = axum::Router::new()
            .route(
                "/advancedsearch.php",
                get(move |headers: axum::http::HeaderMap| {
                    let (counted, seen) = (counted.clone(), seen.clone());
                    async move {
                        let ua = headers.get("user-agent").and_then(|v| v.to_str().ok()).unwrap_or_default();
                        *seen.lock().unwrap() = ua.to_owned();
                        if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                            return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")], "slow down")
                                .into_response();
                        }
                        Json(serde_json::json!({"response": {"docs": [
                            {"identifier": "other", "title": "Seaboard", "creator": "Someone Else"},
                            {"identifier": "kt001", "title": "Kite Theory - Seaboard", "creator": ["Kite Theory"]},
                        ]}}))
                        .into_response()
                    }
                }),
            )
            .route(
                "/metadata/kt001",
                get(|| async {
                    Json(serde_json::json!({"files": [
                        {"name": "01 Tide.flac", "format": "Flac", "title": "Tide", "track": "1", "length": "201.2"},
                        {"name": "02 Hymn.flac", "format": "Flac", "title": "Hymn", "track": "2", "length": "185"},
                        {"name": "01 Tide.mp3", "format": "VBR MP3"},
                    ]}))
                }),
            )
            .route("/download/kt001/{file}", get(|| async { "fLaC not really" }));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (base, searches, agent)
    }

    fn seaboard(by: &str) -> Hunt {
        Hunt {
            artist: "Kite Theory".into(),
            album: "Seaboard".into(),
            requested_by: by.into(),
            status: HuntStatus::Watching,
            ..hunt(&[("Tide", 201), ("Hymn", 185)])
        }
    }

    /// A free FLAC is offered once, with one notification, never fetched on its own,
    /// and only got or declined by whoever asked for the album or an admin.
    #[tokio::test]
    #[allow(clippy::too_many_lines, reason = "one story: offer, refuse strangers, get, decline")]
    async fn free_flac_is_offered_once_and_only_got_by_who_asked() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let (base, searches, agent) = fake_archive().await;
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        let (vals, _) = accounts.signed_in("val", false);
        let (boss, _) = accounts.signed_in("boss", true);
        accounts.set_person_permissions(
            "val",
            delune_core::api::Permissions {
                search: true,
                download: true,
                skip_approval: false,
                request: true,
                approve: true,
                delete: false,
                people: false,
                settings: false,
                soulseek: false,
                manage: false,
            },
        );
        let data_dir = std::env::temp_dir().join(format!("delune-free-flac-{}", std::process::id()));
        let app = AppState {
            accounts,
            free: Arc::new(crate::free_flac::FreeSources::with_archive(&base)),
            // Nowhere: Bandcamp is never reached in this test.
            bandcamp: Arc::new(crate::bandcamp::Bandcamp::with_client(
                None,
                delune_bandcamp::Client::new("http://127.0.0.1:9"),
            )),
            data_dir: data_dir.clone(),
            ..AppState::default()
        };
        app.hunts.lock().push(seaboard("sam"));

        look_for_free(&app, "h1").await;
        let offered = app.hunts.get("h1").unwrap();
        let offer = offered.free_offer.clone().expect("offered");
        assert_eq!(offer.source, FreeSource::InternetArchive);
        assert_eq!(offer.url, format!("{base}/details/kt001"));
        assert_eq!(offered.status, HuntStatus::Watching, "offered, not fetched");
        assert!(offered.download_id.is_none() && app.downloads.list().is_empty(), "nothing downloads on its own");
        assert!(searches.load(std::sync::atomic::Ordering::SeqCst) >= 2, "a 429 is waited out and tried again");
        assert!(agent.lock().unwrap().starts_with("delune/"), "says who it is");
        app.free.looked.lock().unwrap().clear();
        look_for_free(&app, "h1").await;
        let inbox = app.notifications.inbox("sam").items;
        assert_eq!(inbox.len(), 1, "one notification");
        assert_eq!(inbox[0].kind, NotificationKind::FreeFlac);
        assert_eq!(inbox[0].title, "Seaboard");
        assert_eq!(inbox[0].detail.as_deref(), Some("Free FLAC on Internet Archive"));
        assert_eq!(inbox[0].hunt.as_deref(), Some("h1"));

        let router = crate::router(app.clone());
        let call = |method: &str, token: &str| {
            let request = Request::builder()
                .method(method)
                .uri("/api/v1/hunts/h1/free")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap().status() }
        };
        for method in ["POST", "DELETE"] {
            assert_eq!(call(method, &anns).await, StatusCode::NOT_FOUND, "a stranger can't see it");
            assert_eq!(call(method, &vals).await, StatusCode::FORBIDDEN, "seeing it isn't asking for it");
        }
        assert!(app.hunts.get("h1").unwrap().free_offer.is_some(), "untouched");

        assert_eq!(call("POST", &sams).await, StatusCode::OK);
        let getting = app.hunts.get("h1").unwrap();
        assert_eq!(getting.status, HuntStatus::Downloading);
        assert!(getting.free_offer.is_none());
        assert_eq!(getting.attempts.last().unwrap().free, Some(FreeSource::InternetArchive));
        let job = getting.download_id.clone().unwrap();
        assert_eq!(app.downloads.get(&job).unwrap().hunt_id.as_deref(), Some("h1"));
        assert_eq!(call("POST", &sams).await, StatusCode::CONFLICT, "already getting it");
        let mut status = HuntStatus::Downloading;
        for _ in 0..100 {
            status = app.hunts.get("h1").unwrap().status;
            if status == HuntStatus::Review {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(status, HuntStatus::Review, "through the album check to Review");
        let staging = crate::downloads::staging_dir(&data_dir, &job);
        assert!(staging.join("01 Tide.flac").exists() && staging.join("02 Hymn.flac").exists());
        assert!(!staging.join("01 Tide.mp3").exists(), "lossless only");
        assert_ne!(app.downloads.get(&job).unwrap().status, JobStatus::Imported, "never imported on its own");

        // Not now, by an admin: that source isn't offered for this album again.
        let mut other = seaboard("sam");
        other.id = "h2".into();
        other.free_offer = Some(offer);
        app.hunts.lock().push(other);
        let decline = |token: &str| {
            let request = Request::builder()
                .method("DELETE")
                .uri("/api/v1/hunts/h2/free")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap().status() }
        };
        assert_eq!(decline(&boss).await, StatusCode::OK);
        let declined = app.hunts.get("h2").unwrap();
        assert!(declined.free_offer.is_none());
        assert_eq!(declined.free_declined, vec![FreeSource::InternetArchive]);
        assert_eq!(declined.status, HuntStatus::Watching, "still watching Soulseek");
        let tracks = expected(&declined);
        let album = crate::free_flac::FreeAlbum { artist: &declined.artist, title: &declined.album, tracks: &tracks };
        assert!(crate::free_flac::look(&app, album, &declined.free_declined).await.is_none(), "not offered again");
        assert_eq!(decline(&boss).await, StatusCode::CONFLICT, "nothing left on offer");
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    /// A free source's copy goes to Review even when clean: never imported on its own.
    #[tokio::test]
    async fn a_free_copy_always_waits_in_review() {
        let app = AppState::default();
        let mut h = hunt(&[("A", 200), ("B", 200)]);
        h.status = HuntStatus::Downloading;
        h.download_id = Some("j".into());
        h.attempts.push(HuntAttempt {
            username: "Internet Archive".into(),
            folder: "kt001".into(),
            quality_label: Some("FLAC".into()),
            job_id: "j".into(),
            outcome: AttemptOutcome::Running,
            reason: None,
            picked: true,
            started_at: now(),
            free: Some(FreeSource::InternetArchive),
            external: None,
        });
        app.hunts.lock().push(h);
        app.downloads.insert_checked(
            job(JobStatus::Ready, &[FileStatus::Done], 10),
            Some(crate::review::tests::checked_with(&["A", "B"])),
        );
        assert!(!checked(&app, "j").await, "not imported automatically");
        assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Review);
    }

    /// A free fetch that fails puts the hunt back to watching Soulseek.
    #[test]
    fn a_failed_free_fetch_goes_back_to_watching() {
        let app = AppState::default();
        let mut h = hunt(&[("A", 200)]);
        h.status = HuntStatus::Downloading;
        h.download_id = Some("j".into());
        h.attempts.push(HuntAttempt {
            username: "Internet Archive".into(),
            folder: "kt001".into(),
            quality_label: None,
            job_id: "j".into(),
            outcome: AttemptOutcome::Running,
            reason: None,
            picked: true,
            started_at: now(),
            free: Some(FreeSource::InternetArchive),
            external: None,
        });
        app.hunts.lock().push(h);
        let mut failed = job(JobStatus::Failed, &[], 0);
        failed.error = Some("The download was cut off.".into());
        job_changed(&app, &failed);
        let after = app.hunts.get("h1").unwrap();
        assert_eq!(after.status, HuntStatus::Watching);
        assert!(after.download_id.is_none());
        assert_eq!(after.attempts[0].outcome, AttemptOutcome::Failed);
    }

    fn an_option() -> HuntOption {
        HuntOption {
            candidate: folder("u", "Music\\Pink Floyd - Animals", &["Dogs.flac"], CD),
            matched: 1,
            expected: 5,
            problems: vec!["4 tracks missing".into()],
        }
    }

    /// The outside downloader's fetch fails: the copies that were on offer are back, the
    /// hunt waits on a pick again, and "Not found with" is a line, not its status.
    #[test]
    fn a_failed_fallback_fetch_puts_the_picks_back() {
        let app = AppState::default();
        let mut h = hunt(&[("A", 200)]);
        h.status = HuntStatus::Downloading;
        h.download_id = Some("j".into());
        h.kept_options = vec![an_option()];
        h.attempts.push(external_attempt("tool", "j".into(), AttemptOutcome::Running, None));
        app.hunts.lock().push(h.clone());
        job_changed(&app, &job(JobStatus::Failed, &[], 0));
        let after = app.hunts.get("h1").unwrap();
        assert_eq!(after.status, HuntStatus::NeedsPick);
        assert_eq!(after.options, vec![an_option()], "nothing on offer was lost");
        assert!(after.kept_options.is_empty() && after.download_id.is_none());
        assert_eq!(after.message.as_deref(), Some("Not found with tool"));
        assert_eq!(after.attempts[0].outcome, AttemptOutcome::Failed);

        // When the downloader said why, that's the line.
        app.hunts.lock().clear();
        app.hunts.lock().push(h.clone());
        let mut said = job(JobStatus::Failed, &[], 0);
        said.error = Some("tool stopped (exit 1). Last line: No match for this album".into());
        job_changed(&app, &said);
        assert_eq!(app.hunts.get("h1").unwrap().message.as_deref(), Some("tool: No match for this album"));

        // With nothing on offer before, it goes back to waiting for Soulseek.
        app.hunts.lock().clear();
        app.hunts.lock().push(Hunt { kept_options: Vec::new(), ..h });
        job_changed(&app, &job(JobStatus::Failed, &[], 0));
        assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Watching);
    }

    /// Fetch with the downloader: only for people with the settings permission, only once a
    /// downloader is ready, once per hunt, and the picks on offer are kept aside.
    #[tokio::test]
    async fn fetching_with_the_downloader_by_hand() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (adas, _) = accounts.signed_in("ada", true);
        let db = Arc::new(crate::store::Database::in_memory());
        let endpoints = crate::explore::Endpoints {
            deezer: "http://deezer.invalid".into(),
            listenbrainz: "http://listenbrainz.invalid".into(),
            listenbrainz_labs: "http://listenbrainz.invalid".into(),
            musicbrainz: "http://musicbrainz.invalid".into(),
        };
        let explore = Arc::new(crate::explore::Explore::with(&db, endpoints, None));
        let app = AppState { accounts, db, explore, ..AppState::default() };
        let mut seeded = hunt(&[("Dogs", 1023)]);
        seeded.requested_by = "sam".into();
        seeded.status = HuntStatus::NeedsPick;
        seeded.options = vec![an_option()];
        seeded.deezer_id = Some(7);
        app.hunts.lock().push(seeded);
        let router = crate::router(app.clone());
        let call = |method: &str, uri: &str, token: &str, body: &str| {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_owned()))
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
                (status, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null))
            }
        };
        let fetch = "/api/v1/hunts/h1/external";

        let (status, _) = call("POST", fetch, &sams, "").await;
        assert_eq!(status, StatusCode::FORBIDDEN, "needs the settings permission");
        assert_eq!(call("GET", "/api/v1/session", &sams, "").await.1["external"], Value::Null);
        let (status, body) = call("POST", fetch, &adas, "").await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("no-command")));
        assert_eq!(app.hunts.get("h1").unwrap().options.len(), 1, "a refusal changes nothing");

        let downloader = r#"{"enabled":true,"mode":"command","program":"sh","arguments":["-c","exit 1","{url}","{output}"],"name":"tool"}"#;
        assert_eq!(call("PUT", "/api/v1/external", &adas, downloader).await.0, StatusCode::OK);
        let (_, me) = call("GET", "/api/v1/session", &adas, "").await;
        assert_eq!(me["external"], serde_json::json!({ "name": "tool", "ready": true }));

        let (status, body) = call("POST", fetch, &adas, "").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let started: Hunt = serde_json::from_value(body).unwrap();
        assert_eq!(started.status, HuntStatus::Downloading);
        assert!(started.options.is_empty() && started.kept_options.len() == 1, "kept aside, not thrown away");
        assert!(started.fallback_tried);
        let (status, body) = call("POST", fetch, &adas, "").await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("busy")), "one fetch at a time");

        // The program leaves nothing: once its job fails, the picks are back.
        let id = started.download_id.clone().expect("a job");
        let deadline = Instant::now() + Duration::from_secs(20);
        let failed = loop {
            let job = app.downloads.get(&id).expect("the job");
            if job.status == JobStatus::Failed || Instant::now() > deadline {
                break job;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        job_changed(&app, &failed);
        let after = app.hunts.get("h1").unwrap();
        assert_eq!(after.status, HuntStatus::NeedsPick);
        assert_eq!(after.options.len(), 1);
        // How it ended, not a made-up "Not found".
        assert_eq!(after.message.as_deref(), Some("tool stopped (exit 1)."));

        // It missed: it may be tried again by hand, still only with the settings permission.
        assert_eq!(call("POST", fetch, &sams, "").await.0, StatusCode::FORBIDDEN);
        let (status, body) = call("POST", fetch, &adas, "").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "downloading");
    }

    /// A new hunt `via: external` needs the settings permission and a downloader.
    #[tokio::test]
    async fn a_new_hunt_via_the_downloader_needs_the_settings_permission() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (adas, _) = accounts.signed_in("ada", true);
        let app = AppState { accounts, ..AppState::default() };
        let router = crate::router(app.clone());
        let body = r#"{"artist":"Pink Floyd","album":"Animals","via":"external"}"#;
        for (token, status) in [(&sams, StatusCode::FORBIDDEN), (&adas, StatusCode::CONFLICT)] {
            let request = Request::builder()
                .method("POST")
                .uri("/api/v1/hunts")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body))
                .unwrap();
            assert_eq!(router.clone().oneshot(request).await.unwrap().status(), status);
        }
        assert!(app.hunts.snapshot().is_empty(), "nothing started");
    }
}
