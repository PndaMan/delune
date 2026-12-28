//! Half an album in the library, the rest imported later: it must end as one album.
//!
//! Each case imports the first half of a made-up album the way delune would, then
//! brings in the rest by one of the ways music arrives (an album hunt, a phone upload,
//! an outside downloader, missing songs), tagged by another copy that differs from the
//! first in one way. Then the split albums fix runs once, as Fix all does. Every case
//! must end with one album in Navidrome, every song exactly once, nothing lost and
//! nothing left listed. Two whole, different editions of an album stay two.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::album_tags;
use crate::import::{self, ReleaseContext, StagedTrack};
use crate::merge::{self, ListedTrack};
use crate::naming::{NamingOptions, Template};
use crate::{health, splits, trash};
use tempfile::TempDir;

const TEMPLATE: &str = "{album_artist}/[{year} - ]{album}/{track} - {title}";
const ARTIST: &str = "Velvet Harbor";
const ALBUM: &str = "Glass Orchard";
const SONGS: [&str; 12] = [
    "Paper Lanterns",
    "Salt Road",
    "Night Ferry",
    "Copper Sky",
    "Hollow Bells",
    "Quiet Engines",
    "Ember & Ash",
    "Låke Song",
    "Northbound",
    "Glasshouse",
    "Little Wars",
    "Last Light",
];

/// Songs only a deluxe edition has.
const BONUS: [&str; 2] = ["Static Bloom", "Harbor Lights (Demo)"];

/// Another album's songs, from index 100.
const OTHER: [&str; 11] = [
    "Tin Crown",
    "Wire Garden",
    "Slow Comet",
    "Marble Hands",
    "Lantern Fish",
    "Open Water",
    "Rust Belt Choir",
    "Velvet Static",
    "Paper Moon Motel",
    "Undertow",
    "Second Sun",
];

fn song(i: usize) -> &'static str {
    match i {
        100.. => OTHER[i - 100],
        12.. => BONUS[i - SONGS.len()],
        _ => SONGS[i],
    }
}

fn template() -> Template {
    Template::parse(TEMPLATE).unwrap()
}

fn tracklist() -> Vec<ListedTrack> {
    SONGS.iter().zip(1..).map(|(t, position)| ListedTrack { position, title: (*t).to_owned() }).collect()
}

/// How a copy numbers its tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Numbers {
    /// As the album does.
    Tagged,
    /// No track numbers at all, and none in the file names.
    Missing,
    /// Its own numbering from 1, as if it were the whole album.
    FromOne,
    /// Every track says 1.
    AllOne,
    /// From 1 on each disc of six songs: song 7 is disc 2, track 1.
    PerDisc,
}

/// How a copy names its songs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Titles {
    Tagged,
    /// No title tags: the file names say them.
    Missing,
    Upper,
    /// Curly quotes, "and" for "&", accents dropped, a trailing note.
    Punctuated,
}

/// One copy of the album, as its tags say.
#[derive(Debug, Clone)]
struct Copy {
    album: String,
    album_artist: Option<String>,
    artist: String,
    /// Some tracks name a guest in the track artist.
    guests: bool,
    /// Each track is by another artist: a compilation.
    various: bool,
    year: Option<String>,
    date: Option<String>,
    release: Option<String>,
    version: Option<String>,
    numbers: Numbers,
    /// The track total its tracks name.
    total: Option<u32>,
    disc: Option<u32>,
    /// From this song on, one disc further than `disc` says.
    next_disc_from: Option<usize>,
    titles: Titles,
    bits: u64,
    rate: u64,
}

impl Copy {
    fn first() -> Self {
        Self {
            album: ALBUM.into(),
            album_artist: Some(ARTIST.into()),
            artist: ARTIST.into(),
            guests: false,
            various: false,
            year: Some("1998".into()),
            date: Some("1998".into()),
            release: None,
            version: None,
            numbers: Numbers::Tagged,
            total: Some(12),
            disc: None,
            next_disc_from: None,
            titles: Titles::Tagged,
            bits: 16,
            rate: 44_100,
        }
    }

    fn title(&self, song: usize) -> String {
        let title = self::song(song);
        match self.titles {
            Titles::Tagged | Titles::Missing => title.to_owned(),
            Titles::Upper => title.to_uppercase(),
            Titles::Punctuated => {
                let t = title.replace('&', "and").replace('å', "a");
                if song % 3 == 0 { format!("{t} (Remastered)") } else { t }
            }
        }
    }

    /// The comments the track of song `song` (0-based), the `nth` of this copy, carries.
    fn comments(&self, song: usize, nth: usize) -> Vec<(String, String)> {
        let mut out: Vec<(&str, String)> = vec![("ALBUM", self.album.clone())];
        if let Some(a) = &self.album_artist {
            out.push(("ALBUMARTIST", a.clone()));
        }
        let artist = if self.various {
            format!("{} {}", ["Mira Sol", "Kite Union", "Ostra", "Juniper Vale"][song % 4], self.artist)
        } else if self.guests && song % 2 == 1 {
            format!("{} feat. Mira Sol", self.artist)
        } else {
            self.artist.clone()
        };
        out.push(("ARTIST", artist));
        if self.titles != Titles::Missing {
            out.push(("TITLE", self.title(song)));
        }
        let number = match self.numbers {
            Numbers::Tagged => Some(song + 1),
            Numbers::Missing => None,
            Numbers::FromOne => Some(nth + 1),
            Numbers::AllOne => Some(1),
            Numbers::PerDisc => Some(song % 6 + 1),
        };
        if let Some(n) = number {
            out.push(("TRACKNUMBER", n.to_string()));
        }
        if let Some(t) = self.total {
            out.push(("TRACKTOTAL", t.to_string()));
        }
        if let Some(d) = self.disc.map(|d| d + u32::from(self.next_disc_from.is_some_and(|n| song >= n))) {
            out.push(("DISCNUMBER", d.to_string()));
        }
        if let Some(y) = &self.year {
            out.push(("YEAR", y.clone()));
        }
        if let Some(d) = &self.date {
            out.push(("DATE", d.clone()));
        }
        if let Some(r) = &self.release {
            out.push(("MUSICBRAINZ_ALBUMID", r.clone()));
        }
        if let Some(v) = &self.version {
            out.push(("ALBUMVERSION", v.clone()));
        }
        out.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    }

    fn file_name(&self, song: usize, nth: usize) -> String {
        let title = self.title(song).replace(['/', '\\'], "-");
        match self.numbers {
            Numbers::Missing => format!("{title}.flac"),
            Numbers::FromOne => format!("{:02} - {title}.flac", nth + 1),
            Numbers::AllOne => format!("01 - {title}.flac"),
            Numbers::PerDisc => format!("{}-{:02} - {title}.flac", song / 6 + 1, song % 6 + 1),
            Numbers::Tagged => format!("{:02} - {title}.flac", song + 1),
        }
    }

    /// Write `songs` of this copy into `dir`, as downloaded.
    fn stage(&self, dir: &Path, songs: &[usize]) -> Vec<StagedTrack> {
        songs
            .iter()
            .enumerate()
            .map(|(nth, &song)| {
                let path = dir.join(self.file_name(song, nth));
                let comments = self.comments(song, nth);
                let pairs: Vec<(&str, &str)> = comments.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                crate::testing::flac_at(&path, &pairs, self.bits, self.rate);
                StagedTrack { path: path.clone(), info: crate::inspect::inspect(&path).unwrap() }
            })
            .collect()
    }
}

/// Import `tracks` with `context`, as Review's import does.
fn import(root: &Path, tracks: &[StagedTrack], context: &ReleaseContext) -> Result<Vec<PathBuf>, String> {
    let plan = import::plan_in(root, tracks, &[], context, &template(), &NamingOptions::default());
    import::execute(&plan, root).map_err(|e| e.to_string())
}

thread_local! {
    /// The name picked when Split albums asks which of two spellings to keep.
    static KEEP: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// What delune's record says it imported when, as the server tells Split albums.
    static IMPORTS: std::cell::RefCell<splits::Imports> = const { std::cell::RefCell::new(splits::Imports::new()) };
}

fn split_scan(root: &Path) -> splits::Scan {
    IMPORTS.with(|i| splits::scan_known(root, &i.borrow(), &|_, _| {}))
}

/// Record that delune imported every folder now in the library not yet recorded, at `when`.
fn record_imports(root: &Path, when: u64) {
    let folders: BTreeSet<String> = library(root)
        .iter()
        .filter_map(|p| p.parent()?.strip_prefix(root).ok().map(|f| f.to_string_lossy().into_owned()))
        .collect();
    IMPORTS.with(|i| {
        let mut i = i.borrow_mut();
        for folder in folders {
            i.entry(folder).or_insert(when);
        }
    });
}

