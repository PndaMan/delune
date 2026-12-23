//! Explore's shelves: more ways in than the picks. Albums by artists like the ones
//! someone plays, library albums that sound like theirs, the genres and decades they
//! play, albums they loved and stopped playing, what friends are playing, what's most
//! played here, what just arrived, and Deezer's chart.
//!
//! Each shelf has a first few albums, shown on Explore, and a page that keeps going
//! (`GET /api/v1/explore/shelf/{id}?cursor=`), never showing an album twice between
//! its first page and the pages after.
//!
//! A person's shelves are built in parallel, kept (in memory and in the database) and
//! shown at once; when they're six hours old the next look builds them again behind
//! what's showing. Pull to refresh turns them: other artists, genres and decades come
//! first. Outside calls go through Deezer's pace and are kept like the picks' are.
//!
//! Other people: Friends and Popular only ever use the plays of people who turned on
//! "Share what I play" (off until they do). Sound-alikes ask Navidrome as the person,
//! with their own key.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{Pick, PickState, Shelf, ShelfItem, ShelfKind, ShelfPage};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};

use super::rank::{AlbumOption, Owned, PlayedAlbum, album_key, studio};
use super::{Saved, error, getting, hunt_active, now, refuse, request_open, sources, urlencode};
use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

/// Shelves are built again when someone looks after this.
pub const FRESH_FOR: u64 = 6 * 60 * 60;
/// Albums on a shelf on Explore.
const PREVIEW: usize = 12;
/// A shelf needs this many albums to show.
const MIN_ITEMS: usize = 4;
/// Albums on a page of a shelf.
const PAGE: usize = 24;
/// Steps a page takes at most to fill up.
const STEPS: usize = 6;
/// Similar artists looked at per step.
const ARTISTS_PER_STEP: usize = 6;
/// Albums per similar artist.
const PER_ARTIST: usize = 2;
/// Deezer list albums asked for per step.
const LIST_STEP: usize = 50;
/// How far into a Deezer chart, and a genre's new releases, a shelf goes.
const CHART_DEPTH: usize = 300;
const RELEASES_DEPTH: usize = 500;
/// The library listing is kept this long, for everyone.
const LIBRARY_KEEP: Duration = Duration::from_secs(30 * 60);
/// Library pages of 500 listed at most.
const LIBRARY_PAGES: u32 = 400;
/// Played albums remembered per person.
const SNAPSHOT: usize = 300;
/// Rediscover: not played for this long.
const REDISCOVER_AFTER: u64 = 120 * 24 * 60 * 60;
/// Friends: played this recently.
const FRIENDS_WITHIN: u64 = 21 * 24 * 60 * 60;
/// Albums remembered per person as shown on a shelf, so their album pages open.
const SHOWN: usize = 4000;

/// Someone's shelves as built.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ShelfSet {
    built_at: u64,
    /// Turns once per refresh, so other shelves and albums come first.
    spin: u32,
    shelves: Vec<Shelf>,
}

/// One library album, as delune's Navidrome account lists it.
#[derive(Debug, Clone)]
pub(crate) struct LibraryAlbum {
    pub id: String,
    pub artist: String,
    pub name: String,
    pub year: Option<u16>,
    pub genre: Option<String>,
    pub cover: Option<String>,
    pub created: Option<String>,
}

/// The library, listed once and kept a while.
#[derive(Debug, Default)]
pub(crate) struct LibraryIndex {
    pub albums: Vec<LibraryAlbum>,
    by_id: HashMap<String, usize>,
    by_key: HashMap<String, usize>,
    /// By [`delune_core::album_match::album_key`], for marking search results.
    by_match: HashMap<String, usize>,
    /// By [`delune_core::album_match::title_key`] alone, for folders that don't say whose.
    by_title: HashMap<String, Vec<usize>>,
}

impl LibraryIndex {
    pub(crate) fn new(albums: Vec<LibraryAlbum>) -> Self {
        use delune_core::album_match;
        let mut by_id = HashMap::new();
        let mut by_key = HashMap::new();
        let mut by_match = HashMap::new();
        let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, a) in albums.iter().enumerate() {
            by_id.insert(a.id.clone(), i);
            by_key.entry(album_key(&a.artist, &a.name)).or_insert(i);
            by_match.entry(album_match::album_key(&a.artist, &a.name)).or_insert(i);
            by_title.entry(album_match::title_key(&a.name)).or_default().push(i);
        }
        Self { albums, by_id, by_key, by_match, by_title }
    }

    /// The library album a search result names, by [`delune_core::album_match`]'s rules.
    /// Without an artist, only an album whose artist `context` (what was searched for)
    /// names will do, and only when just one artist has an album by that title.
    pub(crate) fn matching(&self, artist: Option<&str>, album: &str, context: Option<&str>) -> Option<&LibraryAlbum> {
        use delune_core::album_match::{album_key, artist_key, title_key};
        if let Some(artist) = artist.filter(|a| !artist_key(a).is_empty()) {
            return self.by_match.get(&album_key(artist, album)).map(|&i| &self.albums[i]);
        }
        let context = artist_key(context?);
        let found: Vec<&LibraryAlbum> = self
            .by_title
            .get(&title_key(album))?
            .iter()
            .map(|&i| &self.albums[i])
            .filter(|a| {
                let who = artist_key(&a.artist);
                who.len() >= 3 && context.contains(&who)
            })
            .collect();
        match found.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    fn id(&self, id: &str) -> Option<&LibraryAlbum> {
        self.by_id.get(id).map(|&i| &self.albums[i])
    }

    fn named(&self, artist: &str, album: &str) -> Option<&LibraryAlbum> {
        self.by_key.get(&album_key(artist, album)).map(|&i| &self.albums[i])
    }

    /// The library has an album by this name and artist.
    pub(crate) fn has(&self, artist: &str, album: &str) -> bool {
        self.named(artist, album).is_some()
    }
}

/// The library listing kept for the shelves, if one is at hand right now: never waits
/// for it or lists the library afresh.
pub(crate) fn kept_library(app: &AppState) -> Option<Arc<LibraryIndex>> {
    app.explore.shelves.library.try_lock().ok()?.as_ref().map(|(_, index)| index.clone())
}

/// The library listing as it is right now, for marking search results without waiting:
/// when there's none yet, or it's old, it's listed afresh in the background.
pub(crate) fn library_now(app: &AppState) -> Option<Arc<LibraryIndex>> {
    let Ok(kept) = app.explore.shelves.library.try_lock() else {
        // Being listed now.
        return None;
    };
    let index = kept.as_ref().map(|(at, index)| (at.elapsed() < LIBRARY_KEEP, index.clone()));
    drop(kept);
    if !index.as_ref().is_some_and(|(fresh, _)| *fresh) && app.navidrome.is_some() {
        let app = app.clone();
        tokio::spawn(async move {
            library(&app).await;
        });
    }
    index.map(|(_, index)| index)
}

