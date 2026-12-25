//! Explore: album suggestions for each person, built from what they play.
//!
//! A build takes the person's most played albums in Navidrome as seeds, asks
//! ListenBrainz and Deezer for artists like the seeds' artists, keeps the artists
//! both agree on (or one is very sure of), and scores their studio albums the person
//! doesn't have. Picks are never in the library, being hunted, requested, on the
//! wishlist, or dismissed. The arithmetic is in [`rank`]; the outside services in
//! [`sources`].
//!
//! Builds run in the background: nightly for everyone whose plays delune can see,
//! spread over the small hours, and when someone asks (at most every ten minutes).
//! Results are saved under the `explore` key, and each change is published on the
//! `explore` topic so clients refresh.
//!
//! Plays: Subsonic only gives the signed-in user their own play counts, and delune
//! keeps no one's password. The Navidrome account in delune's config reads its own;
//! everyone else's are read with the Navidrome API key delune makes them when they
//! sign in (see [`crate::navidrome_keys`]).
//!
//! Library: when someone's plays can't be seen (a Navidrome too old for keys, a key
//! that couldn't be made) or are too few, the seeds are the library's starred, best
//! rated and newest albums instead, by delune's own Navidrome account, and the
//! Explore says `from_library`. Someone signed in from before keys, or whose key was
//! revoked, sees `needs-sign-in` along with those picks. Only an empty library
//! leaves Explore empty.

pub mod rank;
pub mod shelves;
pub mod sources;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, Explore as ExploreView, ExploreReason, ExploreRow, ExploreRowKind, ExploreStatus, HuntRequest,
    HuntStatus, MinQuality, NewRequest, Pick, PickDetail, PickGot, PickSong, PickState, RequestStatus, Seed,
    SeedUpdate,
};
use serde::{Deserialize, Serialize};

use self::rank::{Owned, Penalties, PlayedAlbum, Scored, SeedAlbum, album_key, artist_key};
pub use self::sources::{Endpoints, NavidromeAccount, NavidromePlays, PlaySource};
use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

/// Someone may ask for a rebuild this often.
pub const REFRESH_EVERY: Duration = Duration::from_secs(10 * 60);
/// Seed artists asked about per build.
const SEED_ARTISTS: usize = 15;
/// Candidate artists whose albums are looked at, best first.
const CANDIDATE_ARTISTS: usize = 50;
/// Seed artists whose other albums are looked at.
const MORE_FROM_ARTISTS: usize = 10;
/// Fewer tracks than this is an EP, whatever Deezer calls it.
const MIN_TRACKS: u32 = 5;
/// Library albums listed at most, a page of 500 at a time.
const LIBRARY_PAGES: u32 = 400;
/// Albums of each library list (starred, best rated, newest) looked at for seeds.
const LIBRARY_SEEDS: u32 = 100;
/// An Explore is built again after this, when someone looks, so it changes through the day.
const STALE_AFTER: u64 = 4 * 60 * 60;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A pick someone dismissed, and what it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Dismissal {
    id: String,
    /// The pick's artist key.
    artist: String,
    /// Seed keys it came from.
    seeds: Vec<String>,
    at: u64,
}

/// One person's Explore as saved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    /// `None` until the first build finishes.
    #[serde(default)]
    status: Option<ExploreStatus>,
    #[serde(default)]
    generated_at: u64,
    #[serde(default)]
    hero: Option<Pick>,
    #[serde(default)]
    rows: Vec<ExploreRow>,
    #[serde(default)]
    seeds: Vec<Seed>,
    /// Seed keys behind each pick, by pick id.
    #[serde(default)]
    behind: HashMap<String, Vec<String>>,
    #[serde(default)]
    dismissed: Vec<Dismissal>,
    #[serde(default)]
    left_out: BTreeSet<String>,
    /// Built from the library, not plays.
    #[serde(default)]
    from_library: bool,
    /// Whether delune could see this person's plays at that build.
    #[serde(default)]
    served: bool,
    /// Their plays couldn't be read at that build.
    #[serde(default)]
    unreadable: bool,
    /// Their most played library albums at that build, for Rediscover, and for Friends
    /// and Popular when they share their listening. Never shown to anyone else otherwise.
    #[serde(default)]
    played: Vec<PlayedAlbum>,
}

impl Saved {
    fn picks(&self) -> impl Iterator<Item = &Pick> {
        self.hero.iter().chain(self.rows.iter().flat_map(|r| r.picks.iter()))
    }

    fn pick(&self, id: &str) -> Option<&Pick> {
        self.picks().find(|p| p.id == id)
    }

    fn penalties(&self) -> Penalties {
        let mut penalties = Penalties::default();
        for d in &self.dismissed {
            *penalties.artists.entry(d.artist.clone()).or_default() += 1;
            for seed in &d.seeds {
                *penalties.seeds.entry(seed.clone()).or_default() += 1;
            }
        }
        penalties
    }

    /// Take a pick out of what's shown. A dismissed hero's place goes to the first
    /// pick of the first row.
    fn remove(&mut self, id: &str) {
        for row in &mut self.rows {
            row.picks.retain(|p| p.id != id);
        }
        if self.hero.as_ref().is_some_and(|h| h.id == id) {
            self.hero = None;
            if let Some(row) = self.rows.iter_mut().find(|r| r.kind == ExploreRowKind::Because && !r.picks.is_empty()) {
                self.hero = Some(row.picks.remove(0));
            }
        }
        self.rows.retain(|r| !r.picks.is_empty());
    }
}

