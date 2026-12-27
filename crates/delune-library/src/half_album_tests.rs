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

use crate::album_tags::{self, Field};
use crate::import::{self, ReleaseContext, StagedTrack};
use crate::merge::{self, ListedTrack};
use crate::naming::{NamingOptions, Template};
use crate::{health, splits, trash};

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

fn song(i: usize) -> &'static str {
    if i < SONGS.len() { SONGS[i] } else { BONUS[i - SONGS.len()] }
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
    disc: Option<u32>,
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
            disc: None,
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
        };
        if let Some(n) = number {
            out.push(("TRACKNUMBER", n.to_string()));
        }
        if let Some(d) = self.disc {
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
    let plan = import::plan(tracks, &[], context, &template(), &NamingOptions::default());
    import::execute(&plan, root).map_err(|e| e.to_string())
}

/// What the split albums page would list, and its Fix all, run once.
fn fix_all(root: &Path) -> Result<(), String> {
    let tags = splits::scan(root);
    let found = health::scan(root);
    let listed: BTreeSet<&String> = tags.findings.iter().flat_map(|f| &f.folders).collect();
    let folders: Vec<&health::Finding> = found
        .findings
        .iter()
        .filter(|f| matches!(f.kind, health::Kind::SplitAlbum | health::Kind::MixedAlbum))
        .filter(|f| !f.folders.iter().any(|d| listed.contains(d)))
        .collect();
    let batch = trash::batch_name();
    for finding in tags.findings.iter().filter(|f| f.blocked.is_none()) {
        splits::apply_in(root, finding, &batch, false).map_err(|e| e.to_string())?;
    }
    for finding in folders {
        // A tag fix above may already have settled it.
        if health::still(root, finding) {
            health::fix_in(root, finding, &batch, false).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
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
    let mut listed: Vec<String> =
        splits::scan(root).findings.iter().map(|f| format!("split {:?} {:?}", f.folders, f.blocked)).collect();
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
#[test]
fn half_an_album_and_the_rest_are_one_album_after_the_split_fix() {
    let half: Vec<usize> = (0..6).collect();
    let later = Copy { year: Some("2008".into()), date: Some("2008-03-01".into()), ..Copy::first() };
    for (case, rest) in
        [("the rest", (6..12).collect::<Vec<usize>>()), ("the rest and one song again", (5..12).collect())]
    {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        first_half(root.path(), staging.path(), &Copy::first(), &half);
        let staged = later.stage(&staging.path().join("rest"), &rest);
        let context = joined_as_before(root.path(), &staged, false);
        import(root.path(), &staged, &context).unwrap_or_else(|e| panic!("{case}: {e}"));
        fix_all(root.path()).unwrap_or_else(|e| panic!("{case}: {e}"));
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

/// The context the server builds for `path`: what the staged tracks join.
fn context_for(root: &Path, path: &Way, staged: &[StagedTrack], half: &Copy) -> ReleaseContext {
    let options = NamingOptions::default();
    let library_artist = half.album_artist.clone().unwrap_or_else(|| half.artist.clone());
    let (existing, fills_in) = if path.target {
        let found = merge::find_existing(root, &template(), &options, &library_artist, &half.album, None, None);
        let found = found.map(|f| {
            let year =
                merge::Edition::of_folder(&root.join(&f.folder)).and_then(|e| e.year).and_then(|y| y.parse().ok());
            merge::ExistingAlbum { year: year.or(f.year), ..f }
        });
        (found, true)
    } else {
        let reads: Vec<(PathBuf, album_tags::Read)> =
            staged.iter().map(|t| (t.path.clone(), album_tags::read(&t.path).unwrap())).collect();
        let reference = album_tags::reference(&reads.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>());
        let tag = |f: Field| reference.get(&f).and_then(|v| v.first()).cloned();
        let mut names = Vec::new();
        if path.known {
            names.push((library_artist.clone(), half.album.clone()));
        }
        if let Some(artist) = path.called.0 {
            names.push((artist.to_owned(), path.called.1.to_owned()));
        }
        if let (Some(artist), Some(album)) =
            (tag(Field::AlbumArtist).or_else(|| reads.iter().find_map(|(_, r)| r.artist.clone())), tag(Field::Album))
        {
            names.push((artist, album));
        }
        names.dedup();
        let year = path.known.then(|| half.year.as_deref().and_then(|y| y.parse().ok())).flatten();
        let joining = merge::joining(root, &template(), &options, &names, year, &reads);
        (joining.existing, joining.fills_in)
    };
    let tracklist = if existing.is_some() && path.tracklist { tracklist() } else { Vec::new() };
    ReleaseContext {
        artist: path.called.0.map(str::to_owned),
        album: path.called.1.to_owned(),
        source: path.name.to_owned(),
        target: fills_in && existing.is_some(),
        existing,
        tracklist,
    }
}

/// Where the first half is.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// Imported by delune, by the naming template.
    Imported,
    /// A folder someone named by hand.
    Named(&'static str),
}

/// Run one case: the first half, the rest by `path`, Fix all. `None` when it ends as it
/// should, else what went wrong.
fn run(path: &Way, place: Place, half: &Copy, rest: &Copy, first: &[usize], later: &[usize]) -> Option<String> {
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let root = root.path();
    match place {
        Place::Imported => first_half(root, staging.path(), half, first),
        Place::Named(folder) => {
            half.stage(&root.join(folder), first);
        }
    }
    let staged = rest.stage(&staging.path().join("rest"), later);
    let context = context_for(root, path, &staged, half);
    if let Err(e) = import(root, &staged, &context) {
        return Some(format!("the import failed: {e}"));
    }
    if let Err(e) = fix_all(root) {
        return Some(format!("the fix failed: {e}"));
    }
    let after = outcome(root);
    let all: BTreeSet<usize> = first.iter().chain(later).copied().collect();
    let wanted = keys(&all.into_iter().collect::<Vec<_>>());
    if after.albums.len() != 1 {
        return Some(format!("{} albums: {:?}", after.albums.len(), after.albums));
    }
    if after.songs != wanted {
        return Some(format!("songs {:?}", after.songs));
    }
    if !after.listed.is_empty() {
        return Some(format!("still listed: {:?}", after.listed));
    }
    None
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
        ("a disc number", with(&|c| c.disc = Some(1))),
        ("no titles", with(&|c| c.titles = Titles::Missing)),
        ("titles in capitals", with(&|c| c.titles = Titles::Upper)),
        ("titles punctuated", with(&|c| c.titles = Titles::Punctuated)),
        ("hi-res", with(&|c| (c.bits, c.rate) = (24, 96_000))),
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

/// Run every case, a few at once, and fail with every one that went wrong.
fn run_all(cases: &[Case]) {
    let threads = std::thread::available_parallelism().map_or(4, usize::from).clamp(2, 8);
    let failures = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(c) = cases.get(i) else { break };
                    if let Some(why) = run(&c.path, c.place, &c.half, &c.rest, &c.first, &c.later) {
                        failures.lock().unwrap().push(format!("{}: {why}", c.name));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    report(&failures, cases.len());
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
    assert!(cases.len() > 900);
    run_all(&cases);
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

/// Two whole, different editions of one album stay two albums, by every way in that
/// isn't aimed at the library's: nothing moves, nothing goes, nothing is listed.
#[test]
fn two_whole_editions_stay_two() {
    let first = Copy::first();
    let whole: Vec<usize> = (0..12).collect();
    let editions = [
        (
            "a 2008 reissue",
            Copy { year: Some("2008".into()), date: Some("2008".into()), ..first.clone() },
            whole.clone(),
        ),
        (
            "a deluxe edition with bonus songs",
            Copy {
                album: "Glass Orchard (Deluxe Edition)".into(),
                year: Some("2010".into()),
                date: Some("2010".into()),
                ..first.clone()
            },
            (0..14).collect(),
        ),
        (
            "a remaster with its own release id",
            Copy {
                titles: Titles::Punctuated,
                release: Some("44444444-dddd-4ddd-8ddd-444444444444".into()),
                year: Some("2011".into()),
                date: Some("2011".into()),
                ..first.clone()
            },
            whole.clone(),
        ),
        (
            "an edition tagged as one",
            Copy {
                version: Some("2011 Remaster".into()),
                year: Some("2011".into()),
                date: Some("2011".into()),
                ..first.clone()
            },
            whole.clone(),
        ),
    ];
    let mut failures = Vec::new();
    let mut cases = 0;
    for path in PATHS.iter().filter(|p| !p.target) {
        for (name, edition, songs) in &editions {
            cases += 1;
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            first_half(root.path(), staging.path(), &first, &whole);
            let staged = edition.stage(&staging.path().join("rest"), songs);
            let context = context_for(root.path(), path, &staged, &first);
            if context.existing.is_some() {
                failures.push(format!("{} / {name}: joined the library's edition", path.name));
                continue;
            }
            if let Err(e) = import(root.path(), &staged, &context) {
                failures.push(format!("{} / {name}: the import failed: {e}", path.name));
                continue;
            }
            fix_all(root.path()).unwrap();
            let after = outcome(root.path());
            let files = library(root.path()).len();
            if after.albums.len() != 2 || files != 12 + songs.len() || !after.listed.is_empty() {
                failures.push(format!(
                    "{} / {name}: {} albums, {files} files, {:?}",
                    path.name,
                    after.albums.len(),
                    after.listed
                ));
            }
        }
    }
    report(&failures, cases);
}