/// Everyone's shelves.
#[derive(Debug)]
pub struct Shelves {
    store: Option<Arc<Database>>,
    on: std::sync::atomic::AtomicBool,
    sets: Mutex<HashMap<String, ShelfSet>>,
    building: Mutex<HashSet<String>>,
    /// Albums shown on each person's shelf pages since its first page: by person and shelf.
    seen: Mutex<HashMap<(String, String), HashSet<String>>>,
    /// Albums each person was shown, by id, so a shelf's album page opens.
    shown: Mutex<HashMap<String, HashMap<String, ShelfItem>>>,
    library: tokio::sync::Mutex<Option<(Instant, Arc<LibraryIndex>)>>,
}

impl Default for Shelves {
    fn default() -> Self {
        Self::open(None)
    }
}

impl Shelves {
    pub(crate) fn open(store: Option<Arc<Database>>) -> Self {
        let sets = store.as_ref().and_then(|db| db.load("explore-shelves")).unwrap_or_default();
        Self {
            store,
            on: std::sync::atomic::AtomicBool::new(true),
            sets: Mutex::new(sets),
            building: Mutex::default(),
            seen: Mutex::default(),
            shown: Mutex::default(),
            library: tokio::sync::Mutex::new(None),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_on(&self, on: bool) {
        self.on.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    fn is_on(&self) -> bool {
        self.on.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn set(&self, username: &str) -> Option<ShelfSet> {
        self.sets.lock().unwrap_or_else(PoisonError::into_inner).get(username).cloned()
    }

    fn save(&self, username: &str, set: ShelfSet) {
        let mut sets = self.sets.lock().unwrap_or_else(PoisonError::into_inner);
        sets.insert(username.to_owned(), set);
        if let Some(db) = &self.store {
            db.save("explore-shelves", &*sets);
        }
    }

    /// Remember albums as shown to `username`.
    fn remember(&self, username: &str, items: &[ShelfItem]) {
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        let theirs = shown.entry(username.to_owned()).or_default();
        if theirs.len() + items.len() > SHOWN {
            theirs.clear();
        }
        for item in items.iter().filter(|i| i.deezer_album.is_some()) {
            theirs.insert(item.id.clone(), item.clone());
        }
    }

    /// Take a dismissed album off `username`'s shelves.
    pub(crate) fn forget(&self, username: &str, id: &str) {
        let Some(mut set) = self.set(username) else { return };
        for shelf in &mut set.shelves {
            shelf.items.retain(|i| i.id != id);
        }
        self.save(username, set);
    }

    /// An album from `username`'s own shelves, as a pick: never anyone else's.
    pub(crate) fn pick(&self, username: &str, id: &str) -> Option<Pick> {
        let from_pages =
            self.shown.lock().unwrap_or_else(PoisonError::into_inner).get(username).and_then(|s| s.get(id).cloned());
        let item = from_pages.or_else(|| {
            self.set(username)?.shelves.iter().flat_map(|s| s.items.iter()).find(|i| i.id == id).cloned()
        })?;
        let deezer_album = item.deezer_album?;
        Some(Pick {
            id: item.id,
            artist: item.artist,
            album: item.album,
            year: item.year,
            cover: item.cover,
            deezer_album: Some(deezer_album),
            because: Vec::new(),
            tracks: None,
            duration_secs: None,
            state: None,
        })
    }

    /// Start a page from the top (`fresh`), and take the albums of `items` not shown
    /// since then.
    fn unseen(&self, username: &str, id: &str, fresh: bool, items: Vec<ShelfItem>) -> Vec<ShelfItem> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.len() > 2000 {
            seen.clear();
        }
        let key = (username.to_owned(), id.to_owned());
        if fresh {
            seen.remove(&key);
        }
        let ids = seen.entry(key).or_default();
        items.into_iter().filter(|i| ids.insert(i.id.clone())).collect()
    }
}

/// `played`'s most played library albums, to keep.
pub(crate) fn snapshot(played: &[PlayedAlbum]) -> Vec<PlayedAlbum> {
    let mut kept: Vec<PlayedAlbum> =
        played.iter().filter(|p| !p.key.starts_with("lb:") && (p.plays > 0 || p.starred)).cloned().collect();
    kept.sort_by_key(|p| Reverse((p.plays, p.last_played)));
    kept.truncate(SNAPSHOT);
    kept
}

// ---------------------------------------------------------------------------------
// What a shelf is

/// Where a shelf's albums come from, read from its id.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// A "because" row: its picks, then albums by artists like the seed's artist.
    Because(String),
    /// Albums by artists like this Deezer artist.
    Similar(u64),
    /// Library albums that sound like this library album.
    SoundsLike(String),
    /// A Deezer genre's chart, then its new releases.
    Genre(u64),
    Decade(u16),
    Rediscover,
    Friends,
    Popular,
    JustAdded,
    Chart,
}

impl Source {
    fn parse(id: &str) -> Option<Self> {
        let (kind, arg) = id.split_once(':').map_or((id, ""), |(k, a)| (k, a));
        Some(match kind {
            "because" if !arg.is_empty() => Self::Because(arg.to_owned()),
            "similar" => Self::Similar(arg.parse().ok()?),
            "sounds-like" if !arg.is_empty() => Self::SoundsLike(arg.to_owned()),
            "genre" => Self::Genre(arg.parse().ok()?),
            "decade" => Self::Decade(arg.parse().ok().filter(|d| d % 10 == 0)?),
            "rediscover" => Self::Rediscover,
            "friends" => Self::Friends,
            "popular" => Self::Popular,
            "just-added" => Self::JustAdded,
            "chart" => Self::Chart,
            _ => return None,
        })
    }

    fn id(&self) -> String {
        match self {
            Self::Because(key) => format!("because:{key}"),
            Self::Similar(id) => format!("similar:{id}"),
            Self::SoundsLike(id) => format!("sounds-like:{id}"),
            Self::Genre(id) => format!("genre:{id}"),
            Self::Decade(d) => format!("decade:{d}"),
            Self::Rediscover => "rediscover".into(),
            Self::Friends => "friends".into(),
            Self::Popular => "popular".into(),
            Self::JustAdded => "just-added".into(),
            Self::Chart => "chart".into(),
        }
    }

    const fn kind(&self) -> ShelfKind {
        match self {
            Self::Because(_) => ShelfKind::Because,
            Self::Similar(_) => ShelfKind::Similar,
            Self::SoundsLike(_) => ShelfKind::SoundsLike,
            Self::Genre(_) => ShelfKind::Genre,
            Self::Decade(_) => ShelfKind::Decade,
            Self::Rediscover => ShelfKind::Rediscover,
            Self::Friends => ShelfKind::Friends,
            Self::Popular => ShelfKind::Popular,
            Self::JustAdded => ShelfKind::JustAdded,
            Self::Chart => ShelfKind::Chart,
        }
    }
}

/// Deezer's genres, the words in library genre tags that mean each, and the title
/// its shelf gets. The first that matches wins, so narrower ones come first.
const GENRES: &[(&[&str], u64, &str)] = &[
    (&["hip hop", "hip-hop", "hiphop", "rap", "trap", "grime", "drill", "boom bap"], 116, "Hip-hop"),
    (
        &[
            "electronic",
            "electronica",
            "electro",
            "techno",
            "house",
            "ambient",
            "idm",
            "dubstep",
            "drum and bass",
            "drum & bass",
            "dnb",
            "garage",
            "trance",
            "downtempo",
            "trip hop",
            "trip-hop",
            "breakbeat",
            "jungle",
            "footwork",
        ],
        106,
        "Electronic",
    ),
    (&["dance", "disco", "edm"], 113, "Dance"),
    (&["r&b", "rnb", "r'n'b", "rhythm and blues", "neo soul", "neo-soul"], 165, "R&B"),
    (&["soul", "funk"], 169, "Soul and funk"),
    (&["jazz", "bebop", "swing", "fusion"], 129, "Jazz"),
    (&["metal", "metalcore", "deathcore", "doom", "sludge"], 464, "Metal"),
    (
        &[
            "alternative",
            "indie",
            "shoegaze",
            "post-punk",
            "post punk",
            "emo",
            "grunge",
            "dream pop",
            "lo-fi",
            "post-rock",
            "post rock",
            "math rock",
            "noise",
        ],
        85,
        "Alternative",
    ),
    (&["rock", "punk", "psychedelic", "garage rock"], 152, "Rock"),
    (&["pop", "synthpop", "synth-pop", "k-pop", "j-pop"], 132, "Pop"),
    (&["folk", "singer-songwriter", "acoustic", "americana", "country", "bluegrass"], 466, "Folk"),
    (&["classical", "baroque", "orchestral", "opera", "contemporary classical", "minimalism"], 98, "Classical"),
    (&["reggae", "dub", "dancehall", "ska"], 144, "Reggae"),
    (&["blues"], 153, "Blues"),
    (&["latin", "reggaeton", "salsa", "bossa nova", "cumbia"], 197, "Latin"),
    (&["soundtrack", "score", "film", "video game"], 173, "Soundtracks"),
];

/// The Deezer genre a library genre tag means, if any.
fn genre_of(tag: &str) -> Option<(u64, &'static str)> {
    let tag = tag.to_lowercase();
    let words = format!(" {} ", tag.replace(['/', ',', ';', '_'], " "));
    GENRES.iter().find_map(|(names, id, title)| {
        names.iter().any(|n| words.contains(&format!(" {n} ")) || tag == *n).then_some((*id, *title))
    })
}

fn genre_title(id: u64) -> Option<&'static str> {
    GENRES.iter().find(|(_, g, _)| *g == id).map(|(_, _, t)| *t)
}

// ---------------------------------------------------------------------------------
// Building

/// What a person's shelves are built from.
struct Ctx {
    username: String,
    saved: Saved,
    owned: Owned,
    library: Arc<LibraryIndex>,
    link_base: Option<String>,
    spin: u32,
}

/// The library, listed at most every half hour. Empty without Navidrome; `None`
/// when it couldn't be listed.
async fn library(app: &AppState) -> Option<Arc<LibraryIndex>> {
    let mut kept = app.explore.shelves.library.lock().await;
    if let Some((at, index)) = kept.as_ref()
        && at.elapsed() < LIBRARY_KEEP
    {
        return Some(index.clone());
    }
    let mut albums = Vec::new();
    if let Some(navidrome) = &app.navidrome {
        for page in 0..LIBRARY_PAGES {
            let listed = navidrome.albums(page * 500, 500).await.ok()?;
            let short = listed.len() < 500;
            albums.extend(listed.into_iter().map(|a| LibraryAlbum {
                id: a.id,
                artist: a.artist.unwrap_or_default(),
                name: a.name,
                year: a.year.filter(|y| *y > 0),
                genre: a.genre.filter(|g| !g.trim().is_empty()),
                cover: a.cover_art,
                created: a.created,
            }));
            if short {
                break;
            }
        }
    }
    let index = Arc::new(LibraryIndex::new(albums));
    *kept = Some((Instant::now(), index.clone()));
    Some(index)
}

async fn context(app: &AppState, username: &str, spin: u32) -> Option<Ctx> {
    let library = library(app).await?;
    let saved = app.explore.get(username);
    let mut owned = Owned { dismissed: saved.dismissed.iter().map(|d| d.id.clone()).collect(), ..Owned::default() };
    for a in &library.albums {
        owned.add(&a.artist, &a.name);
    }
    getting(app, username, &mut owned);
    let link_base = crate::server_settings::navidrome_url(app).map(|u| u.trim_end_matches('/').to_owned());
    Some(Ctx { username: username.to_owned(), saved, owned, library, link_base, spin })
}

/// Build `username`'s shelves in the background, unless they're being built.
/// `turn`: a refresh, so other shelves and albums come first.
pub fn rebuild(app: &AppState, username: &str, turn: bool) {
    if !app.explore.shelves.is_on() {
        return;
    }
    if !app.explore.shelves.building.lock().unwrap_or_else(PoisonError::into_inner).insert(username.to_owned()) {
        return;
    }
    let (app, username) = (app.clone(), username.to_owned());
    tokio::spawn(async move {
        let before = app.explore.shelves.set(&username).unwrap_or_default();
        let spin = if turn { before.spin.wrapping_add(1) } else { before.spin };
        if let Some(shelves) = build(&app, &username, spin).await {
            app.explore.shelves.save(&username, ShelfSet { built_at: now(), spin, shelves });
        }
        app.explore.shelves.building.lock().unwrap_or_else(PoisonError::into_inner).remove(&username);
        super::changed(&app);
    });
}

/// `username`'s shelves as last built, building them again behind them when they're old.
pub(crate) fn shown(app: &AppState, username: &str) -> Vec<Shelf> {
    let set = app.explore.shelves.set(username);
    if set.as_ref().is_none_or(|s| now().saturating_sub(s.built_at) > FRESH_FOR) {
        rebuild(app, username, false);
    }
    set.map(|s| s.shelves).unwrap_or_default()
}

/// A shelf to build, and how much it says about this person.
struct Plan {
    source: Source,
    title: String,
    strength: f64,
}

/// The `n` of `list` that this turn starts on, going round.
fn turned<T: Clone>(list: &[T], spin: u32, n: usize) -> Vec<T> {
    if list.is_empty() {
        return Vec::new();
    }
    let start = usize::try_from(spin).unwrap_or(0) * n % list.len();
    list.iter().cycle().skip(start).take(n.min(list.len())).cloned().collect()
}

#[allow(clippy::cast_precision_loss, reason = "small counts")]
async fn plans(app: &AppState, ctx: &Ctx) -> Vec<Plan> {
    let mut plans = Vec::new();
    // Sounds like: the person's own most played albums, asked of Navidrome as them.
    let has_client = app.explore.plays.as_ref().is_some_and(|p| p.client_for(&ctx.username).is_some());
    if has_client {
        let seeds: Vec<_> =
            ctx.saved.seeds.iter().filter(|s| !s.left_out && ctx.library.id(&s.key).is_some()).take(6).collect();
        for (i, seed) in turned(&seeds, ctx.spin, 2).into_iter().enumerate() {
            plans.push(Plan {
                source: Source::SoundsLike(seed.key.clone()),
                title: format!("Sounds like {}", seed.album),
                strength: 0.95 - 0.04 * i as f64,
            });
        }
    }
    // Similar to: the artists they play most.
    let artists = app.explore.played_artists(&ctx.username);
    let artists = if artists.is_empty() {
        let mut seen = HashSet::new();
        ctx.saved.seeds.iter().map(|s| s.artist.clone()).filter(|a| seen.insert(a.to_lowercase())).collect()
    } else {
        artists
    };
    let artists: Vec<String> = artists.into_iter().take(9).collect();
    for (i, artist) in turned(&artists, ctx.spin, 3).into_iter().enumerate() {
        if let Ok(Some((id, _))) = sources::deezer_artist(app, &artist).await {
            plans.push(Plan {
                source: Source::Similar(id),
                title: format!("Similar to {artist}"),
                strength: 0.92 - 0.04 * i as f64,
            });
        }
    }
    if app.accounts.listening_sharers().iter().any(|(u, _)| u != &ctx.username) {
        plans.push(Plan { source: Source::Friends, title: "Friends are playing".into(), strength: 0.85 });
    }
    plans.push(Plan { source: Source::Rediscover, title: "Rediscover".into(), strength: 0.8 });
    // Genres and decades they play, by how much.
    let (genres, decades) = tastes(ctx);
    for (i, (id, _)) in turned(&genres.iter().take(4).copied().collect::<Vec<_>>(), ctx.spin, 2).into_iter().enumerate()
    {
        if let Some(title) = genre_title(id) {
            plans.push(Plan { source: Source::Genre(id), title: title.into(), strength: 0.75 - 0.04 * i as f64 });
        }
    }
    for (i, (decade, _)) in
        turned(&decades.iter().take(4).copied().collect::<Vec<_>>(), ctx.spin, 2).into_iter().enumerate()
    {
        plans.push(Plan {
            source: Source::Decade(decade),
            title: format!("{decade}s"),
            strength: 0.65 - 0.04 * i as f64,
        });
    }
    if app.accounts.listening_sharers().len() >= 2 {
        plans.push(Plan { source: Source::Popular, title: "Most played here".into(), strength: 0.55 });
    }
    // Just added has no shelf of its own on Explore: "Recently imported" already shows it.
    plans.push(Plan { source: Source::Chart, title: "Charts".into(), strength: 0.3 });
    plans
}

/// Things and how much they weigh, heaviest first.
type Weighed<T> = Vec<(T, f64)>;

/// The genres (Deezer ids) and decades a person plays, most first: from their played
/// albums, else the albums their picks come from.
fn tastes(ctx: &Ctx) -> (Weighed<u64>, Weighed<u16>) {
    let mut genres: HashMap<u64, f64> = HashMap::new();
    let mut decades: HashMap<u16, f64> = HashMap::new();
    let mut count = |id: &str, weight: f64| {
        let Some(album) = ctx.library.id(id) else { return };
        if let Some((genre, _)) = album.genre.as_deref().and_then(genre_of) {
            *genres.entry(genre).or_default() += weight;
        }
        if let Some(year) = album.year.filter(|y| *y >= 1900) {
            *decades.entry(year / 10 * 10).or_default() += weight;
        }
    };
    if ctx.saved.played.is_empty() {
        for seed in &ctx.saved.seeds {
            count(&seed.key, f64::from(seed.plays.max(1)).ln_1p());
        }
    } else {
        for album in &ctx.saved.played {
            let loved = if album.starred || album.rating >= 4 { 1.0 } else { 0.0 };
            count(&album.key, f64::from(album.plays).ln_1p() + loved);
        }
    }
    let mut genres: Vec<_> = genres.into_iter().collect();
    genres.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut decades: Vec<_> = decades.into_iter().collect();
    decades.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    (genres, decades)
}

/// Every shelf for `username`, first albums and all, strongest first. `None` when the
/// library couldn't be listed (the last ones stay).
async fn build(app: &AppState, username: &str, spin: u32) -> Option<Vec<Shelf>> {
    let ctx = context(app, username, spin).await?;
    let plans = plans(app, &ctx).await;
    let filled = join_all(plans.iter().map(|plan| async {
        let mut seen = HashSet::new();
        fill(app, &ctx, &plan.source, None, PREVIEW, &mut seen).await.map(|(items, _)| items).unwrap_or_default()
    }))
    .await;
    let mut ranked: Vec<(&Plan, Vec<ShelfItem>)> = plans.iter().zip(filled).collect();
    ranked.sort_by(|a, b| b.0.strength.total_cmp(&a.0.strength));
    // An album shows on one shelf of Explore at most, and never as one of the picks.
    let mut on_explore: HashSet<String> = ctx.saved.picks().map(|p| p.id.clone()).collect();
    let mut shelves = Vec::new();
    for (plan, items) in ranked {
        let items: Vec<ShelfItem> = items.into_iter().filter(|i| on_explore.insert(i.id.clone())).collect();
        if items.len() < MIN_ITEMS {
            continue;
        }
        app.explore.shelves.remember(username, &items);
        shelves.push(Shelf { id: plan.source.id(), kind: plan.source.kind(), title: plan.title.clone(), items });
    }
    Some(shelves)
}

// ---------------------------------------------------------------------------------
// Albums

/// A shelf album the library doesn't have, from Deezer; or the library's copy.
fn deezer_item(ctx: &Ctx, album: &AlbumOption) -> ShelfItem {
    if let Some(have) = ctx.library.named(&album.artist, &album.title) {
        return library_item(ctx, have, None);
    }
    let cover = crate::artwork::safe_cover(album.cover.as_deref())
        .unwrap_or_else(|| crate::artwork::album_address(Some(&album.artist), &album.title));
    ShelfItem {
        id: super::rank::pick_id(album.deezer_id),
        artist: album.artist.clone(),
        album: album.title.clone(),
        year: album.year,
        cover: Some(cover),
        deezer_album: Some(album.deezer_id),
        library_album: None,
        navidrome_link: None,
        by: None,
        state: None,
    }
}

fn library_item(ctx: &Ctx, album: &LibraryAlbum, by: Option<String>) -> ShelfItem {
    let cover = album.cover.as_ref().map_or_else(
        || crate::artwork::album_address(Some(&album.artist), &album.name),
        |c| format!("/api/v1/library/cover/{}", urlencode(c)),
    );
    ShelfItem {
        id: format!("library:{}", album.id),
        artist: album.artist.clone(),
        album: album.name.clone(),
        year: album.year,
        cover: Some(cover),
        deezer_album: None,
        library_album: Some(album.id.clone()),
        navidrome_link: ctx.link_base.as_ref().map(|b| format!("{b}/app/#/album/{}/show", album.id)),
        by,
        state: None,
    }
}

/// Wanted albums from Deezer: studio albums the person doesn't have.
fn wanted(ctx: &Ctx, albums: Vec<AlbumOption>) -> Vec<ShelfItem> {
    albums
        .into_iter()
        .filter(|a| studio(&a.title, &a.record_type) && !ctx.owned.has(a))
        .map(|a| deezer_item(ctx, &a))
        .collect()
}

fn offset(cursor: Option<&str>) -> Result<usize, Step> {
    cursor.map_or(Ok(0), |c| c.parse().map_err(|_| Step::BadCursor))
}

/// `PAGE` of `list` from `at`, and where the next starts.
fn slice(list: Vec<ShelfItem>, at: usize, n: usize) -> (Vec<ShelfItem>, Option<String>) {
    let more = list.len() > at + n;
    (list.into_iter().skip(at).take(n).collect(), more.then(|| (at + n).to_string()))
}

/// Why a step stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Unreachable,
    BadCursor,
}