/// Everyone's Explore, and the builds going.
pub struct Explore {
    store: Option<Arc<Database>>,
    saved: Mutex<HashMap<String, Saved>>,
    /// People with a build going, and whether another is wanted after it.
    building: Mutex<HashMap<String, bool>>,
    refreshed: Mutex<HashMap<String, Instant>>,
    pub(crate) services: sources::Services,
    plays: Option<Arc<dyn PlaySource>>,
    pub(crate) shelves: shelves::Shelves,
}

impl std::fmt::Debug for Explore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Explore").field("plays", &self.plays).field("services", &self.services).finish_non_exhaustive()
    }
}

impl Default for Explore {
    fn default() -> Self {
        Self::new(None, Endpoints::default(), None)
    }
}

impl Explore {
    fn new(store: Option<Arc<Database>>, endpoints: Endpoints, plays: Option<Arc<dyn PlaySource>>) -> Self {
        let saved = store.as_ref().and_then(|db| db.load("explore")).unwrap_or_default();
        Self {
            shelves: shelves::Shelves::open(store.clone()),
            store,
            saved: Mutex::new(saved),
            building: Mutex::default(),
            refreshed: Mutex::default(),
            services: sources::Services::new(endpoints),
            plays,
        }
    }

    /// Saved Explores from `db`, with plays from `plays` when there is a source.
    #[must_use]
    pub fn open(db: &Arc<Database>, plays: Option<Arc<dyn PlaySource>>) -> Self {
        Self::new(Some(db.clone()), Endpoints::default(), plays)
    }

    /// Talking to stand-ins for the outside services, for tests.
    #[cfg(test)]
    pub(crate) fn with(db: &Arc<Database>, endpoints: Endpoints, plays: Option<Arc<dyn PlaySource>>) -> Self {
        let explore = Self::new(Some(db.clone()), endpoints, plays);
        // Shelves ask outside services by themselves; tests of the picks count those calls.
        explore.shelves.set_on(false);
        explore
    }

    fn serves(&self, username: &str) -> bool {
        self.plays.as_ref().is_some_and(|p| p.serves(username))
    }

    /// Why `username`'s Explore is built from the library.
    fn reason(&self, username: &str, saved: &Saved) -> ExploreReason {
        match &self.plays {
            None => ExploreReason::NoNavidrome,
            Some(_) if saved.unreadable && self.serves(username) => ExploreReason::PlaysUnreadable,
            Some(plays) => plays.reason(username),
        }
    }

    /// Whether `username` signing in again would let delune see their plays.
    fn sign_in_helps(&self, username: &str) -> bool {
        self.plays.as_ref().is_some_and(|p| p.sign_in_helps(username))
    }

    /// Everyone with a saved Explore.
    pub(crate) fn people(&self) -> Vec<String> {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner).keys().cloned().collect()
    }

    /// The artists `username` plays most, most played first: the artists of their seeds,
    /// when those come from plays (not from the library).
    pub(crate) fn played_artists(&self, username: &str) -> Vec<String> {
        let saved = self.get(username);
        if saved.from_library {
            return Vec::new();
        }
        let mut plays: Vec<(String, u32)> = Vec::new();
        for seed in &saved.seeds {
            match plays.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(&seed.artist)) {
                Some((_, n)) => *n += seed.plays,
                None => plays.push((seed.artist.clone(), seed.plays)),
            }
        }
        plays.sort_by_key(|a| std::cmp::Reverse(a.1));
        plays.into_iter().map(|(a, _)| a).filter(|a| !a.trim().is_empty()).collect()
    }

    fn get(&self, username: &str) -> Saved {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner).get(username).cloned().unwrap_or_default()
    }

    /// Change one person's saved Explore and save everyone's.
    fn change<R>(&self, username: &str, change: impl FnOnce(&mut Saved) -> R) -> R {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let result = change(saved.entry(username.to_owned()).or_default());
        if let Some(db) = &self.store {
            db.save("explore", &*saved);
        }
        result
    }

    /// Whether `username`'s picks may be built again now, counting this as a time.
    fn may_refresh(&self, username: &str) -> bool {
        let mut refreshed = self.refreshed.lock().unwrap_or_else(PoisonError::into_inner);
        if refreshed.get(username).is_some_and(|at| at.elapsed() < REFRESH_EVERY) {
            return false;
        }
        refreshed.insert(username.to_owned(), Instant::now());
        true
    }

    fn is_building(&self, username: &str) -> bool {
        self.building.lock().unwrap_or_else(PoisonError::into_inner).contains_key(username)
    }

    #[cfg(test)]
    pub(crate) fn is_building_for_tests(&self, username: &str) -> bool {
        self.is_building(username)
    }
}

/// Build `username`'s Explore in the background; if one is going, build again
/// after it.
pub fn rebuild(app: &AppState, username: &str) {
    {
        let mut building = app.explore.building.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(again) = building.get_mut(username) {
            *again = true;
            return;
        }
        building.insert(username.to_owned(), false);
    }
    changed(app);
    let (app, username) = (app.clone(), username.to_owned());
    tokio::spawn(async move {
        loop {
            build(&app, &username).await;
            let mut building = app.explore.building.lock().unwrap_or_else(PoisonError::into_inner);
            if building.get(&username).copied().unwrap_or(false) {
                building.insert(username.clone(), false);
                continue;
            }
            building.remove(&username);
            break;
        }
        changed(&app);
        // The shelves follow the picks: their seeds and plays changed.
        shelves::rebuild(&app, &username, false);
    });
}