/// What the split albums page would list, and its Fix all, run once.
fn fix_all(root: &Path) -> Result<(), String> {
    let tags = split_scan(root);
    let found = health::scan(root);
    let listed: BTreeSet<&String> = tags.findings.iter().flat_map(|f| &f.folders).collect();
    let folders: Vec<&health::Finding> = found
        .findings
        .iter()
        .filter(|f| matches!(f.kind, health::Kind::SplitAlbum | health::Kind::MixedAlbum))
        .filter(|f| !f.folders.iter().any(|d| listed.contains(d)))
        .collect();
    let batch = trash::batch_name();
    for finding in tags.findings.iter().filter(|f| f.blocked.is_none() && !f.asks && f.spellings.is_empty()) {
        splits::apply_in(root, finding, &batch, false).map_err(|e| e.to_string())?;
    }
    for finding in folders {
        // A tag fix above may already have settled it.
        if health::still(root, finding) {
            match health::fix_in(root, finding, &batch, false) {
                // Left listed: merged, two songs would share a track.
                Err(health::FixError::Crowded) => {}
                done => {
                    done.map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}

/// Someone presses Fix on each album Split albums lists as maybe one album, maybe two
/// (which Fix all leaves alone), but those blocked because their parts number different
/// songs the same. How many were pressed.
fn press(root: &Path) -> Result<usize, String> {
    let asking: Vec<splits::Finding> = split_scan(root)
        .findings
        .into_iter()
        .filter(|f| f.asks && f.blocked != Some(splits::Blocked::Crowded))
        .collect();
    for finding in &asking {
        if let Some(why) = finding.blocked {
            return Err(format!("listed as maybe one album, but no Fix: {why:?}"));
        }
        let mut finding = finding.clone();
        if !finding.spellings.is_empty() {
            // Its Fix asks which name to keep: the one this case picks.
            let Some(keep) = KEEP.with(|k| k.borrow().clone()) else {
                return Err(format!("asks which name, {:?}, and this case picks none", finding.spellings));
            };
            if !finding.spellings.contains(&keep) {
                return Err(format!("offers {:?}, not {keep:?}", finding.spellings));
            }
            finding.keep = Some(keep);
        }
        let finding = &finding;
        splits::apply(root, finding).map_err(|e| format!("its Fix failed: {e}"))?;
    }
    Ok(asking.len())
}

/// Every audio file in the library, outside the trash.
fn library(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if health::is_audio(&path) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The library as Navidrome and the checks see it.
#[derive(Debug)]
struct Outcome {
    /// Navidrome albums.
    albums: BTreeSet<String>,
    /// Each song, by its key, and how many files hold it.
    songs: BTreeMap<String, usize>,
    /// What Split albums and the library check still list.
    listed: Vec<String>,
}

fn song_key(path: &Path) -> String {
    let read = album_tags::read(path).unwrap();
    let title = read.title.unwrap_or_else(|| merge::file_title(&path.file_name().unwrap().to_string_lossy()));
    merge::title_key(&title)
}

fn outcome(root: &Path) -> Outcome {
    let files = library(root);
    let mut songs = BTreeMap::new();
    for file in &files {
        *songs.entry(song_key(file)).or_insert(0) += 1;
    }
    let albums = files.iter().map(|f| album_tags::navidrome_key(&album_tags::read(f).unwrap())).collect();
    let mut listed: Vec<String> = splits::scan(root)
        .findings
        .iter()
        .map(|f| format!("split {:?} {:?} asks {}", f.folders, f.blocked, f.asks))
        .collect();
    listed.extend(
        health::scan(root)
            .findings
            .iter()
            .filter(|f| f.kind != health::Kind::MixedQuality)
            .map(|f| format!("{:?} {:?}", f.kind, f.folders)),
    );
    Outcome { albums, songs, listed }
}

fn keys(songs: &[usize]) -> BTreeMap<String, usize> {
    songs.iter().map(|&s| (merge::title_key(song(s)), 1)).collect()
}

/// Bring the first half in as a download of its own (as delune would have).
fn first_half(root: &Path, staging: &Path, copy: &Copy, songs: &[usize]) {
    let dir = staging.join("first");
    let tracks = copy.stage(&dir, songs);
    import(root, &tracks, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })
        .expect("the first half imports");
}

/// How the server picked what the rest joins, before this was fixed: the very same
/// edition only, unless the download was aimed at the album.
fn joined_as_before(root: &Path, staged: &[StagedTrack], target: bool) -> ReleaseContext {
    let found = if target {
        merge::find_existing(root, &template(), &NamingOptions::default(), ARTIST, ALBUM, None, None)
    } else {
        let reads: Vec<album_tags::Read> = staged.iter().map(|t| album_tags::read(&t.path).unwrap()).collect();
        let artist = reads.iter().find_map(|r| r.artist.clone());
        let wanted = merge::Edition::of(&album_tags::reference(&reads), artist.as_deref());
        wanted.and_then(|w| {
            merge::find_existing(root, &template(), &NamingOptions::default(), ARTIST, ALBUM, Some(1998), Some(&w))
        })
    };
    let tracklist = if found.is_some() { tracklist() } else { Vec::new() };
    ReleaseContext {
        source: "Soulseek".into(),
        target: target && found.is_some(),
        existing: found,
        tracklist,
        ..ReleaseContext::default()
    }
}

/// What the owner saw: half an album in the library, the rest imported from another
/// copy (another year), and the split albums fix still leaves it as two. Fails on main.
/// Without track totals nothing shows the two are one tracklist, so Fix all leaves them
/// and Split albums lists them for someone to say: one press makes them one.
#[test]
fn half_an_album_and_the_rest_are_one_album_after_the_split_fix() {
    let half: Vec<usize> = (0..6).collect();
    for (case, totals, rest) in [
        ("the rest", true, (6..12).collect::<Vec<usize>>()),
        ("the rest and one song again", true, (5..12).collect()),
        ("the rest, no track totals", false, (6..12).collect()),
        ("the rest and one song again, no track totals", false, (5..12).collect()),
    ] {
        let total = totals.then_some(12);
        let first = Copy { total, ..Copy::first() };
        let later = Copy { year: Some("2008".into()), date: Some("2008-03-01".into()), total, ..Copy::first() };
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        first_half(root.path(), staging.path(), &first, &half);
        let staged = later.stage(&staging.path().join("rest"), &rest);
        let context = joined_as_before(root.path(), &staged, false);
        import(root.path(), &staged, &context).unwrap_or_else(|e| panic!("{case}: {e}"));
        fix_all(root.path()).unwrap_or_else(|e| panic!("{case}: {e}"));
        if outcome(root.path()).albums.len() > 1 {
            let pressed = press(root.path()).unwrap_or_else(|e| panic!("{case}: {e}"));
            assert_eq!(pressed, 1, "{case}: two albums, and Split albums offers one Fix: {:?}", outcome(root.path()));
        }
        let after = outcome(root.path());
        assert_eq!(after.albums.len(), 1, "{case}: one album in Navidrome, {after:?}");
        assert_eq!(after.songs, keys(&(0..12).collect::<Vec<_>>()), "{case}: every song once");
        assert!(after.listed.is_empty(), "{case}: nothing left listed, {:?}", after.listed);
    }
}

/// One way music comes in.
#[derive(Debug, Clone, Copy)]
struct Way {
    name: &'static str,
    /// Aimed at the library's album (started from it).
    target: bool,
    /// What the download was called: its artist and album.
    called: (Option<&'static str>, &'static str),
    /// Navidrome has scanned the first half.
    known: bool,
    /// The album's tracklist was found.
    tracklist: bool,
}

const PATHS: [Way; 8] = [
    Way {
        name: "album hunt from the album",
        target: true,
        called: (Some(ARTIST), ALBUM),
        known: true,
        tracklist: true,
    },
    Way {
        name: "Soulseek search",
        target: false,
        called: (Some(ARTIST), "Velvet Harbor - Glass Orchard (2008) [FLAC]"),
        known: true,
        tracklist: true,
    },
    Way {
        name: "Soulseek, before Navidrome scanned the half",
        target: false,
        called: (Some("Music"), "Velvet Harbor - Glass Orchard (2008) [FLAC]"),
        known: false,
        tracklist: false,
    },
    Way { name: "phone upload", target: false, called: (None, ""), known: false, tracklist: true },
    Way { name: "phone upload into the album", target: true, called: (None, ""), known: true, tracklist: true },
    Way { name: "pasted link", target: false, called: (Some(ARTIST), ALBUM), known: true, tracklist: true },
    Way { name: "missing songs", target: true, called: (Some(ARTIST), ALBUM), known: true, tracklist: true },
    Way {
        name: "missing songs, no tracklist",
        target: true,
        called: (Some(ARTIST), ALBUM),
        known: true,
        tracklist: false,
    },
];

/// The context the server builds for `path`, through the same library calls: what the
/// staged tracks join. Only Navidrome's answer is made up: it knows the first half's
/// names when `path.known`. Also the folder of a part these may be the rest of, which
/// the server holds in Review; `confirmed` is that folder once someone pressed "Join".
fn context_for(
    root: &Path,
    path: &Way,
    staged: &[StagedTrack],
    half: &Copy,
    confirmed: Option<&str>,
) -> (ReleaseContext, Option<String>) {
    let options = NamingOptions::default();
    let library_artist = half.album_artist.clone().unwrap_or_else(|| half.artist.clone());
    let (existing, fills_in, unsure) = if path.target {
        (merge::target_album(root, &template(), &options, &library_artist, &half.album), true, None)
    } else {
        let reads: Vec<(PathBuf, album_tags::Read)> =
            staged.iter().map(|t| (t.path.clone(), album_tags::read(&t.path).unwrap())).collect();
        let navidrome = path.known.then(|| (library_artist.clone(), half.album.clone()));
        let called = (path.called.0.map(str::to_owned), path.called.1.to_owned());
        let names = merge::join_names(navidrome, called, &reads);
        let year = path.known.then(|| half.year.as_deref().and_then(|y| y.parse().ok())).flatten();
        let joining = merge::joining(root, &template(), &options, &names, year, &reads, confirmed);
        (joining.existing, joining.fills_in, joining.unsure)
    };
    let tracklist = if existing.is_some() && path.tracklist { tracklist() } else { Vec::new() };
    let context = ReleaseContext {
        artist: path.called.0.map(str::to_owned),
        album: path.called.1.to_owned(),
        source: path.name.to_owned(),
        target: fills_in && existing.is_some(),
        existing,
        tracklist,
        after: false,
    };
    (context, unsure)
}

/// Where the first half is.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// Imported by delune, by the naming template.
    Imported,
    /// A folder someone named by hand.
    Named(&'static str),
}

/// How a case ended as one album.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// By itself: the import, then Fix all.
    ByItself,
    /// After someone said so: "Join" in Review, or Fix in Split albums.
    Pressed,
    /// Left as it was, listed as blocked: its parts number different songs the same and
    /// nothing shows which comes first. Every song is still there.
    Blocked,
}

/// Two different songs of one album at one disc and track.
fn crowded_albums(root: &Path) -> Result<(), String> {
    let mut places: BTreeMap<(String, u32, u32), String> = BTreeMap::new();
    for file in library(root) {
        let read = album_tags::read(&file).unwrap();
        let Some(track) = read.track else { continue };
        let place = (album_tags::navidrome_key(&read), read.disc.unwrap_or(1).max(1), track);
        let song = song_key(&file);
        if let Some(other) = places.insert(place.clone(), song.clone())
            && other != song
        {
            return Err(format!("{other:?} and {song:?} share disc {} track {}", place.1, place.2));
        }
    }
    Ok(())
}

/// Whether the library is left as two albums only because a join would crowd them:
/// every song there, and all that's listed blocked for that reason.
fn left_blocked(root: &Path, first: &[usize], later: &[usize]) -> Result<(), String> {
    let after = outcome(root);
    let all: BTreeSet<usize> = first.iter().chain(later).copied().collect();
    let want = keys(&all.into_iter().collect::<Vec<_>>());
    if after.songs.keys().ne(want.keys()) {
        return Err(format!("songs {:?}", after.songs));
    }
    let splits = splits::scan(root).findings;
    let folders: Vec<health::Finding> =
        health::scan(root).findings.into_iter().filter(|f| f.kind != health::Kind::MixedQuality).collect();
    if splits.is_empty() && folders.is_empty() {
        return Err("nothing listed".into());
    }
    let blocked = splits.iter().all(|f| f.blocked == Some(splits::Blocked::Crowded))
        && folders.iter().all(|f| health::is_crowded(root, f));
    if blocked { Ok(()) } else { Err(format!("still listed: {:?}", after.listed)) }
}

/// One album, or left blocked; never one album with two songs at one place unless a copy
/// already numbered them so (`crowded_in`).
fn ended(root: &Path, first: &[usize], later: &[usize], crowded_in: bool, how: Ended) -> Result<Ended, String> {
    let how = match one_album(root, first, later) {
        Ok(()) => how,
        Err(why) => {
            left_blocked(root, first, later).map_err(|_| why)?;
            Ended::Blocked
        }
    };
    if !crowded_in {
        crowded_albums(root)?;
    }
    Ok(how)
}

/// The first half in a library, and the rest staged.
fn set_up(
    place: Place,
    half: &Copy,
    rest: &Copy,
    first: &[usize],
    later: &[usize],
) -> (TempDir, TempDir, Vec<StagedTrack>) {
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    match place {
        Place::Imported => first_half(root.path(), staging.path(), half, first),
        Place::Named(folder) => {
            half.stage(&root.path().join(folder), first);
        }
    }
    let staged = rest.stage(&staging.path().join("rest"), later);
    (root, staging, staged)
}

/// Whether the library is the one album, every song once, nothing listed.
fn one_album(root: &Path, first: &[usize], later: &[usize]) -> Result<(), String> {
    let after = outcome(root);
    let all: BTreeSet<usize> = first.iter().chain(later).copied().collect();
    if after.albums.len() != 1 {
        return Err(format!("{} albums: {:?}", after.albums.len(), after.albums));
    }
    if after.songs != keys(&all.into_iter().collect::<Vec<_>>()) {
        return Err(format!("songs {:?}", after.songs));
    }
    if !after.listed.is_empty() {
        return Err(format!("still listed: {:?}", after.listed));
    }
    Ok(())
}

/// Run one case: the first half, the rest by `path`, Fix all. Every case is one album in
/// the end: by itself, or once someone said so where delune asks. A rest held in Review
/// must join the half when "Join" is pressed; imported as its own album instead, Fix all
/// leaves it unless sure, and Split albums lists it with a Fix that makes it one album.
/// Where Split albums asks which name to keep, the half's is picked.
fn run(path: &Way, place: Place, half: &Copy, rest: &Copy, first: &[usize], later: &[usize]) -> Result<Ended, String> {
    KEEP.with(|k| *k.borrow_mut() = Some(half.album.clone()));
    let ended = run_keeping(path, place, half, rest, first, later);
    KEEP.with(|k| *k.borrow_mut() = None);
    ended
}

fn run_keeping(
    path: &Way,
    place: Place,
    half: &Copy,
    rest: &Copy,
    first: &[usize],
    later: &[usize],
) -> Result<Ended, String> {
    let crowded_in = [half, rest].iter().any(|c| c.numbers == Numbers::AllOne);
    let (root, _staging, staged) = set_up(place, half, rest, first, later);
    let root = root.path();
    let (context, unsure) = context_for(root, path, &staged, half, None);
    let Some(folder) = unsure else {
        let before = library(root);
        match import(root, &staged, &context) {
            // Held in Review, blocked: joined, two songs would share a track.
            Err(e) if e == import::CROWDED => {
                return if library(root) == before {
                    Ok(Ended::Blocked)
                } else {
                    Err("refused, but the library changed".into())
                };
            }
            Err(e) => return Err(format!("the import failed: {e}")),
            Ok(_) => {}
        }
        fix_all(root).map_err(|e| format!("the fix failed: {e}"))?;
        let how = if outcome(root).albums.len() > 1 && press(root)? > 0 { Ended::Pressed } else { Ended::ByItself };
        return ended(root, first, later, crowded_in, how);
    };
    if let Some(existing) = &context.existing {
        return Err(format!("held in Review for {folder}, but joins {}", existing.folder));
    }
    if path.target {
        return Err("aimed at the album, yet held in Review".to_owned());
    }
    // In Review: "Join it to <folder>".
    let (joined, still) = context_for(root, path, &staged, half, Some(&folder));
    if still.is_some() || joined.existing.as_ref().map(|e| e.folder.as_str()) != Some(folder.as_str()) {
        return Err(format!("\"Join it to {folder}\" joined {:?}", joined.existing.map(|e| e.folder)));
    }
    let before = library(root);
    match import(root, &staged, &joined) {
        // "Join" is blocked: joined, two songs would share a track.
        Err(e) if e == import::CROWDED => {
            if library(root) != before {
                return Err("\"Join\" refused, but the library changed".into());
            }
        }
        Err(e) => return Err(format!("the joined import failed: {e}")),
        Ok(_) => {
            fix_all(root).map_err(|e| format!("the fix failed: {e}"))?;
            one_album(root, first, later).map_err(|e| format!("joined in Review: {e}"))?;
            if !crowded_in {
                crowded_albums(root).map_err(|e| format!("joined in Review: {e}"))?;
            }
        }
    }
    // Or "Import as its own album", and later Split albums.
    let (root, _staging, staged) = set_up(place, half, rest, first, later);
    let root = root.path();
    let (own, _) = context_for(root, path, &staged, half, None);
    let before = library(root).len();
    match import(root, &staged, &own) {
        // The naming template puts it in the half's folder: refused, nothing changed.
        Err(e) if e.contains("already holds another album") => {
            return if library(root).len() == before {
                Ok(Ended::Pressed)
            } else {
                Err("refused, but the library changed".into())
            };
        }
        Err(e) => return Err(format!("the import failed: {e}")),
        Ok(_) => {}
    }
    fix_all(root).map_err(|e| format!("the fix failed: {e}"))?;
    if outcome(root).albums.len() > 1 {
        press(root)?;
    }
    ended(root, first, later, crowded_in, Ended::Pressed).map_err(|e| format!("its own album, then Fix: {e}"))
}

/// Each way the copy the rest comes from may differ from the first half's.
fn variants() -> Vec<(&'static str, Copy)> {
    let first = Copy::first();
    let with = |change: &dyn Fn(&mut Copy)| {
        let mut c = first.clone();
        change(&mut c);
        c
    };
    vec![
        ("the same tags", first.clone()),
        ("another year", with(&|c| (c.year, c.date) = (Some("2008".into()), Some("2008-03-01".into())))),
        ("another date, same year", with(&|c| c.date = Some("1998-11-02".into()))),
        ("no year at all", with(&|c| (c.year, c.date) = (None, None))),
        ("a release id", with(&|c| c.release = Some("22222222-bbbb-4bbb-8bbb-222222222222".into()))),
        (
            "a release id and another year",
            with(&|c| {
                c.release = Some("33333333-cccc-4ccc-8ccc-333333333333".into());
                c.year = Some("2011".into());
            }),
        ),
        ("an edition", with(&|c| c.version = Some("Deluxe".into()))),
        ("(Deluxe Edition)", with(&|c| c.album = "Glass Orchard (Deluxe Edition)".into())),
        ("(Remastered)", with(&|c| c.album = "Glass Orchard (Remastered)".into())),
        ("[Bonus Tracks]", with(&|c| c.album = "Glass Orchard [Bonus Tracks]".into())),
        ("- 2011 Remaster", with(&|c| c.album = "Glass Orchard - 2011 Remaster".into())),
        (
            "(20th Anniversary Edition), 2018",
            with(&|c| {
                c.album = "Glass Orchard (20th Anniversary Edition)".into();
                c.year = Some("2018".into());
                c.date = Some("2018".into());
            }),
        ),
        ("[24-96]", with(&|c| (c.album, c.bits, c.rate) = ("Glass Orchard [24-96]".into(), 24, 96_000))),
        ("[24bit]", with(&|c| c.album = "Glass Orchard [24bit]".into())),
        ("- 24-192", with(&|c| c.album = "Glass Orchard - 24-192".into())),
        ("FLAC", with(&|c| c.album = "Glass Orchard FLAC".into())),
        ("[FLAC]", with(&|c| c.album = "Glass Orchard [FLAC]".into())),
        ("(Hi-Res)", with(&|c| c.album = "Glass Orchard (Hi-Res)".into())),
        ("MP3 320", with(&|c| c.album = "Glass Orchard MP3 320".into())),
        ("[MP3 V0]", with(&|c| c.album = "Glass Orchard [MP3 V0]".into())),
        ("- WEB", with(&|c| c.album = "Glass Orchard - WEB".into())),
        ("- Vinyl rip", with(&|c| c.album = "Glass Orchard - Vinyl rip".into())),
        (
            "[FLAC], another year",
            with(&|c| {
                c.album = "Glass Orchard [FLAC]".into();
                (c.year, c.date) = (Some("2008".into()), Some("2008".into()));
            }),
        ),
        ("album in capitals", with(&|c| c.album = "GLASS ORCHARD".into())),
        ("album with punctuation", with(&|c| c.album = "Glass Orchard!".into())),
        ("album with accents", with(&|c| c.album = "Glåss Orchard".into())),
        ("\"The\" in the album artist", with(&|c| c.album_artist = Some("The Velvet Harbor".into()))),
        ("album artist in capitals", with(&|c| c.album_artist = Some("VELVET HARBOR".into()))),
        ("no album artist", with(&|c| c.album_artist = None)),
        ("guests in the artist", with(&|c| c.guests = true)),
        (
            "guests and no album artist",
            with(&|c| {
                c.guests = true;
                c.album_artist = None;
            }),
        ),
        ("no track numbers", with(&|c| c.numbers = Numbers::Missing)),
        ("numbered from 1", with(&|c| c.numbers = Numbers::FromOne)),
        ("every track number 1", with(&|c| c.numbers = Numbers::AllOne)),
        ("numbered from 1, no track total", with(&|c| (c.numbers, c.total) = (Numbers::FromOne, None))),
        ("numbered from 1 of 6", with(&|c| (c.numbers, c.total) = (Numbers::FromOne, Some(6)))),
        ("a disc number", with(&|c| c.disc = Some(1))),
        ("no titles", with(&|c| c.titles = Titles::Missing)),
        ("titles in capitals", with(&|c| c.titles = Titles::Upper)),
        ("titles punctuated", with(&|c| c.titles = Titles::Punctuated)),
        ("hi-res", with(&|c| (c.bits, c.rate) = (24, 96_000))),
        (
            "another year, no track totals",
            with(&|c| {
                c.year = Some("2008".into());
                c.total = None;
            }),
        ),
        (
            "another year, another track total",
            with(&|c| {
                c.year = Some("2008".into());
                c.total = Some(14);
            }),
        ),
        (
            "another year, no numbers, no album artist",
            with(&|c| {
                c.year = Some("2008".into());
                c.numbers = Numbers::Missing;
                c.album_artist = None;
            }),
        ),
    ]
}

/// What the rest is: the other songs, or those and one the library has too, or the
/// whole album again from the other copy.
fn rests() -> Vec<(&'static str, Vec<usize>, Vec<usize>)> {
    vec![
        ("the rest", (0..6).collect(), (6..12).collect()),
        ("the rest and one song again", (0..6).collect(), (5..12).collect()),
        ("two songs, then the rest", vec![0, 6], vec![1, 2, 3, 4, 5, 7, 8, 9, 10, 11]),
        ("the rest and two songs again", (0..6).collect(), (4..12).collect()),
    ]
}

/// One case of the grid.
struct Case {
    name: String,
    path: Way,
    place: Place,
    half: Copy,
    rest: Copy,
    first: Vec<usize>,
    later: Vec<usize>,
}

/// Run every case, a few at once, and fail with every one that went wrong. The cases that
/// needed someone to press.
fn run_all(cases: &[Case]) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(4, usize::from).clamp(2, 8);
    let failures = std::sync::Mutex::new(Vec::new());
    let pressed = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(c) = cases.get(i) else { break };
                    match run(&c.path, c.place, &c.half, &c.rest, &c.first, &c.later) {
                        Ok(Ended::ByItself) => {}
                        Ok(Ended::Pressed) => pressed.lock().unwrap().push(c.name.clone()),
                        // Only a copy numbered as if it were the whole album, or all 1,
                        // may leave the order unknown.
                        Ok(Ended::Blocked)
                            if [c.half.numbers, c.rest.numbers]
                                .iter()
                                .any(|n| matches!(n, Numbers::FromOne | Numbers::AllOne)) => {}
                        Ok(Ended::Blocked) => failures.lock().unwrap().push(format!("{}: left blocked", c.name)),
                        Err(why) => failures.lock().unwrap().push(format!("{}: {why}", c.name)),
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    report(&failures, cases.len());
    let mut pressed = pressed.into_inner().unwrap();
    pressed.sort();
    pressed
}

fn report(failures: &[String], cases: usize) {
    assert!(failures.is_empty(), "{} of {cases} cases failed:\n{}", failures.len(), failures.join("\n"));
}

/// Every way in, every way the tags differ, each kind of rest.
#[test]
fn half_and_the_rest_by_every_path_and_tag_difference() {
    let mut cases = Vec::new();
    for path in PATHS {
        for (variant, copy) in variants() {
            for (rest, first, later) in rests() {
                let name = format!("{} / {variant} / {rest}", path.name);
                cases.push(Case {
                    name,
                    path,
                    place: Place::Imported,
                    half: Copy::first(),
                    rest: copy.clone(),
                    first,
                    later,
                });
            }
        }
    }
    assert!(cases.len() > 1300);
    let pressed = run_all(&cases);
    // Copies that agree never ask; some that can't be told from another album do.
    assert!(pressed.iter().all(|c| !c.contains("/ the same tags /")), "{pressed:#?}");
    assert!(pressed.iter().any(|c| c.contains("another year, no track totals")), "{pressed:#?}");
}

/// The case the owner hit, as Soulseek rips often are: no track totals on either copy.
#[test]
fn half_and_the_rest_without_track_totals() {
    let half = Copy { total: None, ..Copy::first() };
    let mut cases = Vec::new();
    for path in PATHS {
        for (variant, copy) in variants() {
            for (rest, first, later) in rests().into_iter().take(2) {
                let name = format!("{} / {variant} / {rest}", path.name);
                let rest_copy = Copy { total: None, ..copy.clone() };
                cases.push(Case {
                    name,
                    path,
                    place: Place::Imported,
                    half: half.clone(),
                    rest: rest_copy,
                    first,
                    later,
                });
            }
        }
    }
    let pressed = run_all(&cases);
    assert!(pressed.iter().any(|c| c.starts_with("Soulseek search / another year / the rest")), "{pressed:#?}");
}

/// The first half in a folder named by hand.
#[test]
fn half_in_a_folder_named_by_hand() {
    let places = [
        Place::Named("Velvet Harbor/Glass Orchard"),
        Place::Named("Velvet Harbor/Glass Orchard (1998) [FLAC 16-44]"),
        Place::Named("The Velvet Harbor/1998 - Glass Orchard"),
        Place::Named("Velvet Harbor/Glass Orchard (Deluxe Edition)"),
    ];
    let mut cases = Vec::new();
    for path in PATHS {
        for place in places {
            for (variant, copy) in variants().into_iter().filter(|(v, _)| {
                ["the same tags", "another year", "a release id", "(Deluxe Edition)", "no album artist"].contains(v)
            }) {
                for (rest, first, later) in rests().into_iter().take(2) {
                    let name = format!("{} / {place:?} / {variant} / {rest}", path.name);
                    cases.push(Case { name, path, place, half: Copy::first(), rest: copy.clone(), first, later });
                }
            }
        }
    }
    run_all(&cases);
}

/// The first half tagged in an odd way itself.
#[test]
fn an_odd_first_half_and_a_tidy_rest() {
    let mut cases = Vec::new();
    for path in PATHS {
        for (variant, odd) in variants() {
            for (rest, first, later) in rests().into_iter().take(2) {
                let name = format!("{} / half with {variant} / {rest}", path.name);
                cases.push(Case {
                    name,
                    path,
                    place: Place::Imported,
                    half: odd.clone(),
                    rest: Copy::first(),
                    first,
                    later,
                });
            }
        }
    }
    run_all(&cases);
}

/// A compilation: half with "Various Artists" as the album artist, the rest without one.
#[test]
fn half_a_compilation_and_the_rest() {
    let half = Copy {
        album: "Night Drive Tapes".into(),
        album_artist: Some("Various Artists".into()),
        various: true,
        ..Copy::first()
    };
    let rests_ = [
        ("the same tags", half.clone()),
        ("no album artist", Copy { album_artist: None, ..half.clone() }),
        ("\"VA\"", Copy { album_artist: Some("VA".into()), ..half.clone() }),
        ("another year", Copy { year: Some("2008".into()), date: Some("2008".into()), ..half.clone() }),
    ];
    let mut cases = Vec::new();
    for path in PATHS {
        for (variant, rest_copy) in &rests_ {
            for (rest, first, later) in rests().into_iter().take(2) {
                let name = format!("{} / {variant} / {rest}", path.name);
                cases.push(Case {
                    name,
                    path,
                    place: Place::Imported,
                    half: half.clone(),
                    rest: rest_copy.clone(),
                    first,
                    later,
                });
            }
        }
    }
    run_all(&cases);
}

/// One album in the library and another download of its name: the case, the library's
/// copy and its songs, the download and its songs, and whether nothing shows it's another
/// album, so it waits in Review.
type Other = (&'static str, Copy, Vec<usize>, Copy, Vec<usize>, Review);

/// Whether a download waits in Review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Review {
    No,
    Yes,
    /// Where the way in names the library's album (Navidrome knows it): another album of
    /// a name that close may be it.
    Named,
}

impl Review {
    fn expected(self, path: &Way) -> bool {
        match self {
            Self::No => false,
            Self::Yes => true,
            Self::Named => path.known,
        }
    }
}

/// Whole other editions, and other albums of the same name.
fn other_albums() -> Vec<Other> {
    let mut all = other_editions();
    all.extend(albums_of_one_name());
    all.extend(reissues());
    all
}

/// A 2004 reissue of the 1998 album, each its own release, with the same songs.
fn reissues() -> Vec<Other> {
    let first = Copy::first();
    let whole: Vec<usize> = (0..12).collect();
    vec![
        (
            "a 2004 reissue of the 1998 album, its own release, the same songs",
            Copy { release: Some("77777777-aaaa-4aaa-8aaa-777777777777".into()), ..first.clone() },
            whole.clone(),
            Copy {
                year: Some("2004".into()),
                date: Some("2004".into()),
                release: Some("88888888-bbbb-4bbb-8bbb-888888888888".into()),
                ..first.clone()
            },
            whole.clone(),
            Review::No,
        ),
        (
            "a 24-bit 2004 reissue of the 1998 album, its own release, the same songs",
            Copy { release: Some("77777777-aaaa-4aaa-8aaa-777777777777".into()), ..first.clone() },
            whole.clone(),
            Copy {
                year: Some("2004".into()),
                date: Some("2004".into()),
                release: Some("88888888-bbbb-4bbb-8bbb-888888888888".into()),
                bits: 24,
                rate: 96_000,
                ..first.clone()
            },
            whole.clone(),
            Review::No,
        ),
    ]
}

/// Whole other editions of the album.
fn other_editions() -> Vec<Other> {
    let first = Copy::first();
    let whole: Vec<usize> = (0..12).collect();
    let year = |y: &str| (Some(y.to_owned()), Some(y.to_owned()));
    vec![
        (
            "a 2008 hi-res reissue",
            first.clone(),
            whole.clone(),
            Copy {
                album: "Glass Orchard [24-96]".into(),
                year: year("2008").0,
                date: year("2008").1,
                bits: 24,
                rate: 96_000,
                ..first.clone()
            },
            whole.clone(),
            Review::No,
        ),
        (
            "a 2008 reissue",
            first.clone(),
            whole.clone(),
            Copy { year: year("2008").0, date: year("2008").1, ..first.clone() },
            whole.clone(),
            Review::No,
        ),
        (
            "a deluxe edition with bonus songs",
            first.clone(),
            whole.clone(),
            Copy {
                album: "Glass Orchard (Deluxe Edition)".into(),
                year: Some("2010".into()),
                date: Some("2010".into()),
                ..first.clone()
            },
            (0..14).collect(),
            Review::No,
        ),
        (
            "a remaster with its own release id",
            first.clone(),
            whole.clone(),
            Copy {
                titles: Titles::Punctuated,
                release: Some("44444444-dddd-4ddd-8ddd-444444444444".into()),
                year: Some("2011".into()),
                date: Some("2011".into()),
                ..first.clone()
            },
            whole.clone(),
            Review::No,
        ),
        (
            "an edition tagged as one",
            first.clone(),
            whole.clone(),
            Copy {
                version: Some("2011 Remaster".into()),
                year: Some("2011".into()),
                date: Some("2011".into()),
                ..first.clone()
            },
            whole.clone(),
            Review::No,
        ),
    ]
}

/// Other albums of the same name.
fn albums_of_one_name() -> Vec<Other> {
    let first = Copy::first();
    let whole: Vec<usize> = (0..12).collect();
    let other: Vec<usize> = (100..111).collect();
    let year = |y: &str| (Some(y.to_owned()), Some(y.to_owned()));
    let self_titled = |y: &str, total| {
        let (year, date) = year(y);
        Copy { album: ARTIST.into(), year, date, total: Some(total), ..first.clone() }
    };
    // Another album numbers its own songs from 1.
    let self_titled_other = |y: Option<&str>, numbers| Copy {
        album: ARTIST.into(),
        year: y.map(str::to_owned),
        date: y.map(str::to_owned),
        total: None,
        numbers,
        ..first.clone()
    };
    let named = |y: &str, release: Option<&str>| {
        let (year, date) = year(y);
        Copy {
            year,
            date,
            release: release.map(str::to_owned),
            total: Some(11),
            numbers: Numbers::FromOne,
            ..first.clone()
        }
    };
    vec![
        (
            "self-titled albums from 1994 and 2008",
            self_titled("1994", 12),
            whole.clone(),
            Copy { numbers: Numbers::FromOne, ..self_titled("2008", 11) },
            other.clone(),
            Review::No,
        ),
        (
            "half the 1994 self-titled album, the whole 2008 one",
            self_titled("1994", 12),
            (0..6).collect(),
            Copy { numbers: Numbers::FromOne, ..self_titled("2008", 11) },
            other.clone(),
            Review::No,
        ),
        (
            "the same name used again in 2015",
            named("1998", None),
            (100..111).collect(),
            Copy { total: Some(12), numbers: Numbers::Tagged, ..named("2015", None) },
            whole.clone(),
            Review::No,
        ),
        (
            "two albums of one name, each its own release",
            Copy {
                numbers: Numbers::Tagged,
                total: Some(12),
                ..named("2001", Some("55555555-eeee-4eee-8eee-555555555555"))
            },
            whole.clone(),
            named("2001", Some("66666666-ffff-4fff-8fff-666666666666")),
            other.clone(),
            Review::No,
        ),
        (
            "an album called Glass Orchard 2",
            first.clone(),
            whole.clone(),
            Copy { album: "Glass Orchard 2".into(), ..named("2001", None) },
            other.clone(),
            Review::No,
        ),
        (
            "the 1994 self-titled album, another of its name with no year or release id",
            self_titled("1994", 12),
            whole.clone(),
            self_titled_other(None, Numbers::FromOne),
            other.clone(),
            Review::No,
        ),
        (
            "the 1994 self-titled album, another with no year, release id or numbers",
            self_titled("1994", 12),
            whole.clone(),
            self_titled_other(None, Numbers::Missing),
            other.clone(),
            Review::Yes,
        ),
        (
            "half the 1994 self-titled album, another with no year, release id or numbers",
            self_titled("1994", 12),
            (0..6).collect(),
            self_titled_other(None, Numbers::Missing),
            other.clone(),
            Review::Yes,
        ),
    ]
}

/// Albums whose names differ by a number, a volume, a part or a title's own disc word:
/// never one album. Where the way in names the library's album, Review asks.
fn other_titles() -> Vec<Other> {
    let first = Copy::first();
    let whole: Vec<usize> = (0..12).collect();
    let other: Vec<usize> = (100..111).collect();
    let named = |y: &str, release: Option<&str>| Copy {
        year: Some(y.to_owned()),
        date: Some(y.to_owned()),
        release: release.map(str::to_owned),
        total: Some(11),
        numbers: Numbers::FromOne,
        ..first.clone()
    };
    vec![
        (
            "Vol. 1 and Vol. 2",
            Copy { album: "Glass Orchard Vol. 1".into(), ..first.clone() },
            whole.clone(),
            Copy { album: "Glass Orchard Vol. 2".into(), ..named("1998", None) },
            other.clone(),
            Review::Named,
        ),
        (
            "Part I and Part II",
            Copy { album: "Glass Orchard Part I".into(), ..first.clone() },
            whole.clone(),
            Copy { album: "Glass Orchard Part II".into(), ..named("1998", None) },
            other.clone(),
            Review::Named,
        ),
        (
            "Vol. 1 CD1 and Vol. 2 CD1",
            Copy { album: "Glass Orchard Vol. 1 CD1".into(), ..first.clone() },
            whole.clone(),
            Copy { album: "Glass Orchard Vol. 2 CD1".into(), ..named("1998", None) },
            other.clone(),
            Review::Named,
        ),
        (
            "Inferno and Disco Inferno",
            Copy { album: "Inferno".into(), ..first.clone() },
            whole.clone(),
            Copy { album: "Disco Inferno".into(), ..named("1998", None) },
            other.clone(),
            Review::Named,
        ),
        (
            "Glass Orchard and Glass Orchard Disco",
            first.clone(),
            whole.clone(),
            Copy { album: "Glass Orchard Disco".into(), ..named("1998", None) },
            other.clone(),
            Review::Named,
        ),
        (
            "Baby Sessions and CD Baby Sessions",
            Copy { album: "Baby Sessions".into(), ..first.clone() },
            whole.clone(),
            Copy { album: "CD Baby Sessions".into(), ..named("1998", None) },
            other.clone(),
            Review::Named,
        ),
    ]
}

/// Other albums whose names only look like discs or notes of the library's stay two.
#[test]
fn other_titles_stay_two() {
    stay_two(&other_titles());
}

/// Two whole, different editions of one album stay two albums, by every way in that
/// isn't aimed at the library's, and so do two different albums of one name (an artist's
/// self-titled albums, a name used again years later): nothing moves, nothing goes, and
/// nothing is listed but, where nothing shows which it is, a Fix for someone to press.
#[test]
fn two_whole_editions_stay_two() {
    stay_two(&other_albums());
}

/// Each of `cases` stays two albums, held in Review exactly where it says.
fn stay_two(cases: &[Other]) {
    let mut failures = Vec::new();
    let mut count = 0;
    for path in PATHS.iter().filter(|p| !p.target) {
        for (name, library_copy, held, download, songs, review) in cases {
            count += 1;
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            first_half(root.path(), staging.path(), library_copy, held);
            let staged = download.stage(&staging.path().join("rest"), songs);
            let (context, unsure) = context_for(root.path(), path, &staged, library_copy, None);
            if context.existing.is_some() {
                failures.push(format!("{} / {name}: joined the library's album", path.name));
                continue;
            }
            if unsure.is_some() != review.expected(path) {
                failures.push(format!("{} / {name}: held in Review {unsure:?}, expected {review:?}", path.name));
            }
            // "Import as its own album".
            match import(root.path(), &staged, &context) {
                // Two albums the naming template puts in one folder: the second is
                // refused, and the library's is left as it was.
                Err(e) if e.contains("already holds another album") => {
                    if library(root.path()).len() != held.len() {
                        failures.push(format!("{} / {name}: refused, but the library changed", path.name));
                    }
                    continue;
                }
                Err(e) => {
                    failures.push(format!("{} / {name}: the import failed: {e}", path.name));
                    continue;
                }
                Ok(_) => {}
            }
            fix_all(root.path()).unwrap();
            let after = outcome(root.path());
            let files = library(root.path()).len();
            // Listed as maybe one album is fine: it's left for someone to say.
            let listed: Vec<&String> = after.listed.iter().filter(|l| !l.ends_with("asks true")).collect();
            if after.albums.len() != 2 || files != held.len() + songs.len() || !listed.is_empty() {
                failures.push(format!(
                    "{} / {name}: {} albums, {files} files, {:?}",
                    path.name,
                    after.albums.len(),
                    after.listed
                ));
            }
        }
    }
    report(&failures, count);
}

/// Every change the fixes made, undone newest first, as Recent changes would.
fn undo_everything(root: &Path) {
    for batch in trash::batches(root) {
        crate::tidy::undo(root, &batch.id).unwrap();
    }
}

/// Each track's file, album name, disc, track and track total, for telling Undo put
/// everything back, or that a fix changed nothing.
type Snapshot = Vec<(PathBuf, Option<String>, Option<u32>, Option<u32>, Option<u32>)>;

fn snapshot(root: &Path) -> Snapshot {
    library(root)
        .into_iter()
        .map(|p| {
            let read = album_tags::read(&p).ok();
            let album = read.as_ref().and_then(|r| r.values.get(&album_tags::Field::Album)?.first().cloned());
            let (disc, track, total) = read.map_or((None, None, None), |r| (r.disc, r.track, r.track_total));
            (p.strip_prefix(root).unwrap().to_path_buf(), album, disc, track, total)
        })
        .collect()
}

/// Half an album imported as delune would, then the rest from an untargeted search
/// (a Soulseek search, not aimed at the album) whose copy spells the album another way.
/// The import puts it in a folder of its own; Fix all, or Fix in Split albums where it
/// asks, makes it one album under the first half's spelling (delune's record says it
/// was imported first), and Undo puts it back.
#[test]
fn half_and_the_rest_spelt_another_way() {
    let mut failures = Vec::new();
    let mut cases = 0;
    let numbers = [Numbers::Tagged, Numbers::FromOne];
    for spelt in ["Glass Orchrd", "Glass Orhcard", "Glass Orchardd", "Glass Ochard", "glass orchrd"] {
        for (rest_name, first, later) in rests() {
            for &rest_numbers in &numbers {
                cases += 1;
                let half = Copy::first();
                // Numbered from 1 of nothing said: the half "of 12" shows the rest comes after.
                let total = if rest_numbers == Numbers::FromOne { None } else { Some(12) };
                let rest = Copy { album: spelt.into(), numbers: rest_numbers, total, ..Copy::first() };
                // Only the six other songs, numbered 1 to 6, plainly carry on from the half.
                let clear = rest_numbers == Numbers::Tagged || rest_name == "the rest";
                let root = tempfile::tempdir().unwrap();
                let staging = tempfile::tempdir().unwrap();
                let result = (|| -> Result<(), String> {
                    let root = root.path();
                    IMPORTS.with(|i| i.borrow_mut().clear());
                    first_half(root, staging.path(), &half, &first);
                    record_imports(root, 1_000);
                    let staged = rest.stage(&staging.path().join("rest"), &later);
                    import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
                    record_imports(root, 2_000);
                    let folders: BTreeSet<PathBuf> =
                        library(root).iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
                    if folders.len() != 2 {
                        return Err(format!("imported into {} folders", folders.len()));
                    }
                    let before = snapshot(root);
                    fix_all(root)?;
                    if outcome(root).albums.len() > 1 && press(root)? == 0 {
                        if !clear {
                            return left_blocked(root, &first, &later);
                        }
                        return Err(format!("two albums, and nothing to press: {:?}", outcome(root)));
                    }
                    one_album(root, &first, &later)?;
                    crowded_albums(root)?;
                    let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
                    // Neither names a release: the half delune imported first, however many
                    // tracks the rest has.
                    let want = ALBUM;
                    if names != BTreeSet::from([Some(want.to_owned())]) {
                        return Err(format!("ends as {names:?}"));
                    }
                    undo_everything(root);
                    if snapshot(root) != before {
                        return Err("Undo didn't put it back".into());
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    failures.push(format!("{spelt:?}, {rest_name}, {rest_numbers:?}: {e}"));
                }
            }
        }
    }
    report(&failures, cases);
}

/// The same flow with another album that's only a letter or a number away: it stays
/// two albums, and Split albums doesn't offer to make it one.
#[test]
fn half_and_another_album_a_letter_away_stay_two() {
    let mut failures = Vec::new();
    let pairs: [(&str, &str, Option<&str>, Option<&str>); 9] = [
        ("Glass Orchard Vol. 1", "Glass Orchard Vol. 2", None, None),
        ("Glass Orchard Vol. 2", "Glass Orchard Vol. 3", None, None),
        ("Glass Orchard I", "Glass Orchard II", None, None),
        ("Glass Orchard II", "Glass Orchard III", None, None),
        ("Glass Orchard Part 1", "Glass Orchard Part 2", None, None),
        ("Night Life", "Night Lite", None, None),
        ("Hollow Man", "Hollow Men", None, None),
        ("Glass Orchard", "Glass Orchrd", Some("2003"), None),
        ("Glass Orchard", "Glass Orchrd", None, Some("Kite Union")),
    ];
    for (album, other, year, artist) in pairs {
        let half = Copy { album: album.into(), ..Copy::first() };
        let mut rest = Copy { album: other.into(), ..Copy::first() };
        if let Some(y) = year {
            (rest.year, rest.date) = (Some(y.into()), Some(y.into()));
        }
        if let Some(a) = artist {
            (rest.album_artist, rest.artist) = (Some(a.into()), a.into());
        }
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let result = (|| -> Result<(), String> {
            let root = root.path();
            let (first, later): (Vec<usize>, Vec<usize>) = ((0..6).collect(), (6..12).collect());
            first_half(root, staging.path(), &half, &first);
            let staged = rest.stage(&staging.path().join("rest"), &later);
            import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
            fix_all(root)?;
            let after = outcome(root);
            if after.albums.len() != 2 {
                return Err(format!("{} albums", after.albums.len()));
            }
            let offered: Vec<_> = splits::scan(root).findings.into_iter().map(|f| f.folders).collect();
            if !offered.is_empty() {
                return Err(format!("Split albums offers {offered:?}"));
            }
            Ok(())
        })();
        if let Err(e) = result {
            failures.push(format!("{album:?} and {other:?}: {e}"));
        }
    }
    report(&failures, pairs.len());
}

const RELEASE: &str = "5f0c1b2a-0000-4000-8000-00000000c0de";

fn release_ids(root: &Path) -> BTreeSet<Option<String>> {
    library(root)
        .iter()
        .map(|p| album_tags::read(p).ok().and_then(|r| r.values.get(&album_tags::Field::ReleaseId)?.first().cloned()))
        .collect()
}

/// The first half, then the rest untargeted and spelt another way, Fix all, and a press
/// where Split albums asks. `Ok(asked)` when it ends as one album spelt `want`, every
/// track naming `release` (when one does), every song once, and Undo puts it back.
fn spelt_case(half: &Copy, rest: &Copy, first: &[usize], later: &[usize], want: &str) -> Result<bool, String> {
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let root = root.path();
    IMPORTS.with(|i| i.borrow_mut().clear());
    first_half(root, staging.path(), half, first);
    record_imports(root, 1_000);
    let staged = rest.stage(&staging.path().join("rest"), later);
    import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
    record_imports(root, 2_000);
    let before = snapshot(root);
    let ids_before = release_ids(root);
    fix_all(root)?;
    let asked = outcome(root).albums.len() > 1;
    if asked && press(root)? == 0 {
        return Err(format!("two albums, and nothing to press: {:?}", outcome(root)));
    }
    one_album(root, first, later)?;
    let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
    if names != BTreeSet::from([Some(want.to_owned())]) {
        return Err(format!("ends as {names:?}"));
    }
    let id = ids_before.iter().flatten().next().cloned();
    if id.is_some() && release_ids(root) != BTreeSet::from([id.clone()]) {
        return Err(format!("release ids now {:?}", release_ids(root)));
    }
    undo_everything(root);
    if snapshot(root) != before || release_ids(root) != ids_before {
        return Err("Undo didn't put it back".into());
    }
    Ok(asked)
}

/// The side a MusicBrainz release names wins, however many tracks the other has, and no
/// track loses its release id.
#[test]
fn the_side_a_release_names_wins_and_keeps_its_id() {
    let mut failures = Vec::new();
    let mut cases = 0;
    // The judge's 3+9, 2+10 and 6+7 (one song in both), and more.
    let splits: [(Vec<usize>, Vec<usize>); 5] = [
        ((0..3).collect(), (3..12).collect()),
        ((0..2).collect(), (2..12).collect()),
        ((0..6).collect(), (5..12).collect()),
        ((0..6).collect(), (6..12).collect()),
        ((0..4).collect(), (3..12).collect()),
    ];
    for spelt in ["Glass Orchrd", "Glass Orhcard"] {
        for (first, later) in &splits {
            for released_half in [true, false] {
                cases += 1;
                let mut half = Copy::first();
                let mut rest = Copy { album: spelt.into(), ..Copy::first() };
                let want = if released_half {
                    half.release = Some(RELEASE.into());
                    ALBUM
                } else {
                    rest.release = Some(RELEASE.into());
                    spelt
                };
                if let Err(e) = spelt_case(&half, &rest, first, later, want) {
                    failures.push(format!(
                        "{spelt:?}, {}+{}, release on the half {released_half}: {e}",
                        first.len(),
                        later.len()
                    ));
                }
            }
        }
    }
    report(&failures, cases);
}

/// The rest names no year: maybe one album, so Split albums asks, never Fix all.
#[test]
fn a_rest_without_a_year_is_asked_about() {
    let mut failures = Vec::new();
    let mut cases = 0;
    for spelt in ["Glass Orchrd", "Glass Orhcard", "Glass Orchardd"] {
        for (rest_name, first, later) in rests() {
            for year_on_half in [true, false] {
                cases += 1;
                let mut half = Copy::first();
                let mut rest = Copy { album: spelt.into(), ..Copy::first() };
                let unsaid = if year_on_half { &mut rest } else { &mut half };
                (unsaid.year, unsaid.date) = (None, None);
                match spelt_case(&half, &rest, &first, &later, ALBUM) {
                    Ok(true) => {}
                    Ok(false) => {
                        failures
                            .push(format!("{spelt:?}, {rest_name}, year on half {year_on_half}: Fix all joined it"));
                    }
                    Err(e) => failures.push(format!("{spelt:?}, {rest_name}, year on half {year_on_half}: {e}")),
                }
            }
        }
    }
    report(&failures, cases);
}

/// Another album a letter or number away, one side without a year: never offered.
#[test]
fn another_album_without_a_year_is_not_offered() {
    let mut failures = Vec::new();
    let pairs = [
        ("Glass Orchard Vol. 1", "Glass Orchard Vol. 2"),
        ("Glass Orchard I", "Glass Orchard II"),
        ("Glass Orchard Part 1", "Glass Orchard Part 2"),
        ("Glass Orchard Side A", "Glass Orchard Side B"),
        ("Night Life", "Night Lite"),
        ("Hollow Man", "Hollow Men"),
    ];
    for (album, other) in pairs {
        for year_on_half in [true, false] {
            let half = Copy { album: album.into(), ..Copy::first() };
            let mut rest = Copy { album: other.into(), ..Copy::first() };
            let mut half = half;
            let unsaid = if year_on_half { &mut rest } else { &mut half };
            (unsaid.year, unsaid.date) = (None, None);
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let root = root.path();
            let (first, later): (Vec<usize>, Vec<usize>) = ((0..6).collect(), (6..12).collect());
            first_half(root, staging.path(), &half, &first);
            let staged = rest.stage(&staging.path().join("rest"), &later);
            if let Err(e) =
                import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })
            {
                failures.push(format!("{album:?}/{other:?}: import {e}"));
                continue;
            }
            if let Err(e) = fix_all(root) {
                failures.push(format!("{album:?}/{other:?}: fix {e}"));
                continue;
            }
            let offered: Vec<_> = splits::scan(root).findings.into_iter().map(|f| f.folders).collect();
            if outcome(root).albums.len() != 2 || !offered.is_empty() {
                failures.push(format!("{album:?}/{other:?}, year on half {year_on_half}: offered {offered:?}"));
            }
        }
    }
    report(&failures, pairs.len() * 2);
}

const OTHER_RELEASE: &str = "5f0c1b2a-0000-4000-8000-00000000beef";

/// Each side names its own release: two releases, never offered as one, no id touched.
#[test]
fn two_release_ids_are_two_albums() {
    let mut failures = Vec::new();
    let splits_of: [(Vec<usize>, Vec<usize>); 3] = [
        ((0..6).collect(), (6..12).collect()),
        ((0..6).collect(), (5..12).collect()),
        ((0..3).collect(), (3..12).collect()),
    ];
    for (first, later) in &splits_of {
        let half = Copy { release: Some(RELEASE.into()), ..Copy::first() };
        let rest = Copy { album: "Glass Orchrd".into(), release: Some(OTHER_RELEASE.into()), ..Copy::first() };
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let root = root.path();
        let result = (|| -> Result<(), String> {
            first_half(root, staging.path(), &half, first);
            let staged = rest.stage(&staging.path().join("rest"), later);
            import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
            let ids = release_ids(root);
            let offered: Vec<_> = splits::scan(root).findings.into_iter().map(|f| (f.folders, f.asks)).collect();
            if !offered.is_empty() {
                return Err(format!("offered {offered:?}"));
            }
            fix_all(root)?;
            press(root)?;
            if release_ids(root) != ids || outcome(root).albums.len() != 2 {
                return Err(format!("ids now {:?}, {} albums", release_ids(root), outcome(root).albums.len()));
            }
            Ok(())
        })();
        if let Err(e) = result {
            failures.push(format!("{}+{}: {e}", first.len(), later.len()));
        }
    }
    report(&failures, splits_of.len());
}

/// Set every track's modified time in `dir` an hour ahead, as a later tag write would.
fn bump(dir: &Path) {
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    for file in album_tags::audio_in(dir) {
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(later).unwrap();
    }
}

/// A file's modified time says nothing: with delune's record of which came first, the
/// first half wins whatever its files' times; with no record, nothing guesses: the Fix
/// offers both names and keeps the one picked.
#[test]
fn modified_times_never_pick_the_spelling() {
    let mut failures = Vec::new();
    let mut cases = 0;
    let splits_of: Vec<(Vec<usize>, Vec<usize>)> = [(6, 12), (3, 12), (5, 11), (3, 11), (5, 12)]
        .into_iter()
        .map(|(cut, end)| ((0..cut).collect(), (cut..end).collect()))
        .collect();
    for (first, later) in &splits_of {
        // With a record the first import's name stands; without one the owner picks.
        for (recorded, keep) in [(true, None), (false, Some(ALBUM)), (false, Some("Glass Orchrd"))] {
            cases += 1;
            let half = Copy::first();
            let rest = Copy { album: "Glass Orchrd".into(), ..Copy::first() };
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let root = root.path();
            IMPORTS.with(|i| i.borrow_mut().clear());
            KEEP.with(|k| *k.borrow_mut() = keep.map(str::to_owned));
            let result = (|| -> Result<(), String> {
                first_half(root, staging.path(), &half, first);
                if recorded {
                    record_imports(root, 1_000);
                }
                let staged = rest.stage(&staging.path().join("rest"), later);
                import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
                if recorded {
                    record_imports(root, 2_000);
                }
                let half_dir = library(root)
                    .iter()
                    .find(|p| {
                        album_tags::read(p)
                            .ok()
                            .and_then(|r| r.values.get(&album_tags::Field::Album)?.first().cloned())
                            .as_deref()
                            == Some(ALBUM)
                    })
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .ok_or("no half")?;
                bump(&half_dir);
                let offered: Vec<Vec<String>> = split_scan(root).findings.into_iter().map(|f| f.spellings).collect();
                let want_offered: Vec<String> =
                    if recorded { Vec::new() } else { vec![ALBUM.into(), "Glass Orchrd".into()] };
                if offered.len() != 1 || offered[0] != want_offered {
                    return Err(format!("offers names {offered:?}"));
                }
                fix_all(root)?;
                let joined_by_itself = outcome(root).albums.len() == 1;
                if !recorded && joined_by_itself {
                    return Err("joined by Fix all with nothing to go by".into());
                }
                if outcome(root).albums.len() > 1 && press(root)? == 0 {
                    return Err("nothing to press".into());
                }
                one_album(root, first, later)?;
                let want = keep.unwrap_or(ALBUM);
                let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
                if names != BTreeSet::from([Some(want.to_owned())]) {
                    return Err(format!("ends as {names:?}"));
                }
                Ok(())
            })();
            KEEP.with(|k| *k.borrow_mut() = None);
            if let Err(e) = result {
                failures.push(format!("{}+{}, recorded {recorded}, keep {keep:?}: {e}", first.len(), later.len()));
            }
        }
    }
    report(&failures, cases);
}

/// A lone track naming a release, in the half's folder or the rest's, named for the
/// album, the rest's spelling or another album: wherever the fixes put it, its release
/// id isn't lost.
#[test]
fn a_lone_track_keeps_its_release_id() {
    let mut failures = Vec::new();
    let mut cases = 0;
    for (in_rest, numbers) in
        [(false, Numbers::Tagged), (true, Numbers::Tagged), (false, Numbers::FromOne), (true, Numbers::FromOne)]
    {
        for stray_album in ["Glass Orchrd", ALBUM, "Tin Crown"] {
            cases += 1;
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let root = root.path();
            IMPORTS.with(|i| i.borrow_mut().clear());
            let result = (|| -> Result<(), String> {
                first_half(root, staging.path(), &Copy::first(), &(0..6).collect::<Vec<_>>());
                record_imports(root, 1_000);
                let half_dir = library(root)[0].parent().unwrap().to_path_buf();
                let rest = Copy { album: "Glass Orchrd".into(), numbers, ..Copy::first() };
                let staged = rest.stage(&staging.path().join("rest"), &(6..11).collect::<Vec<_>>());
                import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
                record_imports(root, 2_000);
                let rest_dir = library(root)
                    .iter()
                    .find_map(|p| p.parent().filter(|d| *d != half_dir).map(Path::to_path_buf))
                    .ok_or("no rest")?;
                let stray = Copy { album: stray_album.into(), release: Some(RELEASE.into()), ..Copy::first() };
                stray.stage(if in_rest { &rest_dir } else { &half_dir }, &[11]);
                for _ in 0..3 {
                    fix_all(root)?;
                    press(root)?;
                }
                if !release_ids(root).contains(&Some(RELEASE.to_owned())) {
                    return Err(format!("the release id is gone: {:?}", release_ids(root)));
                }
                Ok(())
            })();
            if let Err(e) = result {
                failures.push(format!("stray {stray_album:?} in the rest's folder {in_rest}, {numbers:?}: {e}"));
            }
        }
    }
    report(&failures, cases);
}

/// Every track's album-level tags as the fix's dry run says they end up, by title: what
/// it reads now with `changes` made.
fn as_planned(root: &Path, changes: &[splits::FileChange]) -> BTreeMap<String, album_tags::Values> {
    library(root)
        .iter()
        .map(|file| {
            let read = album_tags::read(file).unwrap();
            let mut values = album_tags::for_tag(&read.values, read.tag_type);
            let relative = file.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            for change in changes.iter().filter(|c| c.file == relative).flat_map(|c| &c.changes) {
                if change.to.is_empty() {
                    values.remove(&change.field);
                } else {
                    values.insert(change.field, change.to.clone());
                }
            }
            (read.title.unwrap_or_default(), values)
        })
        .collect()
}

/// Every track's album-level tags now, by title, and the folders the tracks are in.
fn as_now(root: &Path) -> (BTreeMap<String, album_tags::Values>, BTreeSet<String>) {
    let files = library(root);
    let tags = files
        .iter()
        .map(|file| {
            let read = album_tags::read(file).unwrap();
            (read.title.clone().unwrap_or_default(), album_tags::for_tag(&read.values, read.tag_type))
        })
        .collect();
    let folders = files
        .iter()
        .filter_map(|f| f.parent()?.strip_prefix(root).ok().map(|p| p.to_string_lossy().into_owned()))
        .collect();
    (tags, folders)
}

/// Spelt two ways with nothing to tell which is right: the finding previews no fix of
/// its own, only one per name, and picking a name does exactly what that name's showed:
/// every track in its folder, every tag as it said, nothing else.
#[test]
fn each_names_fix_is_the_one_it_showed() {
    let mut failures = Vec::new();
    let mut cases = 0;
    let splits_of: Vec<(Vec<usize>, Vec<usize>)> = [(6, 11), (6, 12), (3, 12), (5, 12), (7, 12)]
        .into_iter()
        .map(|(cut, end)| ((0..cut).collect(), (cut..end).collect()))
        .collect();
    for (first, later) in &splits_of {
        for (keep, total) in [(ALBUM, Some(12)), ("Glass Orchrd", Some(12)), (ALBUM, None), ("Glass Orchrd", None)] {
            cases += 1;
            let half = Copy { total, ..Copy::first() };
            let rest = Copy { album: "Glass Orchrd".into(), total, ..Copy::first() };
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let root = root.path();
            IMPORTS.with(|i| i.borrow_mut().clear());
            let result = (|| -> Result<(), String> {
                first_half(root, staging.path(), &half, first);
                let staged = rest.stage(&staging.path().join("rest"), later);
                import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
                let found = split_scan(root).findings;
                let [finding] = found.as_slice() else { return Err(format!("findings {found:?}")) };
                if !finding.changes.is_empty() || finding.into.is_some() {
                    return Err(format!(
                        "previews a guess: into {:?}, {} changes",
                        finding.into,
                        finding.changes.len()
                    ));
                }
                let names: Vec<&str> = finding.plans.iter().map(|p| p.spelling.as_str()).collect();
                if finding.spellings != [ALBUM, "Glass Orchrd"] || names != [ALBUM, "Glass Orchrd"] {
                    return Err(format!("offers {:?}, plans for {names:?}", finding.spellings));
                }
                // Its title names both, the one more tracks have first, promoting neither.
                let title = if later.len() > first.len() {
                    "Glass Orchrd / Glass Orchard"
                } else {
                    "Glass Orchard / Glass Orchrd"
                };
                if finding.album != title {
                    return Err(format!("titled {:?}", finding.album));
                }
                let plan = finding.plans.iter().find(|p| p.spelling == keep).unwrap();
                let into = plan.into.clone().ok_or("a plan with no folder")?;
                let want = as_planned(root, &plan.changes);
                let picked = splits::Finding { keep: Some(keep.to_owned()), ..finding.clone() };
                splits::apply(root, &picked).map_err(|e| e.to_string())?;
                let (now, folders) = as_now(root);
                if folders != BTreeSet::from([into.clone()]) {
                    return Err(format!("into {folders:?}, shown {into}"));
                }
                if now != want {
                    let off: Vec<&String> =
                        now.iter().filter(|(t, v)| want.get(*t) != Some(v)).map(|(t, _)| t).collect();
                    return Err(format!("not as shown: {off:?}"));
                }
                let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
                if names != BTreeSet::from([Some(keep.to_owned())]) {
                    return Err(format!("ends as {names:?}"));
                }
                Ok(())
            })();
            if let Err(e) = result {
                failures.push(format!("{}+{}, total {total:?}, keep {keep}: {e}", first.len(), later.len()));
            }
        }
    }
    report(&failures, cases);
}

/// The case the owner hit, as Soulseek rips are: no track total on either copy, the
/// rest spelt another way, delune's record of which came first. Their numbers run 1 to
/// the last with no gap and none twice, so Fix all alone makes it one album, named as
/// the first import. With a gap or a number twice, or no record, it waits for a press.
#[test]
fn fix_all_alone_joins_a_rip_with_no_track_totals_by_the_record() {
    let mut failures = Vec::new();
    let mut cases = 0;
    let range = |a: usize, b: usize| (a..b).collect::<Vec<usize>>();
    // (first, later, the rest numbered from one, whether Fix all alone joins it)
    let shapes = [
        (range(0, 6), range(6, 12), false, true),
        (range(0, 3), range(3, 12), false, true),
        (range(0, 5), range(5, 12), false, true),
        (range(0, 6), range(6, 11), false, true),
        (range(0, 5), range(6, 12), false, false),
        (range(0, 3), range(4, 9), false, false),
        (range(0, 6), range(6, 12), true, false),
    ];
    for (first, later, from_one, joins) in &shapes {
        for recorded in [true, false] {
            cases += 1;
            let joins = *joins && recorded;
            let half = Copy { total: None, ..Copy::first() };
            let numbers = if *from_one { Numbers::FromOne } else { Numbers::Tagged };
            let rest = Copy { album: "Glass Orchrd".into(), total: None, numbers, ..Copy::first() };
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let root = root.path();
            IMPORTS.with(|i| i.borrow_mut().clear());
            let result = (|| -> Result<(), String> {
                first_half(root, staging.path(), &half, first);
                if recorded {
                    record_imports(root, 1_000);
                }
                let staged = rest.stage(&staging.path().join("rest"), later);
                import(root, &staged, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() })?;
                if recorded {
                    record_imports(root, 2_000);
                }
                let before = snapshot(root);
                fix_all(root)?;
                if !joins {
                    let asking = split_scan(root).findings.iter().filter(|f| f.asks).count();
                    return match (snapshot(root) == before, asking) {
                        (true, 1) => Ok(()),
                        (same, n) => Err(format!("Fix all changed tracks: {}, {n} asking", !same)),
                    };
                }
                one_album(root, first, later)?;
                let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
                if names != BTreeSet::from([Some(ALBUM.to_owned())]) {
                    return Err(format!("ends as {names:?}"));
                }
                undo_everything(root);
                if snapshot(root) != before {
                    return Err("Undo didn't put it back".into());
                }
                Ok(())
            })();
            if let Err(e) = result {
                let shape = format!("{}+{}{}", first.len(), later.len(), if *from_one { " from one" } else { "" });
                failures.push(format!("{shape}, recorded {recorded}: {e}"));
            }
        }
    }
    report(&failures, cases);
}

/// The two names a rip gives its discs.
const DISC_MARKERS: [(&str, &str); 12] = [
    ("CD1", "CD2"),
    ("CD 1", "CD 2"),
    ("CD-1", "CD-2"),
    ("Disc 1", "Disc 2"),
    ("Disc1", "Disc2"),
    ("Disk 1", "Disk 2"),
    ("(Disc 1)", "(Disc 2)"),
    ("[CD1]", "[CD2]"),
    ("- CD1", "- CD2"),
    ("(Disc 1 of 2)", "(Disc 2 of 2)"),
    ("CD1 [FLAC]", "CD2 [FLAC]"),
    ("(Disc One)", "(Disc Two)"),
];

/// How the discs' own disc tags read: none, right, each disc tagged as disc 1 of its own,
/// only the second.
const DISC_TAGS: [(Option<u32>, Option<u32>); 4] =
    [(None, None), (Some(1), Some(2)), (Some(1), Some(1)), (None, Some(2))];

/// Whether every song is on its disc at its place: each disc as the rip had it, or, where
/// the album's tracklist renumbered what joined it, one disc in its order. No place twice.
fn on_their_discs(root: &Path) -> Result<(), String> {
    let mut places = BTreeSet::new();
    for file in library(root) {
        let read = album_tags::read(&file).unwrap();
        let key = song_key(&file);
        let song = (0..12).find(|&s| merge::title_key(self::song(s)) == key).ok_or(format!("{key}: not a song"))?;
        let place = (read.disc.unwrap_or(1), read.track.unwrap_or(0));
        let ripped = (u32::from(song >= 6) + 1, u32::try_from(song % 6 + 1).unwrap());
        let listed = (1, u32::try_from(song + 1).unwrap());
        if place != ripped && place != listed {
            return Err(format!("{}: disc {} track {}", self::song(song), place.0, place.1));
        }
        if !places.insert(place) {
            return Err(format!("disc {} track {} twice", place.0, place.1));
        }
    }
    Ok(())
}

/// An album ripped as two discs, "Glass Orchard CD1" and "Glass Orchard CD2", each
/// numbered from 1: the first disc in the library, the second imported by every way in.
/// It must end as one album, every song on its disc, by itself: two discs of one name and
/// year are one album.
#[test]
fn two_discs_of_one_rip_are_one_album() {
    let mut cases = Vec::new();
    for path in PATHS {
        for (one, two) in DISC_MARKERS {
            for (first_tag, second_tag) in DISC_TAGS {
                for total in [Some(6), None] {
                    let disc = |marker: &str, tag| Copy {
                        album: format!("{ALBUM} {marker}"),
                        disc: tag,
                        total,
                        numbers: Numbers::FromOne,
                        ..Copy::first()
                    };
                    let name =
                        format!("{} / {one} + {two} / tags {first_tag:?} {second_tag:?} / total {total:?}", path.name);
                    cases.push(Case {
                        name,
                        path,
                        place: Place::Imported,
                        half: disc(one, first_tag),
                        rest: disc(two, second_tag),
                        first: (0..6).collect(),
                        later: (6..12).collect(),
                    });
                }
            }
        }
    }
    assert!(cases.len() >= 700, "{}", cases.len());
    let (pressed, failures) = run_discs(&cases);
    report(&failures, cases.len());
    assert!(pressed.is_empty(), "two discs of one name and year asked: {pressed:#?}");
}

/// The discs in folders named by hand, as rips come: each its own folder, tagged with its
/// disc in the album's name. The second arrives by every way in.
#[test]
fn two_discs_in_folders_named_by_hand() {
    let places = [
        Place::Named("Velvet Harbor/Glass Orchard CD1"),
        Place::Named("Velvet Harbor/Glass Orchard (Disc 1)"),
        Place::Named("Velvet Harbor/1998 - Glass Orchard [CD1] [FLAC]"),
    ];
    let mut cases = Vec::new();
    for path in PATHS {
        for place in places {
            for (one, two) in [DISC_MARKERS[0], DISC_MARKERS[3], DISC_MARKERS[6]] {
                for (first_tag, second_tag) in DISC_TAGS {
                    let disc = |marker: &str, tag| Copy {
                        album: format!("{ALBUM} {marker}"),
                        disc: tag,
                        total: Some(6),
                        numbers: Numbers::FromOne,
                        ..Copy::first()
                    };
                    let name = format!("{} / {place:?} / {one} + {two} / tags {first_tag:?} {second_tag:?}", path.name);
                    cases.push(Case {
                        name,
                        path,
                        place,
                        half: disc(one, first_tag),
                        rest: disc(two, second_tag),
                        first: (0..6).collect(),
                        later: (6..12).collect(),
                    });
                }
            }
        }
    }
    let (pressed, failures) = run_discs(&cases);
    report(&failures, cases.len());
    assert!(pressed.is_empty(), "two discs of one name and year asked: {pressed:#?}");
}

/// Both discs already in the library, each in its own folder and named for its disc, as
/// an older import or a hand copy left them: the split fix makes them one album by itself.
#[test]
fn two_disc_folders_already_in_the_library_become_one_album() {
    let mut failures = Vec::new();
    let mut count = 0;
    for (one, two) in DISC_MARKERS {
        for (first_tag, second_tag) in DISC_TAGS {
            for year in [Some("1998"), None] {
                count += 1;
                let disc = |marker: &str, tag| Copy {
                    album: format!("{ALBUM} {marker}"),
                    disc: tag,
                    year: year.map(str::to_owned),
                    date: year.map(str::to_owned),
                    total: Some(6),
                    numbers: Numbers::FromOne,
                    ..Copy::first()
                };
                let root = tempfile::tempdir().unwrap();
                let folder = |marker: &str| root.path().join(format!("{ARTIST}/{ALBUM} {}", marker.replace('/', "-")));
                disc(one, first_tag).stage(&folder(one), &(0..6).collect::<Vec<_>>());
                disc(two, second_tag).stage(&folder(two), &(6..12).collect::<Vec<_>>());
                let name = format!("{one} + {two} / tags {first_tag:?} {second_tag:?} / year {year:?}");
                let asks = splits::scan(root.path()).findings.iter().any(|f| f.asks);
                if asks {
                    failures.push(format!("{name}: asks"));
                    continue;
                }
                if let Err(e) = fix_all(root.path()) {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
                let all: Vec<usize> = (0..12).collect();
                if let Err(e) = one_album(root.path(), &all, &[]).and_then(|()| on_their_discs(root.path())) {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
                let names: BTreeSet<String> = library(root.path())
                    .iter()
                    .filter_map(|f| album_tags::read(f).unwrap().values.get(&album_tags::Field::Album).cloned())
                    .flatten()
                    .collect();
                if names != BTreeSet::from([ALBUM.to_owned()]) {
                    failures.push(format!("{name}: named {names:?}"));
                }
            }
        }
    }
    report(&failures, count);
}

/// Run disc cases as [`run_all`] does, also checking each song is on its disc. The cases
/// that needed a press, and those that failed.
fn run_discs(cases: &[Case]) -> (Vec<String>, Vec<String>) {
    let threads = std::thread::available_parallelism().map_or(4, usize::from).clamp(2, 8);
    let failures = std::sync::Mutex::new(Vec::new());
    let pressed = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(c) = cases.get(i) else { break };
                    let (root, _staging, staged) = set_up(c.place, &c.half, &c.rest, &c.first, &c.later);
                    let root = root.path();
                    let (context, unsure) = context_for(root, &c.path, &staged, &c.half, None);
                    if unsure.is_some() {
                        pressed.lock().unwrap().push(format!("{}: held in Review", c.name));
                        continue;
                    }
                    let result = import(root, &staged, &context)
                        .map_err(|e| format!("the import failed: {e}"))
                        .and_then(|_| fix_all(root).map_err(|e| format!("the fix failed: {e}")))
                        .and_then(|()| {
                            if outcome(root).listed.iter().any(|l| l.ends_with("asks true")) {
                                pressed.lock().unwrap().push(format!("{}: asks", c.name));
                            }
                            one_album(root, &c.first, &c.later)
                        })
                        .and_then(|()| on_their_discs(root));
                    if let Err(why) = result {
                        failures.lock().unwrap().push(format!("{}: {why}", c.name));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    let mut pressed = pressed.into_inner().unwrap();
    pressed.sort();
    (pressed, failures)
}

/// A whole two-disc album, its disc tags right, named for one disc ("Glass Orchard CD1"),
/// by its tags or its folder: its discs stand. The name never moves a track to another
/// disc, and no two songs end at one place.
#[test]
fn a_two_disc_album_named_for_one_disc_keeps_its_discs() {
    let mut failures = Vec::new();
    let mut count = 0;
    for album in ["Glass Orchard CD1", "Glass Orchard (Disc 1)", "Glass Orchard CD2", "Glass Orchard"] {
        for imported in [true, false] {
            count += 1;
            let copy = Copy {
                album: album.into(),
                disc: Some(1),
                next_disc_from: Some(6),
                numbers: Numbers::PerDisc,
                total: Some(6),
                ..Copy::first()
            };
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let all: Vec<usize> = (0..12).collect();
            if imported {
                first_half(root.path(), staging.path(), &copy, &all);
            } else {
                copy.stage(&root.path().join(format!("{ARTIST}/Glass Orchard CD1")), &all);
            }
            let name = format!("{album} / imported {imported}");
            if let Err(e) = fix_all(root.path()) {
                failures.push(format!("{name}: {e}"));
                continue;
            }
            if let Err(e) = one_album(root.path(), &all, &[]).and_then(|()| on_their_discs(root.path())) {
                failures.push(format!("{name}: {e}"));
                continue;
            }
            let names: BTreeSet<String> = library(root.path())
                .iter()
                .filter_map(|f| album_tags::read(f).unwrap().values.get(&album_tags::Field::Album).cloned())
                .flatten()
                .collect();
            if names != BTreeSet::from([album.to_owned()]) {
                failures.push(format!("{name}: renamed {names:?}"));
            }
        }
    }
    report(&failures, count);
}

/// A whole album, and another folder of other songs named as its second disc ("Glass
/// Orchard (Disc 2)"), untagged: maybe its second disc, maybe not. Split albums asks, Fix
/// all leaves it, a press makes one album with them on disc 2. Either may be there first.
#[test]
fn a_whole_album_and_a_disc_folder_of_other_songs_asks() {
    let mut failures = Vec::new();
    let mut count = 0;
    let whole: Vec<usize> = (0..12).collect();
    let others: Vec<usize> = (100..106).collect();
    for marker in ["(Disc 2)", "CD2", "Disc 2", "[CD2]", "- CD2", "CD 2"] {
        for whole_first in [true, false] {
            for year in [Some("1998"), None] {
                count += 1;
                let name = format!("{marker} / whole first {whole_first} / year {year:?}");
                let complete = Copy { year: year.map(str::to_owned), date: year.map(str::to_owned), ..Copy::first() };
                let disc = Copy {
                    album: format!("{ALBUM} {marker}"),
                    numbers: Numbers::FromOne,
                    total: Some(6),
                    ..complete.clone()
                };
                let root = tempfile::tempdir().unwrap();
                let stage = |copy: &Copy, folder: &str, songs: &[usize]| {
                    copy.stage(&root.path().join(format!("{ARTIST}/{folder}")), songs);
                };
                let disc_folder = format!("{ALBUM} {}", marker.replace('/', "-"));
                if whole_first {
                    stage(&complete, ALBUM, &whole);
                    stage(&disc, &disc_folder, &others);
                } else {
                    stage(&disc, &disc_folder, &others);
                    stage(&complete, ALBUM, &whole);
                }
                let scan = splits::scan(root.path());
                if !scan.findings.iter().any(|f| f.asks) || scan.findings.iter().any(|f| !f.asks) {
                    failures.push(format!("{name}: listed {:?}", outcome(root.path()).listed));
                    continue;
                }
                if let Err(e) = fix_all(root.path()) {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
                let left = outcome(root.path());
                if left.albums.len() != 2 || library(root.path()).len() != 18 {
                    failures.push(format!("{name}: Fix all made {} albums", left.albums.len()));
                    continue;
                }
                match press(root.path()) {
                    Ok(1) => {}
                    other => {
                        failures.push(format!("{name}: press {other:?}"));
                        continue;
                    }
                }
                let after = outcome(root.path());
                let mut places = BTreeSet::new();
                let mut wrong = Vec::new();
                for file in library(root.path()) {
                    let read = album_tags::read(&file).unwrap();
                    let place = (read.disc.unwrap_or(1), read.track.unwrap_or(0));
                    let key = song_key(&file);
                    let on_disc_two = others.iter().any(|&s| merge::title_key(song(s)) == key);
                    if !places.insert(place) || (place.0 == 2) != on_disc_two {
                        wrong.push(format!("{key} at {place:?}"));
                    }
                }
                if after.albums.len() != 1 || !wrong.is_empty() || !after.listed.is_empty() {
                    failures.push(format!("{name}: {} albums, {wrong:?}, {:?}", after.albums.len(), after.listed));
                }
            }
        }
    }
    report(&failures, count);
}

/// The rest arriving as "Glass Orchard (Disc 2)" of other songs, the whole album in the
/// library: never joined by itself, by any way in that isn't aimed at the album.
#[test]
fn other_songs_named_as_a_second_disc_wait_for_someone() {
    let rest =
        Copy { album: "Glass Orchard (Disc 2)".into(), numbers: Numbers::FromOne, total: Some(6), ..Copy::first() };
    let mut failures = Vec::new();
    let mut count = 0;
    for path in PATHS.iter().filter(|p| !p.target) {
        count += 1;
        match run(
            path,
            Place::Imported,
            &Copy::first(),
            &rest,
            &(0..12).collect::<Vec<_>>(),
            &(100..106).collect::<Vec<_>>(),
        ) {
            Ok(Ended::Pressed) => {}
            other => failures.push(format!("{}: {other:?}", path.name)),
        }
    }
    report(&failures, count);
}

/// A three-disc rip where only some discs' names say so ("Glass Orchard", "Glass Orchard
/// CD2", "Glass Orchard"), untagged: the discs can't all be told, so no fix may make it one
/// album with two songs at one disc and track. Split albums says why, and a fix that would
/// is refused when applied.
#[test]
fn discs_only_some_names_say_are_never_crowded_into_one_album() {
    let mut failures = Vec::new();
    let variants: [[Option<&str>; 3]; 3] =
        [[None, Some("CD2"), None], [None, None, Some("CD3")], [Some("CD1"), None, Some("CD3")]];
    for names in variants {
        let root = tempfile::tempdir().unwrap();
        for (disc, name) in names.iter().enumerate() {
            let album = name.map_or_else(|| ALBUM.to_owned(), |n| format!("{ALBUM} {n}"));
            let folder = name.map_or_else(|| format!("{ALBUM} (part {})", disc + 1), |_| album.clone());
            let copy = Copy { album, numbers: Numbers::FromOne, total: Some(4), ..Copy::first() };
            copy.stage(&root.path().join(format!("{ARTIST}/{folder}")), &(disc * 4..disc * 4 + 4).collect::<Vec<_>>());
        }
        let case = format!("{names:?}");
        // Songs sharing a place with another of their album: the two plain parts may be
        // one album already, as their tags say. A fix may never add to it.
        let crowded = |root: &Path| {
            let mut places: BTreeMap<String, BTreeSet<(u32, u32)>> = BTreeMap::new();
            library(root)
                .iter()
                .filter(|file| {
                    let read = album_tags::read(file).unwrap();
                    let place = (read.disc.unwrap_or(1), read.track.unwrap_or(0));
                    !places.entry(album_tags::navidrome_key(&read)).or_default().insert(place)
                })
                .count()
        };
        let before = crowded(root.path());
        let scan = splits::scan(root.path());
        if !scan.findings.iter().any(|f| f.blocked == Some(splits::Blocked::Crowded)) {
            failures.push(format!("{case}: no finding says why: {:?}", outcome(root.path()).listed));
        }
        fix_all(root.path()).unwrap_or_else(|e| failures.push(format!("{case}: Fix all: {e}")));
        // Every Fix pressed, even one shown as blocked.
        for finding in splits::scan(root.path()).findings {
            let unblocked = splits::Finding { blocked: None, ..finding };
            let _ = splits::apply(root.path(), &unblocked);
        }
        let after = crowded(root.path());
        if after > before {
            failures.push(format!("{case}: {before} songs crowded before, {after} after"));
        }
        let named: BTreeSet<String> = library(root.path())
            .iter()
            .filter_map(|f| album_tags::read(f).unwrap().values.get(&album_tags::Field::Album).cloned())
            .flatten()
            .collect();
        for name in names.iter().flatten() {
            if !named.contains(&format!("{ALBUM} {name}")) {
                failures.push(format!("{case}: {name} lost from the name: {named:?}"));
            }
        }
        if library(root.path()).len() != 12 {
            failures.push(format!("{case}: {} files", library(root.path()).len()));
        }
    }
    report(&failures, variants.len());
}

/// The rest of the songs numbered from 1, as if each half were the whole album, under a
/// plain or a format-marked name, by every way in. As one album, songs 1 to 6 and 7 to 12
/// would share tracks 1 to 6. Where the track totals show the order (the first half "of
/// 12", the rest "of 6" or none), the Fix numbers the rest on, 7 to 12, and it ends one
/// album; where they don't (both "of 12", or none), it's left listed as blocked. Never
/// one album with two songs at one track.
#[test]
fn halves_numbered_from_1_are_never_joined_crowded() {
    let names = [
        "Glass Orchard",
        "Glass Orchard [FLAC]",
        "Glass Orchard FLAC",
        "Glass Orchard (Hi-Res)",
        "Glass Orchard - WEB",
    ];
    // The half's track total, the rest's, and whether that shows the order.
    let totals = [(Some(12), None, true), (Some(12), Some(6), true), (Some(12), Some(12), false), (None, None, false)];
    let mut failures = Vec::new();
    let mut count = 0;
    for path in &PATHS {
        for album in names {
            for (half_total, rest_total, clear) in totals {
                count += 1;
                let half = Copy { numbers: Numbers::FromOne, total: half_total, ..Copy::first() };
                let rest = Copy { album: album.into(), numbers: Numbers::FromOne, total: rest_total, ..Copy::first() };
                let name = format!("{} / {album} / of {half_total:?} and {rest_total:?}", path.name);
                match run(
                    path,
                    Place::Imported,
                    &half,
                    &rest,
                    &(0..6).collect::<Vec<_>>(),
                    &(6..12).collect::<Vec<_>>(),
                ) {
                    Ok(Ended::Blocked) if clear => failures.push(format!("{name}: left blocked")),
                    Ok(_) => {}
                    Err(why) => failures.push(format!("{name}: {why}")),
                }
            }
        }
    }
    // Both halves in one folder, under their two album names.
    for album in names.iter().skip(1) {
        for (half_total, rest_total, clear) in totals {
            count += 1;
            let half = Copy { numbers: Numbers::FromOne, total: half_total, ..Copy::first() };
            let rest = Copy { album: (*album).into(), numbers: Numbers::FromOne, total: rest_total, ..Copy::first() };
            let name = format!("one folder / {album} / of {half_total:?} and {rest_total:?}");
            match run_one_folder(&half, &rest, &(0..6).collect::<Vec<_>>(), &(6..12).collect::<Vec<_>>()) {
                Ok(Ended::Blocked) if clear => failures.push(format!("{name}: left blocked")),
                Ok(_) => {}
                Err(why) => failures.push(format!("{name}: {why}")),
            }
        }
    }
    report(&failures, count);
}

/// Both halves in one folder, as someone left them: Fix all, then Fix where Split albums
/// asks. One album, or left listed as blocked; never one album with two songs at a track.
fn run_one_folder(half: &Copy, rest: &Copy, first: &[usize], later: &[usize]) -> Result<Ended, String> {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let dir = root.join(format!("{ARTIST}/{ALBUM}"));
    half.stage(&dir, first);
    rest.stage(&dir, later);
    // Tagged as one album already, with two songs at a track: no fix made that.
    let crowded_in = crowded_albums(root).is_err();
    if library(root).len() != first.len() + later.len() {
        return Err("two files of one name".into());
    }
    fix_all(root).map_err(|e| format!("the fix failed: {e}"))?;
    // Where it asks which name to keep, the plain one is picked.
    KEEP.with(|k| *k.borrow_mut() = Some(ALBUM.into()));
    let pressed = if outcome(root).albums.len() > 1 { press(root) } else { Ok(0) };
    KEEP.with(|k| *k.borrow_mut() = None);
    let how = if pressed? > 0 { Ended::Pressed } else { Ended::ByItself };
    ended(root, first, later, crowded_in, how)
}

/// The first half and the rest, each tagged its own way, in one folder.
#[test]
fn half_and_the_rest_in_one_folder_by_every_tag_difference() {
    let mut failures = Vec::new();
    let mut count = 0;
    let (_, first, later) = rests().remove(0);
    for (variant, copy) in variants() {
        for (side, half, rest) in [("rest", Copy::first(), copy.clone()), ("half", copy.clone(), Copy::first())] {
            count += 1;
            match run_one_folder(&half, &rest, &first, &later) {
                Ok(Ended::Blocked)
                    if ![half.numbers, rest.numbers]
                        .iter()
                        .any(|n| matches!(n, Numbers::FromOne | Numbers::AllOne)) =>
                {
                    failures.push(format!("{side} with {variant}: left blocked"));
                }
                Ok(_) => {}
                Err(why) => failures.push(format!("{side} with {variant}: {why}")),
            }
        }
    }
    report(&failures, count);
}

/// Two halves both numbered 1 to 6 and no track totals: nothing shows the order, so it's
/// blocked, and Split albums offers each half after the other. Pressing "Put the rest
/// after the half" makes one album numbered 1 to 12 "of 12", in two folders or one;
/// Undo puts it back. Fix all never takes it.
#[test]
fn put_one_half_after_the_other() {
    let mut failures = Vec::new();
    let mut count = 0;
    for one_folder in [false, true] {
        for album in ["Glass Orchard [FLAC]", "Glass Orchard (Hi-Res)"] {
            count += 1;
            let case = format!("{album}, one folder {one_folder}");
            let result = (|| -> Result<(), String> {
                let root = tempfile::tempdir().unwrap();
                let root = root.path();
                let half = Copy { numbers: Numbers::FromOne, total: None, ..Copy::first() };
                let rest = Copy { album: album.into(), ..half.clone() };
                let rest_dir = if one_folder { ALBUM.to_owned() } else { format!("{ALBUM} (rest)") };
                half.stage(&root.join(format!("{ARTIST}/{ALBUM}")), &(0..6).collect::<Vec<_>>());
                rest.stage(&root.join(format!("{ARTIST}/{rest_dir}")), &(6..12).collect::<Vec<_>>());
                let before = snapshot(root);
                fix_all(root)?;
                if snapshot(root) != before {
                    return Err("Fix all changed it".into());
                }
                let findings = splits::scan(root).findings;
                let [finding] = findings.as_slice() else { return Err(format!("{findings:?}")) };
                if finding.blocked != Some(splits::Blocked::Crowded) {
                    return Err(format!("blocked {:?}", finding.blocked));
                }
                let rest_name = album.to_owned();
                // A format note: the name without it, no name asked, in one folder or two.
                let keep = None;
                let Some(order) = finding.orders.iter().find(|o| o.after == rest_name && o.keep == keep) else {
                    return Err(format!("no way to put {rest_name} after: {:?}", finding.orders));
                };
                if finding.orders.len() != 2 || order.changes.is_empty() || finding.orders[0].keep != keep {
                    return Err(format!("orders {:?}", finding.orders));
                }
                if splits::apply(root, finding).is_ok() {
                    return Err("its Fix ran without an order picked".into());
                }
                let picked = splits::Finding { after: Some(rest_name.clone()), keep, ..finding.clone() };
                splits::apply(root, &picked).map_err(|e| format!("put after: {e}"))?;
                one_album(root, &(0..6).collect::<Vec<_>>(), &(6..12).collect::<Vec<_>>())?;
                crowded_albums(root)?;
                for file in library(root) {
                    let read = album_tags::read(&file).unwrap();
                    let song = SONGS.iter().position(|s| merge::title_key(s) == song_key(&file)).unwrap();
                    let want = u32::try_from(song + 1).unwrap();
                    if (read.track, read.track_total) != (Some(want), Some(12)) {
                        return Err(format!("{} is {:?} of {:?}", song_key(&file), read.track, read.track_total));
                    }
                }
                undo_everything(root);
                if snapshot(root) != before {
                    return Err("Undo didn't put it back".into());
                }
                Ok(())
            })();
            if let Err(e) = result {
                failures.push(format!("{case}: {e}"));
            }
        }
    }
    report(&failures, count);
}

/// The rest joining the half by an import, numbered 1 to 6 with no totals: refused as it
/// is; with someone saying they go after the half, numbered on 7 to 12 "of 12".
#[test]
fn an_import_put_after_the_album_is_numbered_on() {
    let half = Copy { numbers: Numbers::FromOne, total: None, ..Copy::first() };
    let path = PATHS.iter().find(|p| p.name == "missing songs, no tracklist").unwrap();
    let (root, _staging, staged) =
        set_up(Place::Imported, &half, &half, &(0..6).collect::<Vec<_>>(), &(6..12).collect::<Vec<_>>());
    let root = root.path();
    let (mut context, _) = context_for(root, path, &staged, &half, None);
    assert_eq!(import(root, &staged, &context).unwrap_err(), import::CROWDED);
    context.after = true;
    import(root, &staged, &context).unwrap();
    one_album(root, &(0..6).collect::<Vec<_>>(), &(6..12).collect::<Vec<_>>()).unwrap();
    crowded_albums(root).unwrap();
    for file in library(root) {
        let read = album_tags::read(&file).unwrap();
        let song = SONGS.iter().position(|s| merge::title_key(s) == song_key(&file)).unwrap();
        if song >= 6 {
            assert_eq!((read.track, read.track_total), (Some(u32::try_from(song + 1).unwrap()), Some(12)), "{file:?}");
        }
    }
}

/// A Fix shown as blocked, forced anyway: it changes nothing, not a file moved or a tag
/// written. The three-disc rip only one name tells apart, and two halves both "of 12".
#[test]
fn a_blocked_fix_forced_changes_nothing() {
    let snapshot = |root: &Path| -> BTreeMap<PathBuf, Vec<u8>> {
        library(root)
            .into_iter()
            .map(|f| (f.strip_prefix(root).unwrap().to_path_buf(), std::fs::read(&f).unwrap()))
            .collect()
    };
    let mut failures = Vec::new();
    let three = tempfile::tempdir().unwrap();
    for (disc, name) in [None, Some("CD2"), None].iter().enumerate() {
        let album = name.map_or_else(|| ALBUM.to_owned(), |n| format!("{ALBUM} {n}"));
        let copy = Copy { album, numbers: Numbers::FromOne, total: Some(4), ..Copy::first() };
        copy.stage(
            &three.path().join(format!("{ARTIST}/{ALBUM} (part {})", disc + 1)),
            &(disc * 4..disc * 4 + 4).collect::<Vec<_>>(),
        );
    }
    let halves = tempfile::tempdir().unwrap();
    let half = Copy { numbers: Numbers::FromOne, ..Copy::first() };
    half.stage(&halves.path().join(format!("{ARTIST}/{ALBUM}")), &(0..6).collect::<Vec<_>>());
    let rest = Copy { album: format!("{ALBUM} [FLAC]"), ..half.clone() };
    rest.stage(&halves.path().join(format!("{ARTIST}/{ALBUM} [FLAC]")), &(6..12).collect::<Vec<_>>());
    for (case, root) in [("three discs", three.path()), ("two halves of 12", halves.path())] {
        let findings = splits::scan(root).findings;
        if !findings.iter().any(|f| f.blocked.is_some()) {
            failures.push(format!("{case}: not blocked: {:?}", outcome(root).listed));
        }
        let before = snapshot(root);
        for finding in findings {
            let forced = splits::Finding { blocked: None, ..finding };
            if let Ok(done) = splits::apply(root, &forced) {
                failures.push(format!("{case}: forced Fix ran: {done:?}"));
            }
        }
        if snapshot(root) != before {
            failures.push(format!("{case}: the library changed: {:?}", library(root)));
        }
    }
    report(&failures, 2);
}

/// Write `songs` of `copy` into `dir`, each track's comments as `edit` leaves them for
/// the `nth` track.
fn stage_edited(
    copy: &Copy,
    dir: &Path,
    songs: &[usize],
    edit: impl Fn(usize, &mut Vec<(String, String)>),
) -> Vec<StagedTrack> {
    songs
        .iter()
        .enumerate()
        .map(|(nth, &song)| {
            let path = dir.join(copy.file_name(song, nth));
            let mut comments = copy.comments(song, nth);
            edit(nth, &mut comments);
            let pairs: Vec<(&str, &str)> = comments.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            crate::testing::flac_at(&path, &pairs, copy.bits, copy.rate);
            StagedTrack { path: path.clone(), info: crate::inspect::inspect(&path).unwrap() }
        })
        .collect()
}

/// Sets `key` to `value`, or takes it away.
fn set(comments: &mut Vec<(String, String)>, key: &str, value: Option<u32>) {
    comments.retain(|(k, _)| k != key);
    if let Some(v) = value {
        comments.push((key.to_owned(), v.to_string()));
    }
}

/// Each track's total, by its place in its half.
type Totals = fn(usize) -> Option<u32>;

/// Two halves numbered 1 to 6. They're numbered on, 7 to 12, by Fix all or by an import,
/// only when every track's total says one order: the half "of 12", the rest "of 6" or
/// none. No order is picked for them. Totals some tracks say and others don't, or that don't add up, leave it blocked
/// (Fix all changes nothing, an import is refused) and Split albums offers both orders.
#[test]
fn halves_are_numbered_on_only_when_every_total_agrees() {
    let cases: [(&str, Totals, Totals, bool); 7] = [
        ("12 and 6", |_| Some(12), |_| Some(6), true),
        ("12 and none", |_| Some(12), |_| None, true),
        ("12 and some 6", |_| Some(12), |n| (n < 3).then_some(6), false),
        ("some 12 and 6", |n| (n < 3).then_some(12), |_| Some(6), false),
        ("12 and 5", |_| Some(12), |_| Some(5), false),
        ("10 and 6", |_| Some(10), |_| Some(6), false),
        ("12 and 12", |_| Some(12), |_| Some(12), false),
    ];
    let half = Copy { numbers: Numbers::FromOne, ..Copy::first() };
    let rest = Copy { album: format!("{ALBUM} [FLAC]"), ..half.clone() };
    let (first, later) = ((0..6).collect::<Vec<_>>(), (6..12).collect::<Vec<_>>());
    let numbered_on = |root: &Path| -> Result<(), String> {
        one_album(root, &first, &later)?;
        crowded_albums(root)?;
        for file in library(root) {
            let read = album_tags::read(&file).unwrap();
            let song = SONGS.iter().position(|s| merge::title_key(s) == song_key(&file)).unwrap();
            if (read.track, read.track_total) != (Some(u32::try_from(song + 1).unwrap()), Some(12)) {
                return Err(format!("{} is {:?} of {:?}", song_key(&file), read.track, read.track_total));
            }
        }
        Ok(())
    };
    let mut failures = Vec::new();
    for (case, half_total, rest_total, clear) in cases {
        // Both halves in the library: Fix all.
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        stage_edited(&half, &root.join(format!("{ARTIST}/{ALBUM}")), &first, |n, c| {
            set(c, "TRACKTOTAL", half_total(n));
        });
        stage_edited(&rest, &root.join(format!("{ARTIST}/{ALBUM} [FLAC]")), &later, |n, c| {
            set(c, "TRACKTOTAL", rest_total(n));
        });
        let before = snapshot(root);
        // Fix all, then Fix where Split albums asks which name to keep.
        KEEP.with(|k| *k.borrow_mut() = Some(ALBUM.into()));
        if let Err(e) = fix_all(root).and_then(|()| press(root).map(|_| ())) {
            failures.push(format!("Fix all, {case}: {e}"));
        } else if clear {
            if let Err(e) = numbered_on(root) {
                failures.push(format!("Fix all, {case}: {e}"));
            }
        } else if snapshot(root) != before {
            failures.push(format!("Fix all, {case}: changed it: {:?}", snapshot(root)));
        } else if !splits::scan(root)
            .findings
            .iter()
            .any(|f| f.blocked == Some(splits::Blocked::Crowded) && f.orders.len() == 2)
        {
            failures.push(format!("Fix all, {case}: no orders offered: {:?}", splits::scan(root).findings));
        }
        // The rest downloaded for the album: an import.
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let root = root.path();
        let tracks = stage_edited(&half, &staging.path().join("first"), &first, |n, c| {
            set(c, "TRACKTOTAL", half_total(n));
        });
        import(root, &tracks, &ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() }).unwrap();
        let staged = stage_edited(&rest, &staging.path().join("rest"), &later, |n, c| {
            set(c, "TRACKTOTAL", rest_total(n));
        });
        let path = PATHS.iter().find(|p| p.name == "missing songs, no tracklist").unwrap();
        let (context, _) = context_for(root, path, &staged, &half, None);
        match (import(root, &staged, &context), clear) {
            (Ok(_), true) => {
                if let Err(e) = numbered_on(root) {
                    failures.push(format!("import, {case}: {e}"));
                }
            }
            (Err(e), false) if e == import::CROWDED => {}
            (got, _) => failures.push(format!("import, {case}: {got:?}")),
        }
    }
    report(&failures, cases.len() * 2);
}

/// The rest numbered with a gap (1, 2, 3, 5, 6, 7), put after the half by a press in
/// Split albums or Review: numbered on with no gap, 7 to 12 in its own order, and every
/// track of the album "of 12".
#[test]
fn put_after_numbers_on_with_no_gap() {
    let half = Copy { numbers: Numbers::FromOne, total: None, ..Copy::first() };
    let rest = Copy { album: format!("{ALBUM} [FLAC]"), ..half.clone() };
    let (first, later) = ((0..6).collect::<Vec<_>>(), (6..12).collect::<Vec<_>>());
    let gap = |n: usize, c: &mut Vec<(String, String)>| {
        set(c, "TRACKNUMBER", u32::try_from(if n < 3 { n + 1 } else { n + 2 }).ok());
    };
    let numbered_on = |root: &Path| -> Result<(), String> {
        one_album(root, &first, &later)?;
        crowded_albums(root)?;
        for file in library(root) {
            let read = album_tags::read(&file).unwrap();
            let song = SONGS.iter().position(|s| merge::title_key(s) == song_key(&file)).unwrap();
            if (read.track, read.track_total) != (Some(u32::try_from(song + 1).unwrap()), Some(12)) {
                return Err(format!("{} is {:?} of {:?}", song_key(&file), read.track, read.track_total));
            }
        }
        Ok(())
    };
    let mut failures = Vec::new();
    // Split albums.
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    half.stage(&root.join(format!("{ARTIST}/{ALBUM}")), &first);
    stage_edited(&rest, &root.join(format!("{ARTIST}/{ALBUM} [FLAC]")), &later, gap);
    let findings = splits::scan(root).findings;
    match findings.as_slice() {
        [finding] if finding.blocked == Some(splits::Blocked::Crowded) => {
            let picked = splits::Finding { after: Some(rest.album.clone()), ..finding.clone() };
            match splits::apply(root, &picked) {
                Ok(_) => {
                    if let Err(e) = numbered_on(root) {
                        failures.push(format!("Split albums: {e}"));
                    }
                }
                Err(e) => failures.push(format!("Split albums: {e}")),
            }
        }
        _ => failures.push(format!("Split albums: {findings:?}")),
    }
    // Review.
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let root = root.path();
    first_half(root, staging.path(), &half, &first);
    let staged = stage_edited(&rest, &staging.path().join("rest"), &later, gap);
    let path = PATHS.iter().find(|p| p.name == "missing songs, no tracklist").unwrap();
    let (mut context, _) = context_for(root, path, &staged, &half, None);
    context.after = true;
    match import(root, &staged, &context) {
        Ok(_) => {
            if let Err(e) = numbered_on(root) {
                failures.push(format!("Review: {e}"));
            }
        }
        Err(e) => failures.push(format!("Review: {e}")),
    }
    report(&failures, 2);
}

/// Half the album, then a copy of some of its songs and the next few, as "Glass Orchard
/// [FLAC]", by every way in: 1, 3 or 5 songs the library has, in better, the same or
/// worse quality, with track totals or none. Imported, joined where Review asks, it ends
/// one album, every song once, no two at a track, the better copy of each kept and every
/// track saying the same total. It never fails to import.
#[test]
fn half_and_an_overlapping_copy_end_one_album() {
    let mut failures = Vec::new();
    let mut count = 0;
    let first: Vec<usize> = (0..6).collect();
    for path in &PATHS {
        for overlap in [1, 3, 5] {
            for (quality, half_bits, rest_bits) in [("better", 16, 24), ("same", 16, 16), ("worse", 24, 16)] {
                for total in [Some(12), None] {
                    count += 1;
                    let case = format!("{} / {overlap} held / {quality} / of {total:?}", path.name);
                    let later: Vec<usize> = (6 - overlap..12 - overlap).collect();
                    let half = Copy { total, bits: half_bits, rate: 44_100, ..Copy::first() };
                    let rest = Copy { album: format!("{ALBUM} [FLAC]"), bits: rest_bits, ..half.clone() };
                    let result = (|| -> Result<(), String> {
                        let (root, _staging, staged) = set_up(Place::Imported, &half, &rest, &first, &later);
                        let root = root.path();
                        let (mut context, unsure) = context_for(root, path, &staged, &half, None);
                        if let Some(folder) = unsure {
                            context = context_for(root, path, &staged, &half, Some(&folder)).0;
                        }
                        import(root, &staged, &context).map_err(|e| format!("the import failed: {e}"))?;
                        fix_all(root)?;
                        one_album(root, &first, &later)?;
                        crowded_albums(root)?;
                        let files = library(root);
                        let totals: BTreeSet<Option<u32>> =
                            files.iter().map(|f| album_tags::read(f).unwrap().track_total).collect();
                        if totals.len() != 1 || (total.is_some() && totals != BTreeSet::from([total])) {
                            return Err(format!("totals {totals:?}"));
                        }
                        let best = half_bits.max(rest_bits);
                        for file in &files {
                            let song = SONGS.iter().position(|s| merge::title_key(s) == song_key(file)).unwrap();
                            let bits = crate::inspect::inspect(file).unwrap().quality.bit_depth;
                            let want = if first.contains(&song) && later.contains(&song) {
                                best
                            } else if first.contains(&song) {
                                half_bits
                            } else {
                                rest_bits
                            };
                            if bits.map(u64::from) != Some(want) {
                                return Err(format!("{} is {bits:?}-bit", song_key(file)));
                            }
                        }
                        Ok(())
                    })();
                    if let Err(e) = result {
                        failures.push(format!("{case}: {e}"));
                    }
                }
            }
        }
    }
    report(&failures, count);
}

/// Better copies replace the library's by themselves only of the very same edition:
/// the year and release id agree, or neither says one.
#[test]
fn better_copies_replace_by_themselves_only_of_the_same_edition() {
    let release = |r: &str| Some(r.to_owned());
    let cases = [
        ("the same edition", Copy::first(), Copy { bits: 24, rate: 96_000, ..Copy::first() }, true),
        (
            "the same release",
            Copy { release: release("77777777-aaaa-4aaa-8aaa-777777777777"), ..Copy::first() },
            Copy { release: release("77777777-aaaa-4aaa-8aaa-777777777777"), bits: 24, rate: 96_000, ..Copy::first() },
            true,
        ),
        (
            "a copy that names no release",
            Copy { release: release("77777777-aaaa-4aaa-8aaa-777777777777"), ..Copy::first() },
            Copy { bits: 24, rate: 96_000, ..Copy::first() },
            false,
        ),
        (
            "a 2004 copy",
            Copy::first(),
            Copy { year: Some("2004".into()), date: Some("2004".into()), bits: 24, rate: 96_000, ..Copy::first() },
            false,
        ),
    ];
    let path = PATHS.iter().find(|p| p.name == "missing songs").unwrap();
    let mut failures = Vec::new();
    for (case, half, copy, certain) in &cases {
        let (root, _staging, staged) =
            set_up(Place::Imported, half, copy, &(0..6).collect::<Vec<_>>(), &(0..6).collect::<Vec<_>>());
        let root = root.path();
        let (context, _) = context_for(root, path, &staged, half, None);
        let plan = import::plan_in(root, &staged, &[], &context, &template(), &NamingOptions::default());
        if !plan.tracks.iter().all(|t| t.replaces.is_some()) {
            failures
                .push(format!("{case}: replaces {:?}", plan.tracks.iter().map(|t| &t.replaces).collect::<Vec<_>>()));
        } else if import::replaces_same_edition(&plan, root) != *certain {
            failures.push(format!("{case}: not {certain}"));
        }
    }
    report(&failures, cases.len());
}

/// The rest numbered 1 to 6 with no totals, imported as its own album beside the half.
/// Its own name ("Glass Orchard [FLAC]") keeps it an album of its own, which Split albums
/// lists as blocked, with both orders; with no name of its own it would be the half's
/// album, two songs at each track, so it's refused and nothing changes.
#[test]
fn a_rest_imported_as_its_own_album_is_never_the_half_crowded() {
    let half = Copy { numbers: Numbers::FromOne, total: None, ..Copy::first() };
    let (first, later) = ((0..6).collect::<Vec<_>>(), (6..12).collect::<Vec<_>>());
    let own = ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() };
    let mut failures = Vec::new();
    for (album, kept) in [(format!("{ALBUM} [FLAC]"), true), (ALBUM.to_owned(), false)] {
        let rest = Copy { album: album.clone(), ..half.clone() };
        let (root, _staging, staged) = set_up(Place::Imported, &half, &rest, &first, &later);
        let root = root.path();
        let before = snapshot(root);
        match (import(root, &staged, &own), kept) {
            (Ok(_), true) => {
                let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
                if names != BTreeSet::from([Some(ALBUM.to_owned()), Some(album.clone())]) {
                    failures.push(format!("{album}: named {names:?}"));
                }
                let findings = splits::scan(root).findings;
                if !findings.iter().any(|f| f.blocked == Some(splits::Blocked::Crowded) && f.orders.len() == 2) {
                    failures.push(format!("{album}: not listed: {findings:?}"));
                }
            }
            (Err(e), false) if e == import::CROWDED => {
                if snapshot(root) != before {
                    failures.push(format!("{album}: refused, but the library changed"));
                }
            }
            (got, _) => failures.push(format!("{album}: {got:?}")),
        }
        if let Err(e) = crowded_albums(root) {
            failures.push(format!("{album}: {e}"));
        }
    }
    report(&failures, 2);
}

/// The real flow: the half imported, the rest numbered 1 to 6 imported after it as its
/// own album ("Glass Orchard [FLAC]"), then Split albums' Put after, in either order.
/// "[FLAC]" is a rip's note, so no name is asked: it's one album under the half's name,
/// album artist and year.
#[test]
fn put_after_an_own_album_keeps_the_halfs_name() {
    let half = Copy { numbers: Numbers::FromOne, total: None, ..Copy::first() };
    let rest = Copy { album: format!("{ALBUM} [FLAC]"), ..half.clone() };
    let (first, later) = ((0..6).collect::<Vec<_>>(), (6..12).collect::<Vec<_>>());
    let mut failures = Vec::new();
    for after in [ALBUM.to_owned(), rest.album.clone()] {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let root = root.path();
        IMPORTS.with(|i| i.borrow_mut().clear());
        first_half(root, staging.path(), &half, &first);
        record_imports(root, 1_000);
        // As a download comes, with more tags than delune writes.
        let staged = stage_edited(&rest, &staging.path().join("rest"), &later, |_, c| {
            c.push(("LABEL".into(), "Harbor Tapes".into()));
            c.push(("GENRE".into(), "Dream Pop".into()));
        });
        let own = ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() };
        if let Err(e) = import(root, &staged, &own) {
            failures.push(format!("after {after}: its own album: {e}"));
            continue;
        }
        record_imports(root, 2_000);
        let findings = split_scan(root).findings;
        let Some(finding) = findings.iter().find(|f| f.orders.iter().any(|o| o.after == after)) else {
            failures.push(format!("after {after}: no such order: {findings:?}"));
            continue;
        };
        if finding.orders.iter().any(|o| o.keep.is_some()) {
            failures.push(format!("after {after}: asks which name: {:?}", finding.orders));
        }
        let picked = splits::Finding { after: Some(after.clone()), ..finding.clone() };
        if let Err(e) = splits::apply(root, &picked) {
            failures.push(format!("after {after}: {e}"));
            continue;
        }
        if let Err(e) = one_album(root, &first, &later).and_then(|()| crowded_albums(root)) {
            failures.push(format!("after {after}: {e}"));
        }
        for file in library(root) {
            let read = album_tags::read(&file).unwrap();
            let get = |f| read.values.get(&f).and_then(|v| v.first()).cloned();
            let got =
                (get(album_tags::Field::Album), get(album_tags::Field::AlbumArtist), get(album_tags::Field::Year));
            let want = (Some(ALBUM.to_owned()), Some(ARTIST.to_owned()), Some("1998".to_owned()));
            if got != want {
                failures.push(format!("after {after}: {} is {got:?}", song_key(&file)));
                break;
            }
        }
    }
    report(&failures, 2);
}

/// An import put after the half that fails at the end (the rest names another release)
/// is put back as it came: the library unchanged, and the download's own numbers, 1 to 6
/// with no totals, not the 7 to 12 "of 12" it was given, so Review checks it as it was.
#[test]
fn an_undone_import_puts_back_the_downloads_own_numbers() {
    let half = Copy {
        numbers: Numbers::FromOne,
        total: None,
        release: Some("77777777-aaaa-4aaa-8aaa-777777777777".into()),
        ..Copy::first()
    };
    let rest = Copy { release: Some("88888888-bbbb-4bbb-8bbb-888888888888".into()), ..half.clone() };
    let path = PATHS.iter().find(|p| p.name == "missing songs, no tracklist").unwrap();
    let (root, _staging, staged) =
        set_up(Place::Imported, &half, &rest, &(0..6).collect::<Vec<_>>(), &(6..12).collect::<Vec<_>>());
    let root = root.path();
    let (mut context, _) = context_for(root, path, &staged, &half, None);
    context.after = true;
    context.target = false;
    let before = snapshot(root);
    let own = |t: &StagedTrack| {
        let read = album_tags::read(&t.path).unwrap();
        (read.disc, read.track, read.track_total)
    };
    let numbers: Vec<_> = staged.iter().map(own).collect();
    let plan = import::plan(&staged, &[], &context, &template(), &NamingOptions::default());
    assert!(plan.tracks.iter().all(|t| t.fields.track > 6), "put after: {:?}", plan.tracks);
    let error = import::execute(&plan, root).unwrap_err();
    assert!(matches!(error, import::ImportError::Album(_)), "{error}");
    assert_eq!(snapshot(root), before, "the library is as it was");
    assert_eq!(staged.iter().map(own).collect::<Vec<_>>(), numbers, "the download's own numbers");
}

/// A library with the half (`half` of `first`) imported, then the rest (`rest` of
/// `later`, as a download comes, with more tags than delune writes) imported as its own
/// album, as Review does; delune's record of both imports when `records`.
fn half_then_own_album(half: &Copy, first: &[usize], rest: &Copy, later: &[usize], records: bool) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    IMPORTS.with(|i| i.borrow_mut().clear());
    first_half(root.path(), staging.path(), half, first);
    if records {
        record_imports(root.path(), 1_000);
    }
    let staged = stage_edited(rest, &staging.path().join("rest"), later, |_, c| {
        c.push(("LABEL".into(), "Harbor Tapes".into()));
    });
    let own = ReleaseContext { source: "Soulseek".into(), ..ReleaseContext::default() };
    import(root.path(), &staged, &own).expect("imported as its own album");
    if records {
        record_imports(root.path(), 2_000);
    }
    root
}

/// Every action Split albums offers for `finding`: Fix as it is, Fix keeping each name,
/// or each order with its name.
fn offered(finding: &splits::Finding) -> Vec<splits::Finding> {
    let mut out = Vec::new();
    if finding.blocked.is_none() && finding.spellings.is_empty() {
        out.push(finding.clone());
    }
    if finding.blocked.is_none() {
        for name in &finding.spellings {
            out.push(splits::Finding { keep: Some(name.clone()), ..finding.clone() });
        }
    }
    for order in &finding.orders {
        out.push(splits::Finding { after: Some(order.after.clone()), keep: order.keep.clone(), ..finding.clone() });
    }
    out
}

/// What pressing `action` would end the album as: the name it keeps.
fn kept_name(action: &splits::Finding) -> String {
    action.keep.clone().unwrap_or_else(|| action.album.clone())
}

/// The half and a rest with `rest` of its songs in the one folder, as a hand-made
/// library has them.
fn one_folder(half: &Copy, first: &[usize], rest: &Copy, later: &[usize]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    IMPORTS.with(|i| i.borrow_mut().clear());
    let dir = root.path().join(format!("{ARTIST}/1998 - {ALBUM}"));
    stage_edited(half, &dir, first, |_, _| {});
    stage_edited(rest, &dir, later, |_, c| c.push(("LABEL".into(), "Harbor Tapes".into())));
    root
}

/// Each song's album name.
fn album_names(root: &Path) -> BTreeMap<String, Option<String>> {
    library(root)
        .iter()
        .map(|f| {
            let read = album_tags::read(f).unwrap();
            (song_key(f), read.values.get(&album_tags::Field::Album).and_then(|v| v.first()).cloned())
        })
        .collect()
}

/// Every action Split albums offers for the library `build` makes, pressed as previewed
/// on the library as it was scanned: it works, and ends one album under the name it
/// said, no two songs at a track. Then Fix all on it: it renames a song only to the name
/// a finding it fixes showed, and only when the names differ by no more than a format or
/// disc note (`bare`); else it leaves every name, for someone to pick. How many actions.
fn every_action_works(
    case: &str,
    build: &dyn Fn() -> TempDir,
    first: &[usize],
    later: &[usize],
    bare: bool,
    failures: &mut Vec<String>,
) -> usize {
    let mut count = 0;
    let scanned = build();
    let findings = split_scan(scanned.path()).findings;
    for finding in &findings {
        for action in offered(finding) {
            count += 1;
            let what = format!("{case}: keep {:?} after {:?}", action.keep, action.after);
            // The library as it was scanned, every time.
            let root = build();
            let root = root.path();
            let action =
                split_scan(root).findings.into_iter().find(|f| f.key == finding.key).map_or(action.clone(), |f| {
                    splits::Finding { keep: action.keep.clone(), after: action.after.clone(), ..f }
                });
            if let Err(e) = splits::apply(root, &action) {
                failures.push(format!("{what}: {e}"));
                continue;
            }
            if let Err(e) = one_album(root, first, later).and_then(|()| crowded_albums(root)) {
                failures.push(format!("{what}: {e}"));
            }
            let names: BTreeSet<Option<String>> = snapshot(root).into_iter().map(|(_, a, ..)| a).collect();
            if names != BTreeSet::from([Some(kept_name(&action))]) {
                failures.push(format!("{what}: named {names:?}"));
            }
        }
    }
    let root = build();
    let root = root.path();
    let before = album_names(root);
    let shown: BTreeSet<String> = split_scan(root)
        .findings
        .into_iter()
        .filter(|f| f.blocked.is_none() && !f.asks && f.spellings.is_empty())
        .map(|f| f.album)
        .collect();
    if let Err(e) = fix_all(root) {
        failures.push(format!("{case}: Fix all: {e}"));
    }
    for (song, name) in album_names(root) {
        let was = before.get(&song).cloned().flatten();
        if name != was && (!bare || !name.as_ref().is_some_and(|n| shown.contains(n))) {
            failures.push(format!("{case}: Fix all renamed {song} from {was:?} to {name:?}, shown {shown:?}"));
        }
    }
    count
}

/// Every action Split albums offers, for the half and a rest beside it under every kind
/// of other name, numbered on or from 1: imported as its own album, half and half or a
/// third and the rest, with delune's records or none; or in the half's own folder. See
/// [`every_action_works`]. Nothing is refused while the library is as it was.
#[test]
fn every_action_split_albums_offers_works_as_previewed() {
    let halves = [ALBUM, "Glass Orchard (Deluxe Edition)"];
    let rests = [
        "Glass Orchard [FLAC]",
        "Glass Orchard [24-96]",
        "Glass Orchard (2011 Remaster)",
        "Glass Orchard",
        "Glass Orchard (Deluxe Edition)",
    ];
    // Exactly the other with a format note: the one without, with no one asked.
    let bare_of = |n: &str| merge::album_name(&merge::album_disc(n).0).to_owned();
    let bare = |a: &str, b: &str| bare_of(a) == b || bare_of(b) == a;
    let mut failures = Vec::new();
    let mut count = 0;
    for half_name in halves {
        for rest_name in rests.iter().filter(|r| **r != half_name) {
            for numbers in [Numbers::FromOne, Numbers::Tagged] {
                let half = Copy { album: half_name.into(), numbers: Numbers::FromOne, total: None, ..Copy::first() };
                let rest = Copy { album: (*rest_name).into(), numbers, total: None, ..Copy::first() };
                let plain = bare(half_name, rest_name);
                for split in [4, 6] {
                    let (first, later) = ((0..split).collect::<Vec<_>>(), (split..12).collect::<Vec<_>>());
                    for records in [true, false] {
                        let case = format!("{half_name} + {rest_name}, {numbers:?}, {split} first, records {records}");
                        let build = || half_then_own_album(&half, &first, &rest, &later, records);
                        count += every_action_works(&case, &build, &first, &later, plain, &mut failures);
                    }
                }
                // One folder: four plain songs, then eight under the other name.
                if half_name == ALBUM && rest_name != &ALBUM {
                    let (first, later) = ((0..4).collect::<Vec<_>>(), (4..12).collect::<Vec<_>>());
                    let case = format!("one folder, {half_name} + {rest_name}, {numbers:?}");
                    let build = || one_folder(&half, &first, &rest, &later);
                    count += every_action_works(&case, &build, &first, &later, plain, &mut failures);
                }
            }
        }
    }
    assert!(count > 0);
    report(&failures, count);
}

/// The half and a rest under another name, joined by Split albums: four plain songs and
/// eight "[24-96]", a rip's note, keep the plain name with no one asked; a "(2011
/// Remaster)", and a "(Deluxe Edition)" half and a plain rest, ask which name to keep,
/// the half's first (delune imported it first; with no record, the name with no note).
/// Whatever is kept, both orders end one album under it, with the half's album artist
/// and year.
#[test]
fn a_join_of_two_names_asks_which_and_keeps_the_one_picked() {
    // Each case, and the name offered first with records and without; none for no picker.
    let cases = [
        (ALBUM, "Glass Orchard [24-96]", 4, None),
        (ALBUM, "Glass Orchard (2011 Remaster)", 6, Some((ALBUM, ALBUM))),
        ("Glass Orchard (Deluxe Edition)", ALBUM, 6, Some(("Glass Orchard (Deluxe Edition)", ALBUM))),
    ];
    let mut failures = Vec::new();
    let mut count = 0;
    for (half_name, rest_name, split, firsts) in cases {
        for records in [true, false] {
            let half = Copy { album: half_name.into(), numbers: Numbers::FromOne, total: None, ..Copy::first() };
            let rest = Copy { album: rest_name.into(), numbers: Numbers::FromOne, total: None, ..Copy::first() };
            let (first, later) = ((0..split).collect::<Vec<_>>(), (split..12).collect::<Vec<_>>());
            let case = format!("{half_name} + {rest_name}, records {records}");
            let root = half_then_own_album(&half, &first, &rest, &later, records);
            let findings = split_scan(root.path()).findings;
            let [finding] = findings.as_slice() else {
                failures.push(format!("{case}: {findings:?}"));
                continue;
            };
            let names: Vec<String> = if finding.orders.is_empty() {
                finding.spellings.clone()
            } else {
                let mut names: Vec<String> = Vec::new();
                for keep in finding.orders.iter().filter_map(|o| o.keep.clone()) {
                    if !names.contains(&keep) {
                        names.push(keep);
                    }
                }
                names
            };
            let want_first = firsts.map(|(with, without)| if records { with } else { without });
            if want_first.map_or(!names.is_empty(), |want| names.len() != 2 || names[0] != want) {
                failures.push(format!("{case}: offers {names:?}"));
                continue;
            }
            for action in offered(finding) {
                count += 1;
                let what = format!("{case}: keep {:?} after {:?}", action.keep, action.after);
                let root = half_then_own_album(&half, &first, &rest, &later, records);
                let root = root.path();
                let fresh = split_scan(root).findings.into_iter().next().unwrap();
                let action = splits::Finding { keep: action.keep.clone(), after: action.after.clone(), ..fresh };
                if let Err(e) = splits::apply(root, &action) {
                    failures.push(format!("{what}: {e}"));
                    continue;
                }
                if let Err(e) = one_album(root, &first, &later).and_then(|()| crowded_albums(root)) {
                    failures.push(format!("{what}: {e}"));
                }
                let want = (Some(kept_name(&action)), Some(ARTIST.to_owned()), Some("1998".to_owned()));
                for file in library(root) {
                    let read = album_tags::read(&file).unwrap();
                    let get = |f| read.values.get(&f).and_then(|v| v.first()).cloned();
                    let got = (
                        get(album_tags::Field::Album),
                        get(album_tags::Field::AlbumArtist),
                        get(album_tags::Field::Year),
                    );
                    if got != want {
                        failures.push(format!("{what}: {} is {got:?}", song_key(&file)));
                        break;
                    }
                }
            }
        }
    }
    report(&failures, count);
}