impl From<sources::Unreachable> for Step {
    fn from(_: sources::Unreachable) -> Self {
        Self::Unreachable
    }
}

type Stepped = Result<(Vec<ShelfItem>, Option<String>), Step>;

/// Fill a page: steps until it holds `want` albums not in `seen`, or the shelf ends.
async fn fill(
    app: &AppState,
    ctx: &Ctx,
    source: &Source,
    mut cursor: Option<String>,
    want: usize,
    seen: &mut HashSet<String>,
) -> Stepped {
    let mut out = Vec::new();
    for _ in 0..STEPS {
        let (items, next) = step(app, ctx, source, cursor.as_deref(), want).await?;
        out.extend(items.into_iter().filter(|i| seen.insert(i.id.clone())));
        cursor = next;
        if out.len() >= want || cursor.is_none() {
            break;
        }
    }
    Ok((out, cursor))
}

async fn step(app: &AppState, ctx: &Ctx, source: &Source, cursor: Option<&str>, want: usize) -> Stepped {
    match source {
        Source::Because(key) => because(app, ctx, key, cursor).await,
        Source::Similar(id) => similar(app, ctx, *id, offset(cursor)?).await,
        Source::SoundsLike(id) => sounds_like(app, ctx, id, offset(cursor)?, want).await,
        Source::Genre(id) => genre(app, ctx, *id, cursor).await,
        Source::Chart => {
            let at = offset(cursor)?;
            let albums = sources::deezer_album_list(app, "/chart/0/albums", at, LIST_STEP).await?;
            let more = albums.len() >= LIST_STEP && at + LIST_STEP < CHART_DEPTH;
            Ok((wanted(ctx, albums), more.then(|| (at + LIST_STEP).to_string())))
        }
        Source::Decade(decade) => Ok(slice(decade_albums(ctx, *decade), offset(cursor)?, want)),
        Source::Rediscover => Ok(slice(rediscover(ctx), offset(cursor)?, want)),
        Source::Friends => Ok(slice(friends(app, ctx), offset(cursor)?, want)),
        Source::Popular => Ok(slice(popular(app, ctx), offset(cursor)?, want)),
        Source::JustAdded => Ok(slice(just_added(ctx), offset(cursor)?, want)),
    }
}