pub(crate) fn changed(app: &AppState) {
    crate::events::changed(app, crate::events::Topic::Explore);
}

/// Rebuild everyone's nightly, each at their own time between 1 and 5 in the
/// morning, and forget week-old lookups. Call once at startup.
pub fn start(app: &AppState) {
    let Some(source) = app.explore.plays.clone() else { return };
    let app = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(10 * 60));
        loop {
            every.tick().await;
            let local = jiff::ZonedDateTime::now();
            let minute = u32::try_from(local.hour()).unwrap_or(0) * 60 + u32::try_from(local.minute()).unwrap_or(0);
            if minute >= 6 * 60 {
                continue;
            }
            for person in source.people() {
                let due = now().saturating_sub(app.explore.get(&person).generated_at) > 12 * 60 * 60;
                if due && minute >= night_slot(&person) {
                    rebuild(&app, &person);
                }
            }
            app.db.forget_lookups(None, sources::KEEP_FOR);
        }
    });
}

/// When in the night someone's rebuild is due, in minutes after midnight: between
/// 1:00 and 5:00, the same each night, different for different people.
fn night_slot(username: &str) -> u32 {
    let hash = username.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    60 + hash % 240
}

// ---------------------------------------------------------------------------------
// Building

async fn build(app: &AppState, username: &str) {
    let served = app.explore.serves(username);
    let mut unreadable = false;
    let played = match app.explore.plays.clone() {
        Some(source) if served => match source.albums_for(username).await {
            Ok(played) => played,
            Err(error) => {
                tracing::warn!(%error, "couldn't read plays for Explore");
                let before = app.explore.get(username);
                if before.status.is_some() && !before.from_library {
                    return; // Keep the picks from plays until they can be read again.
                }
                unreadable = true;
                None
            }
        },
        _ => None,
    };
    let played = with_listenbrainz(app, username, played).await;
    let snapshot = played.as_deref().map(shelves::snapshot).unwrap_or_default();
    app.explore.change(username, |s| s.played = snapshot);
    let saved = app.explore.get(username);
    let left_out: HashSet<String> = saved.left_out.iter().cloned().collect();
    let penalties = saved.penalties();
    let active = |seeds: &[SeedAlbum]| seeds.iter().filter(|s| !s.left_out).count();
    // Plays when there are enough of them; else the library.
    let from_plays =
        played.map(|p| rank::seeds(&p, now(), &left_out, &penalties)).filter(|s| active(s) >= rank::MIN_SEEDS);
    let from_library = from_plays.is_none();
    let seeds = if let Some(seeds) = from_plays {
        seeds
    } else {
        let Some(albums) = library(app).await else {
            tracing::warn!("couldn't list the library for Explore");
            return;
        };
        rank::library_seeds(&albums, &left_out, &penalties)
    };
    let seed_views: Vec<Seed> = seeds.iter().map(seed_view).collect();
    let basis = Basis { from_library, served, unreadable };
    if active(&seeds) == 0 {
        finish(app, username, basis, seed_views, Vec::new(), &HashMap::new(), &seeds);
        return;
    }
    let Some(owned) = owned(app, username, &saved).await else {
        tracing::warn!("couldn't list the library for Explore");
        return;
    };
    let scored = score(app, &seeds, &penalties, &owned).await;
    let chosen = rank::choose(scored, rank::PICKS + 10, rank::MORE_FROM);
    // Deezer's own facts: an "album" with a handful of tracks is an EP.
    let mut kept = Vec::new();
    let mut facts = HashMap::new();
    for pick in chosen {
        if kept.len() >= rank::PICKS {
            break;
        }
        match sources::deezer_album(app, pick.album.deezer_id).await {
            Ok(Some(f)) => {
                let album = f.record_type.as_deref().is_none_or(|t| t.eq_ignore_ascii_case("album"));
                if !album || f.tracks.is_some_and(|n| n < MIN_TRACKS) {
                    continue;
                }
                facts.insert(pick.album.deezer_id, f);
                kept.push(pick);
            }
            Ok(None) => {}
            Err(_) => kept.push(pick),
        }
    }
    finish(app, username, basis, seed_views, kept, &facts, &seeds);
}

/// `played` with `username`'s ListenBrainz listens added, when they linked an account:
/// plays from players that scrobble there and not through Navidrome. An album both
/// know counts its higher number of plays once.
async fn with_listenbrainz(
    app: &AppState,
    username: &str,
    played: Option<Vec<PlayedAlbum>>,
) -> Option<Vec<PlayedAlbum>> {
    let Some(account) = crate::listenbrainz::linked(app, username) else { return played };
    let Ok(listened) = app.explore.services.listenbrainz_albums(&account, now()).await else {
        tracing::info!("couldn't read ListenBrainz listens for Explore");
        return played;
    };
    if listened.is_empty() {
        return played;
    }
    let mut out = played.unwrap_or_default();
    let key = |a: &PlayedAlbum| (crate::artwork::normalize(&a.artist), crate::artwork::normalize(&a.album));
    for album in listened {
        let wanted = key(&album);
        match out.iter_mut().find(|o| key(o) == wanted) {
            Some(known) => known.plays = known.plays.max(album.plays),
            None => out.push(album),
        }
    }
    Some(out)
}

/// What a build went on.
#[derive(Debug, Clone, Copy)]
struct Basis {
    from_library: bool,
    served: bool,
    unreadable: bool,
}

/// The library's starred, best rated and newest albums, in that order, as delune's
/// Navidrome account sees them. Empty without Navidrome; `None` when it couldn't
/// be asked.
async fn library(app: &AppState) -> Option<Vec<PlayedAlbum>> {
    let mut out: Vec<PlayedAlbum> = Vec::new();
    let Some(navidrome) = &app.navidrome else { return Some(out) };
    for kind in ["starred", "highest", "newest"] {
        for a in navidrome.album_list(kind, 0, LIBRARY_SEEDS).await.ok()? {
            if out.iter().any(|o| o.key == a.id) {
                continue;
            }
            out.push(PlayedAlbum {
                artist: a.artist.clone().unwrap_or_default(),
                artist_id: a.artist_id.clone(),
                album: a.name.clone(),
                plays: 0,
                last_played: None,
                starred: a.starred.is_some(),
                rating: a.user_rating.unwrap_or(0),
                cover: a.cover_art.clone(),
                key: a.id,
            });
        }
    }
    Some(out)
}

/// Albums by artists like the seeds', and more by the seed artists, scored.
async fn score(app: &AppState, seeds: &[SeedAlbum], penalties: &Penalties, owned: &Owned) -> Vec<Scored> {
    let artists = rank::seed_artists(seeds);
    let seed_keys: HashSet<String> = artists.iter().map(|a| a.key.clone()).collect();
    let mut candidates = std::collections::BTreeMap::new();
    for artist in artists.iter().take(SEED_ARTISTS) {
        if let Some(mbid) = artist_mbid(app, artist).await
            && let Ok(similar) = sources::listenbrainz_similar(app, &mbid).await
        {
            rank::gather(&mut candidates, &artist.key, rank::Source::ListenBrainz, similar, &seed_keys);
        }
        if let Ok(Some((id, _))) = sources::deezer_artist(app, &artist.name).await
            && let Ok(related) = sources::deezer_related(app, id).await
        {
            rank::gather(&mut candidates, &artist.key, rank::Source::Deezer, related, &seed_keys);
        }
    }
    let mut ranked: Vec<(f64, rank::Candidate)> = candidates
        .into_values()
        .map(|c| (rank::artist_score(&c, seeds, penalties), c))
        .filter(|(score, _)| *score > 0.0)
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    ranked.truncate(CANDIDATE_ARTISTS);

    let mut scored = Vec::new();
    for (_, mut candidate) in ranked {
        if candidate.deezer_id.is_none()
            && let Ok(Some((id, fans))) = sources::deezer_artist(app, &candidate.name).await
        {
            candidate.deezer_id = Some(id);
            candidate.fans = candidate.fans.or(fans);
        }
        let Some(id) = candidate.deezer_id else { continue };
        let Ok(albums) = sources::deezer_albums(app, id, &candidate.name).await else { continue };
        scored.extend(rank::score_similar(&candidate, &albums, seeds, penalties, owned));
    }
    for artist in artists.iter().take(MORE_FROM_ARTISTS) {
        let Ok(Some((id, _))) = sources::deezer_artist(app, &artist.name).await else { continue };
        let Ok(albums) = sources::deezer_albums(app, id, &artist.name).await else { continue };
        scored.extend(rank::score_more_from(artist, &albums, seeds, penalties, owned));
    }
    scored
}

/// A seed artist's MusicBrainz id: from Navidrome when the library has it, else
/// from MusicBrainz by name.
async fn artist_mbid(app: &AppState, artist: &rank::SeedArtist) -> Option<String> {
    if let (Some(navidrome), Some(id)) = (&app.navidrome, &artist.artist_id)
        && let Ok(found) = navidrome.artist(id).await
        && let Some(mbid) = found.music_brainz_id.filter(|m| !m.trim().is_empty())
    {
        return Some(mbid);
    }
    sources::musicbrainz_artist(app, &artist.name).await.ok().flatten()
}

const fn hunt_active(status: HuntStatus) -> bool {
    !matches!(status, HuntStatus::Done | HuntStatus::Cancelled)
}

const fn request_open(status: RequestStatus) -> bool {
    matches!(
        status,
        RequestStatus::Pending | RequestStatus::Searching | RequestStatus::Downloading | RequestStatus::Review
    )
}

/// Everything `username` has, is getting, asked for or dismissed. `None` when the
/// library couldn't be listed: a build then keeps the last picks rather than
/// suggest albums the library may have.
async fn owned(app: &AppState, username: &str, saved: &Saved) -> Option<Owned> {
    let mut owned = Owned { dismissed: saved.dismissed.iter().map(|d| d.id.clone()).collect(), ..Owned::default() };
    if let Some(navidrome) = &app.navidrome {
        for page in 0..LIBRARY_PAGES {
            let albums = navidrome.albums(page * 500, 500).await.ok()?;
            for a in &albums {
                owned.add(a.artist.as_deref().unwrap_or_default(), &a.name);
            }
            if albums.len() < 500 {
                break;
            }
        }
    }
    getting(app, username, &mut owned);
    Some(owned)
}

/// Add what `username` is getting, asked for or wished for to `owned`.
fn getting(app: &AppState, username: &str, owned: &mut Owned) {
    for hunt in app.hunts.snapshot() {
        // Anyone getting it means it's coming to the library.
        if hunt.requested_by == username || hunt_active(hunt.status) {
            owned.add(&hunt.artist, &hunt.album);
            owned.deezer_ids.extend(hunt.deezer_id);
        }
    }
    for request in app.requests.snapshot().into_iter().filter(|r| r.requested_by == username) {
        owned.add(request.artist.as_deref().unwrap_or_default(), &request.title);
    }
    for item in app.wishlist.snapshot().into_iter().filter(|w| w.added_by == username) {
        owned.searches.push(crate::artwork::normalize(&item.query));
    }
}