/// A "because" row's picks first (`p`), then albums by artists like its seed's artist.
async fn because(app: &AppState, ctx: &Ctx, key: &str, cursor: Option<&str>) -> Stepped {
    let Some(seed) = ctx.saved.seeds.iter().find(|s| s.key == key) else { return Ok((Vec::new(), None)) };
    if cursor.is_none() {
        let row = ctx.saved.rows.iter().find(|r| r.seed.as_ref().is_some_and(|s| s.key == key));
        let items = row
            .into_iter()
            .flat_map(|r| r.picks.iter())
            .map(|p| ShelfItem {
                id: p.id.clone(),
                artist: p.artist.clone(),
                album: p.album.clone(),
                year: p.year,
                cover: p.cover.clone(),
                deezer_album: p.deezer_album,
                library_album: None,
                navidrome_link: None,
                by: None,
                state: None,
            })
            .collect();
        return Ok((items, Some("0".into())));
    }
    let Some((id, _)) = sources::deezer_artist(app, &seed.artist).await? else { return Ok((Vec::new(), None)) };
    similar(app, ctx, id, offset(cursor)?).await
}

/// Albums by Deezer's related artists of `id`, a few artists at a time.
async fn similar(app: &AppState, ctx: &Ctx, id: u64, at: usize) -> Stepped {
    let related = sources::deezer_related(app, id).await?;
    let chunk: Vec<(u64, String)> =
        related.iter().skip(at).take(ARTISTS_PER_STEP).filter_map(|r| Some((r.deezer_id?, r.name.clone()))).collect();
    let lists = join_all(chunk.iter().map(|(id, name)| sources::deezer_albums(app, *id, name))).await;
    let mut items = Vec::new();
    for albums in lists.into_iter().flatten() {
        let mut albums: Vec<AlbumOption> = albums;
        albums.sort_by_key(|a| Reverse(a.fans.unwrap_or(0)));
        items.extend(wanted(ctx, albums).into_iter().take(PER_ARTIST));
    }
    let more = at + ARTISTS_PER_STEP < related.len();
    Ok((items, more.then(|| (at + ARTISTS_PER_STEP).to_string())))
}