fn seed_view(seed: &SeedAlbum) -> Seed {
    Seed {
        key: seed.album.key.clone(),
        artist: seed.album.artist.clone(),
        album: seed.album.album.clone(),
        plays: seed.album.plays,
        cover: seed.album.cover.as_ref().map(|c| format!("/api/v1/library/cover/{}", urlencode(c))),
        left_out: seed.left_out,
    }
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Lay the picks out and save them.
#[allow(clippy::too_many_arguments, reason = "one call per build, each argument its own fact")]
fn finish(
    app: &AppState,
    username: &str,
    basis: Basis,
    seed_views: Vec<Seed>,
    chosen: Vec<Scored>,
    facts: &HashMap<u64, sources::AlbumFacts>,
    seeds: &[SeedAlbum],
) {
    let titles: HashMap<&str, &str> = seeds.iter().map(|s| (s.album.key.as_str(), s.album.album.as_str())).collect();
    let mut behind = HashMap::new();
    let mut to_pick = |s: &Scored| {
        let named = s.named_seeds();
        let id = rank::pick_id(s.album.deezer_id);
        let fact = facts.get(&s.album.deezer_id);
        let mut pick = Pick {
            id: id.clone(),
            artist: s.album.artist.clone(),
            album: s.album.title.clone(),
            year: s.album.year.or_else(|| fact.and_then(|f| f.year)),
            cover: s.album.cover.clone(),
            deezer_album: Some(s.album.deezer_id),
            because: named.iter().filter_map(|k| titles.get(k.as_str()).map(|t| (*t).to_owned())).collect(),
            tracks: fact.and_then(|f| f.tracks),
            duration_secs: fact.and_then(|f| f.duration_secs),
            state: None,
        };
        pick.cover = Some(served_cover(&pick));
        behind.insert(id, named);
        pick
    };
    let layout = rank::lay_out(chosen, seeds);
    let hero = layout.hero.as_ref().map(&mut to_pick);
    let mut rows: Vec<ExploreRow> = layout
        .because
        .iter()
        .map(|(key, picks)| ExploreRow {
            kind: ExploreRowKind::Because,
            seed: seed_views.iter().find(|s| &s.key == key).cloned(),
            picks: picks.iter().map(&mut to_pick).collect(),
        })
        .collect();
    if !layout.more_from.is_empty() {
        rows.push(ExploreRow {
            kind: ExploreRowKind::MoreFrom,
            seed: None,
            picks: layout.more_from.iter().map(&mut to_pick).collect(),
        });
    }
    let status = if hero.is_none() && rows.is_empty() { ExploreStatus::NotEnough } else { ExploreStatus::Ready };
    app.explore.change(username, |s| {
        s.status = Some(status);
        s.generated_at = now();
        s.hero = hero;
        s.rows = rows;
        s.seeds = seed_views;
        s.behind = behind;
        s.from_library = basis.from_library;
        s.served = basis.served;
        s.unreadable = basis.unreadable;
    });
}

// ---------------------------------------------------------------------------------
// What a person sees

/// A pick's cover as clients load it: Deezer's through delune's proxy, else delune's
/// lookup for the album. Never a third-party address, and never none.
fn served_cover(pick: &Pick) -> String {
    crate::artwork::safe_cover(pick.cover.as_deref())
        .unwrap_or_else(|| crate::artwork::album_address(Some(&pick.artist), &pick.album))
}

/// Mark picks the person is already getting or asked for, and give each a cover
/// delune serves (picks saved before covers were proxied included).
fn mark(app: &AppState, username: &str, picks: &mut [&mut Pick]) {
    let hunts: Vec<_> =
        app.hunts.snapshot().into_iter().filter(|h| h.requested_by == username && hunt_active(h.status)).collect();
    let requests: Vec<_> =
        app.requests.snapshot().into_iter().filter(|r| r.requested_by == username && request_open(r.status)).collect();
    for pick in picks.iter_mut() {
        pick.cover = Some(served_cover(pick));
        let key = album_key(&pick.artist, &pick.album);
        let getting = hunts.iter().any(|h| {
            (h.deezer_id.is_some() && h.deezer_id == pick.deezer_album) || album_key(&h.artist, &h.album) == key
        });
        let requested = requests.iter().any(|r| album_key(r.artist.as_deref().unwrap_or_default(), &r.title) == key);
        pick.state = if getting {
            Some(PickState::Getting)
        } else if requested {
            Some(PickState::Requested)
        } else {
            None
        };
    }
}

fn view(app: &AppState, username: &str) -> ExploreView {
    let serves = app.explore.serves(username);
    let saved = app.explore.get(username);
    let mut building = app.explore.is_building(username);
    // Built before delune could see their plays (or since it lost them), or a few hours
    // old: build again, but not more often than a refresh may.
    let stale =
        saved.status.is_some() && (saved.served != serves || now().saturating_sub(saved.generated_at) > STALE_AFTER);
    let due = saved.status.is_none() || (stale && app.explore.may_refresh(username));
    if due && !building {
        rebuild(app, username);
        building = true;
    }
    let status = if !serves && app.explore.sign_in_helps(username) {
        ExploreStatus::NeedsSignIn
    } else if building {
        ExploreStatus::Building
    } else {
        saved.status.unwrap_or(ExploreStatus::Building)
    };
    let reason = saved.from_library.then(|| app.explore.reason(username, &saved));
    let attempt = app.explore.plays.as_ref().and_then(|p| p.attempt(username));
    let reason_detail = reason.map(|r| match &attempt {
        Some(a) if a.failure == Some(r) => a.detail.clone(),
        _ => serde_json::to_value(r).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
    });
    let reason_at = reason.and(attempt.map(|a| a.at));
    let mut out = ExploreView {
        status,
        generated_at: saved.generated_at,
        hero: saved.hero,
        rows: saved.rows,
        seeds: saved.seeds,
        from_library: saved.from_library,
        reason,
        reason_detail,
        reason_at,
        new_releases: crate::watch::releases::picks(app, username),
        concerts: Vec::new(),
        concert_city: None,
        shelves: shelves::shown(app, username),
    };
    let got = got_albums(app);
    drop_got(&mut out.hero, &mut out.rows, &mut out.new_releases, |p| got.has(p));
    rotate_hero(&mut out, username, now() / (24 * 60 * 60));
    (out.concert_city, out.concerts) = crate::watch::concerts::of(app, username);
    let mut picks: Vec<&mut Pick> = out
        .hero
        .iter_mut()
        .chain(out.rows.iter_mut().flat_map(|r| r.picks.iter_mut()))
        .chain(out.new_releases.iter_mut())
        .collect();
    mark(app, username, &mut picks);
    shelves::mark(app, username, &mut out.shelves);
    out
}

/// Albums got since Explore was built, by [`album_key`]: hunts that finished, and what the
/// library listing kept for the shelves holds (when one is at hand; it's never waited for).
fn got_albums(app: &AppState) -> Got {
    let done = app
        .hunts
        .snapshot()
        .into_iter()
        .filter(|h| h.status == HuntStatus::Done)
        .map(|h| album_key(&h.artist, &h.album))
        .collect();
    Got { done, library: shelves::kept_library(app) }
}

struct Got {
    done: HashSet<String>,
    library: Option<Arc<shelves::LibraryIndex>>,
}

impl Got {
    fn has(&self, pick: &Pick) -> bool {
        self.done.contains(&album_key(&pick.artist, &pick.album))
            || self.library.as_ref().is_some_and(|l| l.has(&pick.artist, &pick.album))
    }
}

/// Picks you've got since the build give way: the next pick moves up into the big
/// one's place, and a row left empty goes.
fn drop_got(
    hero: &mut Option<Pick>,
    rows: &mut Vec<ExploreRow>,
    new_releases: &mut Vec<Pick>,
    got: impl Fn(&Pick) -> bool,
) {
    for row in rows.iter_mut() {
        row.picks.retain(|p| !got(p));
    }
    new_releases.retain(|p| !got(p));
    if hero.as_ref().is_some_and(&got) {
        *hero = rows.iter_mut().find(|r| !r.picks.is_empty()).map(|r| r.picks.remove(0));
    }
    rows.retain(|r| !r.picks.is_empty());
}

/// A different big pick each day: the hero, or the first pick of one of the "because"
/// rows, by the day and the person. The one it replaces takes its place in that row.
fn rotate_hero(out: &mut ExploreView, username: &str, day: u64) {
    let Some(hero) = out.hero.take() else { return };
    let rows: Vec<usize> = out
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == ExploreRowKind::Because && !r.picks.is_empty())
        .map(|(i, _)| i)
        .collect();
    let person = username.bytes().fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)));
    let choices = u64::try_from(rows.len()).unwrap_or(0) + 1;
    let turn = usize::try_from(day.wrapping_add(person) % choices).unwrap_or(0);
    let Some(&row) = turn.checked_sub(1).and_then(|i| rows.get(i)) else {
        out.hero = Some(hero);
        return;
    };
    let next = std::mem::replace(&mut out.rows[row].picks[0], hero);
    out.hero = Some(next);
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// One of `username`'s picks, from Explore's rows or their new releases. Nobody else's.
fn find_pick(app: &AppState, username: &str, id: &str) -> Option<Pick> {
    app.explore
        .get(username)
        .pick(id)
        .cloned()
        .or_else(|| crate::watch::releases::pick(app, username, id))
        .or_else(|| app.explore.shelves.pick(username, id))
}

/// A followed artist's new album also goes on the wishlist by itself; once someone hunts
/// it, that wish (if it hasn't started anything) would only get it twice.
fn forget_followed_wish(app: &AppState, username: &str, pick: &Pick) {
    let query = format!("{} {}", pick.artist, pick.album);
    let source = format!("{} (followed)", pick.artist);
    app.wishlist.with_items(|items| {
        items.retain(|i| {
            !(i.added_by == username
                && i.download_id.is_none()
                && i.track.is_none()
                && i.playlist.as_deref() == Some(source.as_str())
                && i.query.eq_ignore_ascii_case(&query))
        });
    });
}

/// What the app already knows about a pick it shows: the album and artist. A shelf page's
/// albums are only remembered in memory, so after a restart an album from a later page is
/// no longer found by id. With these, a Deezer pick id still answers: the album is the
/// one the app named, and it's public catalogue, so nothing of anyone else's shows.
#[derive(Debug, Default, Deserialize)]
pub struct PickHint {
    artist: Option<String>,
    album: Option<String>,
    year: Option<u16>,
}

/// Longest artist or album name a hint may carry.
const HINT_LEN: usize = 300;

impl PickHint {
    /// The pick these name, for a `deezer:<id>` pick id only.
    fn pick(&self, id: &str) -> Option<Pick> {
        let deezer_id = id.strip_prefix("deezer:")?.parse::<u64>().ok()?;
        let named = |s: &Option<String>| {
            let s = s.as_deref()?.trim();
            (!s.is_empty() && s.chars().count() <= HINT_LEN).then(|| s.to_owned())
        };
        Some(Pick {
            id: rank::pick_id(deezer_id),
            artist: named(&self.artist)?,
            album: named(&self.album)?,
            year: self.year,
            cover: None,
            deezer_album: Some(deezer_id),
            because: Vec::new(),
            tracks: None,
            duration_secs: None,
            state: None,
        })
    }
}