/// Library albums whose songs sound like the person's most played song on `album`,
/// by Navidrome's similar songs, asked as the person.
async fn sounds_like(app: &AppState, ctx: &Ctx, album: &str, at: usize, want: usize) -> Stepped {
    let Some(client) = app.explore.plays.as_ref().and_then(|p| p.client_for(&ctx.username)) else {
        return Ok((Vec::new(), None));
    };
    let Ok(found) = client.album(album).await else { return Err(Step::Unreachable) };
    let Some(seed) = found.song.iter().max_by_key(|s| s.play_count.unwrap_or(0)) else {
        return Ok((Vec::new(), None));
    };
    let asked = u32::try_from((at + want) * 4).unwrap_or(500).clamp(50, 500);
    let Ok(songs) = client.similar_songs(&seed.id, asked).await else { return Err(Step::Unreachable) };
    let full = songs.len() >= usize::try_from(asked).unwrap_or(usize::MAX);
    let mut ids = Vec::new();
    for id in songs.iter().filter_map(|s| s.album_id.as_deref()) {
        if id != album && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let items: Vec<ShelfItem> =
        ids.into_iter().filter_map(|id| ctx.library.id(id)).map(|a| library_item(ctx, a, None)).collect();
    let (page, next) = slice(items, at, want);
    // Navidrome gives at most 500 songs; past what it gave there's no more.
    let next = next.or_else(|| (full && asked < 500 && !page.is_empty()).then(|| (at + page.len()).to_string()));
    Ok((page, next))
}

/// A genre: Deezer's chart for it (`c{index}`), then its new releases (`r{index}`).
async fn genre(app: &AppState, ctx: &Ctx, id: u64, cursor: Option<&str>) -> Stepped {
    let cursor = cursor.unwrap_or("c0");
    let (list, at) = cursor.split_at(1.min(cursor.len()));
    let at: usize = at.parse().map_err(|_| Step::BadCursor)?;
    match list {
        "c" => {
            let albums = sources::deezer_album_list(app, &format!("/chart/{id}/albums"), at, LIST_STEP).await?;
            let more = albums.len() >= LIST_STEP && at + LIST_STEP < CHART_DEPTH;
            let next = if more { format!("c{}", at + LIST_STEP) } else { "r0".into() };
            Ok((wanted(ctx, albums), Some(next)))
        }
        "r" => {
            let albums = sources::deezer_album_list(app, &format!("/editorial/{id}/releases"), at, LIST_STEP).await?;
            let more = albums.len() >= LIST_STEP && at + LIST_STEP < RELEASES_DEPTH;
            Ok((wanted(ctx, albums), more.then(|| format!("r{}", at + LIST_STEP))))
        }
        _ => Err(Step::BadCursor),
    }
}

/// A stable order for library albums, different for each person and each turn.
fn shuffled(ctx: &Ctx, id: &str) -> u64 {
    let seed = format!("{}\u{1f}{}\u{1f}{id}", ctx.username, ctx.spin);
    seed.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

fn decade_albums(ctx: &Ctx, decade: u16) -> Vec<ShelfItem> {
    let mut albums: Vec<&LibraryAlbum> =
        ctx.library.albums.iter().filter(|a| a.year.is_some_and(|y| y / 10 * 10 == decade)).collect();
    albums.sort_by_key(|a| shuffled(ctx, &a.id));
    albums.into_iter().map(|a| library_item(ctx, a, None)).collect()
}

/// Albums the person played a lot, starred or rated well, and hasn't played in months.
fn rediscover(ctx: &Ctx) -> Vec<ShelfItem> {
    let cutoff = now().saturating_sub(REDISCOVER_AFTER);
    let mut albums: Vec<&PlayedAlbum> = ctx
        .saved
        .played
        .iter()
        .filter(|p| p.plays >= 3 || p.starred || p.rating >= 4)
        .filter(|p| p.last_played.is_some_and(|at| at < cutoff) || (p.last_played.is_none() && p.starred))
        .collect();
    albums.sort_by_key(|p| Reverse((u32::from(p.starred || p.rating >= 4), p.plays)));
    albums.into_iter().filter_map(|p| ctx.library.id(&p.key)).map(|a| library_item(ctx, a, None)).collect()
}

/// What people who share their listening played lately, newest first, with their
/// first names. Never the person's own, and nobody who hasn't turned sharing on.
fn friends(app: &AppState, ctx: &Ctx) -> Vec<ShelfItem> {
    let cutoff = now().saturating_sub(FRIENDS_WITHIN);
    let mut played: Vec<(u64, &str, ShelfItem)> = Vec::new();
    let sharers = app.accounts.listening_sharers();
    let theirs: Vec<(String, Saved)> = sharers
        .iter()
        .filter(|(u, _)| u != &ctx.username)
        .map(|(u, first)| (first.clone(), app.explore.get(u)))
        .collect();
    for (first, saved) in &theirs {
        for album in &saved.played {
            let Some(at) = album.last_played.filter(|at| *at >= cutoff) else { continue };
            let Some(have) = ctx.library.id(&album.key) else { continue };
            played.push((at, &have.id, library_item(ctx, have, Some(first.clone()))));
        }
    }
    played.sort_by_key(|(at, _, _)| Reverse(*at));
    let mut once = HashSet::new();
    played.into_iter().filter(|(_, id, _)| once.insert(id.to_owned())).map(|(_, _, item)| item).collect()
}

/// The most played albums here, by everyone who shares their listening together.
/// Only counts, never who; and only when at least two people share.
fn popular(app: &AppState, ctx: &Ctx) -> Vec<ShelfItem> {
    let sharers = app.accounts.listening_sharers();
    if sharers.len() < 2 {
        return Vec::new();
    }
    let mut plays: HashMap<String, u64> = HashMap::new();
    for (username, _) in &sharers {
        for album in app.explore.get(username).played {
            *plays.entry(album.key).or_default() += u64::from(album.plays);
        }
    }
    let mut ranked: Vec<(String, u64)> = plays.into_iter().filter(|(_, n)| *n > 0).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.into_iter().filter_map(|(id, _)| ctx.library.id(&id)).map(|a| library_item(ctx, a, None)).collect()
}

fn just_added(ctx: &Ctx) -> Vec<ShelfItem> {
    let mut albums: Vec<&LibraryAlbum> = ctx.library.albums.iter().filter(|a| a.created.is_some()).collect();
    albums.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
    albums.into_iter().map(|a| library_item(ctx, a, None)).collect()
}

// ---------------------------------------------------------------------------------
// What a person sees

/// Mark albums the person is getting or asked for.
pub(crate) fn mark(app: &AppState, username: &str, shelves: &mut [Shelf]) {
    let mut items: Vec<&mut ShelfItem> = shelves.iter_mut().flat_map(|s| s.items.iter_mut()).collect();
    mark_items(app, username, &mut items);
}

fn mark_items(app: &AppState, username: &str, items: &mut [&mut ShelfItem]) {
    let hunts: Vec<_> =
        app.hunts.snapshot().into_iter().filter(|h| h.requested_by == username && hunt_active(h.status)).collect();
    let requests: Vec<_> =
        app.requests.snapshot().into_iter().filter(|r| r.requested_by == username && request_open(r.status)).collect();
    for item in items.iter_mut().filter(|i| i.library_album.is_none()) {
        let key = album_key(&item.artist, &item.album);
        let getting = hunts.iter().any(|h| {
            (h.deezer_id.is_some() && h.deezer_id == item.deezer_album) || album_key(&h.artist, &h.album) == key
        });
        let requested = requests.iter().any(|r| album_key(r.artist.as_deref().unwrap_or_default(), &r.title) == key);
        item.state = if getting {
            Some(PickState::Getting)
        } else if requested {
            Some(PickState::Requested)
        } else {
            None
        };
    }
}

/// Whether `username` may page shelf `id`: one of their shelves, or one of their
/// "because" rows. Its kind and title.
fn allowed(app: &AppState, username: &str, source: &Source) -> Option<(ShelfKind, String)> {
    let id = source.id();
    if let Source::Because(key) = source {
        let saved = app.explore.get(username);
        let row = saved.rows.iter().find(|r| r.seed.as_ref().is_some_and(|s| &s.key == key))?;
        let seed = row.seed.as_ref()?;
        let verb = if saved.from_library { "have" } else { "play" };
        return Some((ShelfKind::Because, format!("Because you {verb} {}", seed.album)));
    }
    let set = app.explore.shelves.set(username)?;
    let shelf = set.shelves.iter().find(|s| s.id == id)?;
    Some((shelf.kind, shelf.title.clone()))
}

#[derive(Debug, Default, Deserialize)]
pub struct ShelfParams {
    #[serde(default)]
    cursor: Option<String>,
}

/// `GET /api/v1/explore/shelf/{id}`: a page of one of your shelves.
#[utoipa::path(
    get,
    operation_id = "explore_shelf",
    path = "/api/v1/explore/shelf/{id}",
    tag = "explore",
    params(
        ("id" = String, Path, description = "The shelf's id, like `similar:1234` or `decade:1990`"),
        ("cursor" = Option<String>, Query, description = "The last page's `next`; none for the first page"),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::ShelfPage),
        (status = 400, description = "A cursor this shelf didn't give", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not one of your shelves", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome or Deezer couldn't be asked", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn shelf(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Query(params): Query<ShelfParams>,
) -> Response {
    if let Some(denied) = refuse(&user) {
        return denied;
    }
    let username = &user.username;
    let not_found = || error(StatusCode::NOT_FOUND, "no-such-shelf", "That isn't one of your shelves.");
    let Some(source) = Source::parse(&id) else { return not_found() };
    let Some((kind, title)) = allowed(&app, username, &source) else { return not_found() };
    let spin = app.explore.shelves.set(username).map_or(0, |s| s.spin);
    let Some(ctx) = context(&app, username, spin).await else {
        return error(StatusCode::BAD_GATEWAY, "navidrome-unreachable", "Couldn't reach Navidrome. Try again soon.");
    };
    let fresh = params.cursor.is_none();
    let mut seen = HashSet::new();
    let (items, next) = match fill(&app, &ctx, &source, params.cursor, PAGE, &mut seen).await {
        Ok(page) => page,
        Err(Step::BadCursor) => return error(StatusCode::BAD_REQUEST, "bad-cursor", "That page doesn't exist."),
        Err(Step::Unreachable) => {
            return error(StatusCode::BAD_GATEWAY, "unreachable", "Couldn't load more. Try again in a minute.");
        }
    };
    let mut items = app.explore.shelves.unseen(username, &source.id(), fresh, items);
    app.explore.shelves.remember(username, &items);
    mark_items(&app, username, &mut items.iter_mut().collect::<Vec<_>>());
    Json(ShelfPage { id: source.id(), kind, title, items, next }).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use serde_json::{Value, json};
    use tower::ServiceExt as _;

    const DAY: u64 = 24 * 60 * 60;

    fn album(id: &str, year: u16) -> LibraryAlbum {
        LibraryAlbum {
            id: id.into(),
            artist: format!("Artist {id}"),
            name: format!("Album {id}"),
            year: Some(year),
            genre: Some("Electronic".into()),
            cover: Some(format!("al-{id}")),
            created: Some(format!("2026-12-{:02}T00:00:00Z", 1 + id.len() % 27)),
        }
    }

    #[test]
    fn search_results_find_the_library_album_they_name() {
        let named = |id: &str, artist: &str, name: &str| LibraryAlbum {
            artist: artist.into(),
            name: name.into(),
            ..album(id, 2020)
        };
        let index = LibraryIndex::new(vec![
            named("rot", "eVOID", "Here Comes the Rot!"),
            named("followers", "eVOID", "2000 Followers"),
            named("ok", "Radiohead", "OK Computer"),
            named("queen", "Queen", "Greatest Hits"),
            named("abba", "ABBA", "Greatest Hits"),
        ]);
        let id = |artist: Option<&str>, album: &str, context: Option<&str>| {
            index.matching(artist, album, context).map(|a| a.id.clone())
        };
        assert_eq!(id(Some("Evoid"), "here comes the rot", None).as_deref(), Some("rot"));
        assert_eq!(id(Some("eVOID"), "2000 Followers EP", None).as_deref(), Some("followers"));
        assert_eq!(id(Some("Radiohead"), "OK Computer (Collector's Edition)", None).as_deref(), Some("ok"));
        // Not the library's.
        assert_eq!(id(Some("eVOID"), "Here Comes the Rot! (Instrumentals)", None), None);
        assert_eq!(id(Some("Blur"), "Greatest Hits", None), None);
        // No artist: only one the search names.
        assert_eq!(id(None, "Greatest Hits", Some("queen greatest hits")).as_deref(), Some("queen"));
        assert_eq!(id(None, "Greatest Hits", Some("greatest hits")), None);
        assert_eq!(id(None, "Greatest Hits", None), None);
    }

    fn played(key: &str, plays: u32, days_ago: u64) -> PlayedAlbum {
        PlayedAlbum {
            key: key.into(),
            artist: format!("Artist {key}"),
            artist_id: None,
            album: format!("Album {key}"),
            plays,
            last_played: Some(now() - days_ago * DAY),
            starred: false,
            rating: 0,
            cover: None,
        }
    }

    struct World {
        app: AppState,
        router: axum::Router,
        ada: String,
        sam: String,
        cy: String,
    }

    /// Ada and Sam have played a little lately; Cy is looking. Nobody shares yet.
    async fn world() -> World {
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://127.0.0.1:9".into())));
        let app = AppState { accounts: accounts.clone(), ..AppState::default() };
        let mut albums: Vec<LibraryAlbum> = (0..30).map(|n| album(&format!("nd-90s-{n}"), 1990 + n % 10)).collect();
        albums.extend([album("nd-ada", 2005), album("nd-sam", 2012), album("nd-old", 2001)]);
        *app.explore.shelves.library.lock().await = Some((Instant::now(), Arc::new(LibraryIndex::new(albums))));
        app.explore.change("ada", |s| s.played = vec![played("nd-ada", 40, 2), played("nd-old", 30, 200)]);
        app.explore.change("sam", |s| s.played = vec![played("nd-sam", 12, 1), played("nd-old", 5, 3)]);
        let (ada, _) = accounts.signed_in("ada", false);
        let (sam, _) = accounts.signed_in("sam", false);
        let (cy, _) = accounts.signed_in("cy", false);
        World { router: crate::router(app.clone()), app, ada, sam, cy }
    }

    impl World {
        async fn call(&self, method: &str, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
                .unwrap();
            let response = self.router.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
            (status, serde_json::from_slice(&bytes).unwrap_or_default())
        }

        async fn share(&self, token: &str, on: bool) {
            let body = json!({ "share_listening": on });
            let (status, prefs) = self.call("PUT", "/api/v1/session/preferences", token, Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{prefs}");
            assert_eq!(prefs["share_listening"].as_bool(), Some(on));
        }

        async fn ctx(&self, username: &str) -> Ctx {
            context(&self.app, username, 0).await.unwrap()
        }

        /// The albums and who played them, on `username`'s Friends.
        async fn friends_of(&self, username: &str) -> Vec<(String, Option<String>)> {
            friends(&self.app, &self.ctx(username).await).into_iter().map(|i| (i.id, i.by)).collect()
        }

        async fn popular_for(&self, username: &str) -> Vec<String> {
            popular(&self.app, &self.ctx(username).await).into_iter().map(|i| i.id).collect()
        }
    }

    #[tokio::test]
    async fn nobody_s_listening_is_shown_until_they_share_it() {
        let w = world().await;
        let (_, me) = w.call("GET", "/api/v1/session", &w.ada, None).await;
        assert_eq!(me["preferences"]["share_listening"].as_bool(), Some(false), "off until turned on");
        assert!(w.friends_of("cy").await.is_empty());
        assert!(w.popular_for("cy").await.is_empty());

        w.share(&w.ada, true).await;
        let friends = w.friends_of("cy").await;
        assert_eq!(friends, vec![("library:nd-ada".to_owned(), Some("ada".to_owned()))], "lately, and only ada's");
        assert!(w.friends_of("ada").await.is_empty(), "never your own");
        assert!(w.popular_for("cy").await.is_empty(), "one person's plays aren't a server's");

        w.share(&w.sam, true).await;
        let ids: Vec<String> = w.friends_of("cy").await.into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec!["library:nd-sam", "library:nd-ada", "library:nd-old"], "newest first");
        assert_eq!(w.popular_for("cy").await, vec!["library:nd-ada", "library:nd-old", "library:nd-sam"]);
        let popular = popular(&w.app, &w.ctx("cy").await);
        assert!(popular.iter().all(|i| i.by.is_none()), "counts, never who");

        w.share(&w.ada, false).await;
        assert!(w.friends_of("cy").await.iter().all(|(_, by)| by.as_deref() == Some("sam")), "ada's gone at once");
        assert!(w.popular_for("cy").await.is_empty());
    }

    #[tokio::test]
    async fn a_shelf_pages_through_everything_once() {
        let w = world().await;
        let shelf = |id: &str, title: &str, kind| Shelf { id: id.into(), kind, title: title.into(), items: Vec::new() };
        w.app.explore.shelves.save(
            "cy",
            ShelfSet {
                built_at: now(),
                spin: 0,
                shelves: vec![
                    shelf("decade:1990", "1990s", ShelfKind::Decade),
                    shelf("friends", "Friends are playing", ShelfKind::Friends),
                ],
            },
        );
        let mut ids = HashSet::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0;
        loop {
            let uri = cursor.as_ref().map_or_else(
                || "/api/v1/explore/shelf/decade:1990".to_owned(),
                |c| format!("/api/v1/explore/shelf/decade:1990?cursor={c}"),
            );
            let (status, page) = w.call("GET", &uri, &w.cy, None).await;
            assert_eq!(status, StatusCode::OK, "{page}");
            assert_eq!(page["title"], "1990s");
            for item in page["items"].as_array().unwrap() {
                assert!(ids.insert(item["id"].as_str().unwrap().to_owned()), "shown twice: {item}");
                assert!(item["navidrome_link"].is_null(), "no Navidrome address set");
            }
            pages += 1;
            cursor = page["next"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!((ids.len(), pages), (30, 2), "every 1990s album, a page of 24 then the rest");
        let (status, _) = w.call("GET", "/api/v1/explore/shelf/decade:1990?cursor=x", &w.cy, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Friends is looked up when asked: nobody shares, so nothing.
        let (status, page) = w.call("GET", "/api/v1/explore/shelf/friends", &w.cy, None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(page["items"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn only_your_own_shelves_open() {
        let w = world().await;
        w.share(&w.ada, true).await;
        let shelf = Shelf {
            id: "friends".into(),
            kind: ShelfKind::Friends,
            title: "Friends are playing".into(),
            items: Vec::new(),
        };
        w.app.explore.shelves.save("cy", ShelfSet { built_at: now(), spin: 0, shelves: vec![shelf] });
        for id in ["friends", "sounds-like:nd-ada", "decade:1990", "because:nd-ada", "nonsense"] {
            let (status, _) = w.call("GET", &format!("/api/v1/explore/shelf/{id}"), &w.sam, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{id} isn't one of sam's");
        }
        assert_eq!(w.call("GET", "/api/v1/explore/shelf/friends", &w.cy, None).await.0, StatusCode::OK);
        // A shelf's albums open as picks only for whoever was shown them.
        let item = ShelfItem {
            id: "deezer:77".into(),
            artist: "Kode9".into(),
            album: "Nothing".into(),
            year: None,
            cover: None,
            deezer_album: Some(77),
            library_album: None,
            navidrome_link: None,
            by: None,
            state: None,
        };
        w.app.explore.shelves.remember("cy", &[item]);
        assert!(w.app.explore.shelves.pick("cy", "deezer:77").is_some());
        assert!(w.app.explore.shelves.pick("sam", "deezer:77").is_none());
        assert_eq!(w.call("POST", "/api/v1/explore/picks/deezer:77/get", &w.sam, None).await.0, StatusCode::NOT_FOUND);
        let dismiss = "/api/v1/explore/picks/deezer:77/dismiss";
        assert_eq!(w.call("POST", dismiss, &w.sam, None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(w.call("POST", dismiss, &w.cy, None).await.0, StatusCode::NO_CONTENT);
        assert!(w.ctx("cy").await.owned.dismissed.contains("deezer:77"), "off cy's shelves from now on");
    }

    #[test]
    fn a_snapshot_keeps_library_albums_most_played_first() {
        let mut lb = played("lb:x", 99, 1);
        lb.key = "lb:x".into();
        let kept = snapshot(&[played("a", 2, 1), lb, played("b", 9, 1), played("c", 0, 1)]);
        let keys: Vec<&str> = kept.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, vec!["b", "a"]);
    }

    #[test]
    fn library_genres_map_to_deezer_genres() {
        assert_eq!(genre_of("Hip-Hop"), Some((116, "Hip-hop")));
        assert_eq!(genre_of("Electronic; Ambient"), Some((106, "Electronic")));
        assert_eq!(genre_of("Trip Hop"), Some((106, "Electronic")));
        assert_eq!(genre_of("Dubstep"), Some((106, "Electronic")));
        assert_eq!(genre_of("Post-Punk"), Some((85, "Alternative")));
        assert_eq!(genre_of("Indie Pop"), Some((85, "Alternative")));
        assert_eq!(genre_of("Rock"), Some((152, "Rock")));
        assert_eq!(genre_of("Neo Soul"), Some((165, "R&B")));
        assert_eq!(genre_of("Spoken Word"), None);
    }

    #[test]
    fn shelf_ids_read_back() {
        for id in
            ["because:nd-1", "similar:12", "sounds-like:nd-2", "genre:116", "decade:1990", "rediscover", "friends"]
        {
            assert_eq!(Source::parse(id).map(|s| s.id()).as_deref(), Some(id));
        }
        for id in ["similar:x", "decade:1995", "genre:", "because:", "other", "sounds-like:"] {
            assert_eq!(Source::parse(id), None, "{id}");
        }
    }

    #[test]
    fn turning_goes_round_everything() {
        let list = [1, 2, 3, 4, 5];
        assert_eq!(turned(&list, 0, 2), vec![1, 2]);
        assert_eq!(turned(&list, 1, 2), vec![3, 4]);
        assert_eq!(turned(&list, 2, 2), vec![5, 1]);
        assert_eq!(turned(&[1], 7, 3), vec![1]);
        assert!(turned::<u8>(&[], 1, 2).is_empty());
    }

    #[test]
    fn pages_slice_and_say_where_next_starts() {
        let item = |n: usize| ShelfItem {
            id: format!("library:{n}"),
            artist: String::new(),
            album: String::new(),
            year: None,
            cover: None,
            deezer_album: None,
            library_album: None,
            navidrome_link: None,
            by: None,
            state: None,
        };
        let list: Vec<ShelfItem> = (0..5).map(item).collect();
        let (page, next) = slice(list.clone(), 0, 2);
        assert_eq!((page.len(), next.as_deref()), (2, Some("2")));
        let (page, next) = slice(list, 4, 2);
        assert_eq!((page.len(), next), (1, None));
    }
}