/// `username`'s pick by id, else the one the hint names.
fn find_or_hinted(app: &AppState, username: &str, id: &str, hint: &PickHint) -> Option<Pick> {
    find_pick(app, username, id).or_else(|| hint.pick(id))
}

fn refuse(user: &CurrentUser) -> Option<Response> {
    user.refuse_unless(|p| p.search || p.request, "use Explore")
}

fn no_pick() -> Response {
    error(StatusCode::NOT_FOUND, "no-such-pick", "That album isn't one of your picks.")
}

/// `GET /api/v1/explore`: your album suggestions.
#[utoipa::path(
    get,
    operation_id = "explore",
    path = "/api/v1/explore",
    tag = "explore",
    responses(
        (status = 200, description = "OK", body = delune_core::api::Explore),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn explore(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    Json(view(&app, &user.username)).into_response()
}

/// `POST /api/v1/explore/refresh`: build your picks again, at most every ten minutes.
#[utoipa::path(
    post,
    operation_id = "explore_refresh",
    path = "/api/v1/explore/refresh",
    tag = "explore",
    responses(
        (status = 202, description = "Building"),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 429, description = "Asked too recently", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn refresh(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    // The shelves turn every time (their answers are kept); the picks at most every ten minutes.
    shelves::rebuild(&app, &user.username, true);
    if !app.explore.may_refresh(&user.username) {
        return error(StatusCode::TOO_MANY_REQUESTS, "too-soon", "Your picks were just refreshed. Try again soon.");
    }
    rebuild(&app, &user.username);
    StatusCode::ACCEPTED.into_response()
}

/// `GET /api/v1/explore/picks/{id}`: one of your picks, with its songs.
#[utoipa::path(
    get,
    operation_id = "explore_pick",
    path = "/api/v1/explore/picks/{id}",
    tag = "explore",
    params(
        ("id" = String, Path, description = "The pick's id, like `deezer:302127`"),
        ("artist" = Option<String>, Query, description = "The album's artist, for a pick no longer remembered"),
        ("album" = Option<String>, Query, description = "The album's title, for a pick no longer remembered"),
        ("year" = Option<u16>, Query),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::PickDetail),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not one of your picks", body = delune_core::api::ApiError),
        (status = 502, description = "Deezer couldn't be asked", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn pick(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Query(hint): Query<PickHint>,
) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    let Some(mut pick) = find_or_hinted(&app, &user.username, &id, &hint) else { return no_pick() };
    let Some(deezer_id) = pick.deezer_album else { return no_pick() };
    let Ok(songs) = sources::deezer_songs(&app, deezer_id).await else {
        return error(StatusCode::BAD_GATEWAY, "deezer-unreachable", "Couldn't reach Deezer. Try again in a minute.");
    };
    mark(&app, &user.username, &mut [&mut pick]);
    let songs = songs.into_iter().map(|t| PickSong { title: t.title, duration_secs: t.duration_secs }).collect();
    Json(PickDetail { pick, songs }).into_response()
}

/// `POST /api/v1/explore/picks/{id}/dismiss`: never suggest this album again, and
/// suggest less like it.
#[utoipa::path(
    post,
    operation_id = "explore_dismiss",
    path = "/api/v1/explore/picks/{id}/dismiss",
    tag = "explore",
    params(
        ("id" = String, Path),
        ("artist" = Option<String>, Query, description = "The album's artist, for a pick no longer remembered"),
        ("album" = Option<String>, Query, description = "The album's title, for a pick no longer remembered"),
    ),
    responses(
        (status = 204, description = "Dismissed"),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not one of your picks", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn dismiss(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Query(hint): Query<PickHint>,
) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    // An album from a shelf can be dismissed too: it stays off the shelves.
    let from_shelf = app.explore.shelves.pick(&user.username, &id).or_else(|| hint.pick(&id));
    let found = app.explore.change(&user.username, |saved| {
        if saved.dismissed.iter().any(|d| d.id == id) {
            return true;
        }
        let Some(pick) = saved.pick(&id).cloned().or(from_shelf) else { return false };
        let seeds = saved.behind.get(&id).cloned().unwrap_or_default();
        saved.dismissed.push(Dismissal { id: id.clone(), artist: artist_key(&pick.artist), seeds, at: now() });
        saved.remove(&id);
        true
    });
    if !found {
        return no_pick();
    }
    app.explore.shelves.forget(&user.username, &id);
    changed(&app);
    StatusCode::NO_CONTENT.into_response()
}

/// `POST /api/v1/explore/picks/{id}/undismiss`: take a dismissal back. The album can
/// come back at the next rebuild.
#[utoipa::path(
    post,
    operation_id = "explore_undismiss",
    path = "/api/v1/explore/picks/{id}/undismiss",
    tag = "explore",
    params(("id" = String, Path)),
    responses(
        (status = 204, description = "No longer dismissed"),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "You haven't dismissed it", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn undismiss(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    let found = app.explore.change(&user.username, |saved| {
        let before = saved.dismissed.len();
        saved.dismissed.retain(|d| d.id != id);
        saved.dismissed.len() != before
    });
    if !found {
        return no_pick();
    }
    changed(&app);
    StatusCode::NO_CONTENT.into_response()
}

/// `PUT /api/v1/explore/seeds/{key}`: leave one of your albums out of your picks, or
/// put it back. Your picks are built again.
#[utoipa::path(
    put,
    operation_id = "explore_seed",
    path = "/api/v1/explore/seeds/{key}",
    tag = "explore",
    params(("key" = String, Path, description = "The seed's key")),
    request_body = delune_core::api::SeedUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::Seed),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not one of your albums", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_seed(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(key): UrlPath<String>,
    Json(update): Json<SeedUpdate>,
) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    let seed = app.explore.change(&user.username, |saved| {
        let seed = saved.seeds.iter_mut().find(|s| s.key == key)?;
        seed.left_out = update.left_out;
        let seed = seed.clone();
        if update.left_out {
            saved.left_out.insert(key.clone());
        } else {
            saved.left_out.remove(&key);
        }
        Some(seed)
    });
    let Some(seed) = seed else {
        return error(StatusCode::NOT_FOUND, "no-such-seed", "That album isn't shaping your picks.");
    };
    rebuild(&app, &user.username);
    Json(seed).into_response()
}

#[derive(Debug, Default, serde::Deserialize)]
pub struct GetParams {
    #[serde(default)]
    again: bool,
    // Not `#[serde(flatten)]` of a `PickHint`: a flattened query reads `year` as text.
    artist: Option<String>,
    album: Option<String>,
    year: Option<u16>,
}

impl GetParams {
    fn hint(&self) -> PickHint {
        PickHint { artist: self.artist.clone(), album: self.album.clone(), year: self.year }
    }
}

/// `POST /api/v1/explore/picks/{id}/get`: get one of your picks. With permission to
/// download, a hunt for the best copy starts (the same rules, permission and quota
/// checks as any hunt); with only permission to request, a request is filed.
#[utoipa::path(
    post,
    operation_id = "explore_get",
    path = "/api/v1/explore/picks/{id}/get",
    tag = "explore",
    params(
        ("id" = String, Path),
        ("again" = Option<bool>, Query, description = "Get it even though the library already has it"),
        ("artist" = Option<String>, Query, description = "The album's artist, for a pick no longer remembered"),
        ("album" = Option<String>, Query, description = "The album's title, for a pick no longer remembered"),
        ("year" = Option<u16>, Query),
    ),
    responses(
        (status = 201, description = "Started or requested", body = delune_core::api::PickGot),
        (status = 200, description = "Already going or asked for", body = delune_core::api::PickGot),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not one of your picks", body = delune_core::api::ApiError),
        (status = 409, description = "Too many going, or already in the library", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn get(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Query(params): Query<GetParams>,
) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    let Some(pick) = find_or_hinted(&app, &user.username, &id, &params.hint()) else { return no_pick() };
    let response = if user.permissions.search && user.permissions.download {
        // The library check below reads the library: start it with the tracklist, so
        // it's ready (a lookup is kept a minute) when the tracklist is.
        let warm = async {
            if !params.again {
                crate::library::lookup(&app, Some(pick.artist.trim()), pick.album.trim(), None).await;
            }
        };
        let songs = async {
            match pick.deezer_album {
                Some(deezer_id) => sources::deezer_songs(&app, deezer_id).await.unwrap_or_default(),
                None => Vec::new(),
            }
        };
        let (tracks, ()) = tokio::join!(songs, warm);
        let request = HuntRequest {
            artist: pick.artist.clone(),
            album: pick.album.clone(),
            year: pick.year,
            cover: Some(served_cover(&pick)),
            deezer_id: pick.deezer_album,
            tracks,
            min_quality: MinQuality::Lossless,
            playlist: None,
            again: params.again,
            via: delune_core::api::HuntVia::Soulseek,
            target_album: None,
        };
        let request = crate::hunts::with_deezer(&app, request).await;
        if crate::hunts::in_library(&app, &request).await {
            return error(StatusCode::CONFLICT, "in-library", "That album's already in your library.");
        }
        match crate::hunts::create_hunt(&app, &user.username, request) {
            Ok((fresh, hunt)) => {
                if fresh {
                    crate::hunts::launch(&app, &hunt.id);
                    crate::hunts::changed(&app);
                    forget_followed_wish(&app, &user.username, &pick);
                }
                let status = if fresh { StatusCode::CREATED } else { StatusCode::OK };
                (status, Json(PickGot { hunt: Some(hunt), request: None })).into_response()
            }
            Err(response) => return *response,
        }
    } else if user.permissions.request {
        let new = NewRequest {
            title: pick.album.clone(),
            artist: Some(pick.artist.clone()),
            query: format!("{} {}", pick.artist, pick.album),
            link: pick.deezer_album.map(|id| format!("https://www.deezer.com/album/{id}")),
            download: None,
            quality_label: None,
            note: None,
            cover: Some(served_cover(&pick)),
        };
        match crate::requests::file(&app, &user, new) {
            Ok((fresh, request)) => {
                let status = if fresh { StatusCode::CREATED } else { StatusCode::OK };
                (status, Json(PickGot { hunt: None, request: Some(crate::requests::shown(request)) })).into_response()
            }
            Err(response) => return *response,
        }
    } else {
        return error(
            StatusCode::FORBIDDEN,
            "not-allowed",
            "You don't have permission to download or request albums. Ask an admin.",
        );
    };
    changed(&app);
    response
}
