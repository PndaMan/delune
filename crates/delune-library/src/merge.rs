//! Adding tracks to an album the library already has.
//!
//! Tracks downloaded to fill gaps must land in the album's existing folder and carry
//! the same album tags, or Navidrome shows them as a second album. Albums also get
//! reordered after release (tracks added, moved), so the album's current tracklist
//! decides every track number, including the ones already in the library.

use std::path::{Path, PathBuf};

use delune_core::Quality;
use serde::{Deserialize, Serialize};

use crate::inspect;
use crate::naming::{NamingOptions, Template, TrackFields};

/// The library's copy of an album, as found on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExistingAlbum {
    /// Relative to the library root, `/`-separated.
    pub folder: String,
    pub album_artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub tracks: Vec<ExistingTrack>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExistingTrack {
    /// File name inside the album folder.
    pub file: String,
    pub title: String,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    /// How many tracks its tags say the album has.
    #[serde(default)]
    pub track_total: Option<u32>,
    pub quality: Option<Quality>,
}

/// One track of an album's current tracklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedTrack {
    pub position: u32,
    pub title: String,
}

/// An existing file getting a new number (and so a new name).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renumber {
    /// Relative to the library root, `/`-separated.
    pub from: String,
    pub to: String,
    pub track: u32,
    pub old_track: Option<u32>,
}

const AUDIO: &[&str] = &["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape"];

/// Words that make a bracketed part of a title a note rather than part of the name:
/// "(feat. …)" and "[2011 Remaster]" don't make a different song, "(Dapa remix)" does.
const NOTE_WORDS: &[&str] = &[
    "feat",
    "ft",
    "featuring",
    "with",
    "prod",
    "remaster",
    "explicit",
    "clean",
    "bonus",
    "album version",
    "mono",
    "stereo",
];

fn is_note(inner: &str) -> bool {
    let inner = inner.trim().to_lowercase();
    NOTE_WORDS.iter().any(|w| inner.starts_with(w) || (w.len() > 4 && inner.contains(w)))
}

/// A comparison key: case, accents, punctuation and bracketed notes don't count.
#[must_use]
pub fn title_key(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(start) = rest.find(['(', '[']) {
        push_key(&mut out, &rest[..start]);
        let close = if rest.as_bytes()[start] == b'(' { ')' } else { ']' };
        let Some(end) = rest[start..].find(close).map(|e| start + e) else {
            rest = &rest[start + 1..];
            continue;
        };
        let inner = &rest[start + 1..end];
        if !is_note(inner) {
            push_key(&mut out, inner);
        }
        rest = &rest[end + 1..];
    }
    push_key(&mut out, rest);
    out
}

fn push_key(out: &mut String, text: &str) {
    for c in text.to_lowercase().chars() {
        match c {
            '&' => out.push_str("and"),
            c if c.is_alphanumeric() => out.push(fold(c)),
            _ => {}
        }
    }
}

const fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'ā' => 'a',
        'ç' | 'č' => 'c',
        'è'..='ë' | 'ē' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

/// Words that make a longer title another version of a song rather than the same one.
const VERSION_WORDS: &[&str] = &[
    "remix",
    "mix",
    "edit",
    "version",
    "live",
    "acoustic",
    "instrumental",
    "demo",
    "rework",
    "vip",
    "dub",
    "extended",
];

/// Whether two title keys (from [`title_key`]) name the same song, allowing for extra
/// words on one of them unless those words make it another version.
#[must_use]
pub fn same_song(a: &str, b: &str) -> bool {
    same_title(a, b)
}

/// The song title in a shared file name: "Artist - Album - 03 - Time.flac" and
/// "03. Time.flac" are both "Time".
#[must_use]
pub fn file_title(file_name: &str) -> String {
    let stem = Path::new(file_name).file_stem().and_then(|s| s.to_str()).unwrap_or(file_name).replace('_', " ");
    let parts: Vec<&str> = stem.split(" - ").map(str::trim).collect();
    let is_number = |p: &str| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit());
    if let Some(i) = parts.iter().position(|p| is_number(p))
        && i + 1 < parts.len()
    {
        return parts[i + 1..].join(" - ");
    }
    crate::import::parse_file_name(Path::new(file_name)).1
}

fn same_title(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    long == short
        || (short.len() >= 5
            && long.contains(short)
            && !VERSION_WORDS.iter().any(|w| long.replacen(short, "", 1).contains(w)))
}

/// A title's place in the tracklist. An exact match wins over a loose one, so
/// "Beto's Horns" and "Beto's Horns (Dapa remix)" keep their own places.
#[must_use]
pub fn position(tracklist: &[ListedTrack], title: &str) -> Option<u32> {
    let key = title_key(title);
    let exact = tracklist.iter().find(|t| title_key(&t.title) == key);
    exact
        .or_else(|| {
            let mut loose = tracklist.iter().filter(|t| same_title(&title_key(&t.title), &key));
            let first = loose.next()?;
            // Ambiguous: better to leave the number alone than guess.
            loose.next().is_none().then_some(first)
        })
        .map(|t| t.position)
}

fn is_audio(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
}

fn has_audio(dir: &Path) -> bool {
    audio_count(dir) > 0
}

fn loose(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).map(fold).collect()
}

/// An artist folder's key: "Fred again..", "Fred again._" and "fred again" are one artist,
/// and so are "The Beatles" and "Beatles".
#[must_use]
pub fn artist_key(name: &str) -> String {
    let key = loose(name);
    key.strip_prefix("the").filter(|rest| rest.len() >= 3).map_or(key.clone(), str::to_owned)
}

/// Whether a bracketed part of a folder name is decoration a template or a ripper adds:
/// a year, or a format.
fn is_decoration(inner: &str) -> bool {
    let inner = inner.trim().to_lowercase();
    let year = inner.len() == 4 && inner.chars().all(|c| c.is_ascii_digit());
    let formats = [
        "flac", "mp3", "alac", "aac", "ogg", "opus", "wav", "web", "cd", "vinyl", "lossless", "hi-res", "hires",
        "24bit", "24-bit", "16bit", "320", "v0",
    ];
    year || formats.iter().any(|f| inner.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == *f))
}

/// An album's key, from a title or a folder name, without the year or format a template
/// or ripper adds: `2022 - USB`, `USB (2022)` and `USB [FLAC]` are all `usb`.
#[must_use]
pub fn album_key(name: &str) -> String {
    // A disc or the rip's format at the end isn't another album: "USB CD2", "USB [24-96]".
    let (name, _) = album_disc(name);
    title_key(&album_disc(album_name(&name)).0)
}

/// An album's name from a folder name, as written, without the year or format a
/// template or ripper adds: `1998 - Glass Orchard [FLAC]` is `Glass Orchard`.
#[must_use]
pub fn album_name(name: &str) -> &str {
    let mut s = name.trim();
    if let Some((head, rest)) = s.split_once(" - ")
        && head.len() == 4
        && head.chars().all(|c| c.is_ascii_digit())
    {
        s = rest;
    }
    loop {
        let t = s.trim_end();
        let close = match t.chars().last() {
            Some(')') => '(',
            Some(']') => '[',
            _ => break,
        };
        let Some(open) = t.rfind(close) else { break };
        if !is_decoration(&t[open + 1..t.len() - 1]) {
            break;
        }
        s = &t[..open];
    }
    s.trim()
}

/// Words that make a bracketed or trailing part of an album name a note about the
/// edition rather than part of its name: "(Deluxe Edition)", "[2011 Remaster]".
const EDITION_WORDS: &[&str] = &[
    "deluxe",
    "edition",
    "remaster",
    "remastered",
    "expanded",
    "anniversary",
    "bonus",
    "explicit",
    "clean",
    "special",
    "version",
    "reissue",
    "collector",
    "collectors",
    "mono",
    "stereo",
    "super",
    "track",
    "tracks",
    "the",
    "edit",
    "complete",
    "legacy",
    "limited",
];

fn is_edition_note(inner: &str) -> bool {
    let words: Vec<String> =
        inner.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let note = |w: &String| {
        EDITION_WORDS.contains(&w.as_str())
            || w.chars().all(|c| c.is_ascii_digit())
            || (w.len() > 2 && w[..w.len() - 2].chars().all(|c| c.is_ascii_digit()) && w.ends_with(['h', 't', 'd']))
    };
    !words.is_empty() && (words.iter().all(note) || is_decoration(inner))
}

/// An album's name without its edition notes, year or format: "Glass Orchard (Deluxe
/// Edition)", "Glass Orchard - 2011 Remaster" and "1998 - Glass Orchard \[FLAC\]" are all
/// `glassorchard`. Two pieces of one album may be tagged by different editions.
#[must_use]
pub fn base_album_key(name: &str) -> String {
    let (stripped, _) = album_disc(name);
    let mut s = stripped.trim().to_owned();
    if let Some((head, rest)) = s.split_once(" - ")
        && head.len() == 4
        && head.chars().all(|c| c.is_ascii_digit())
    {
        s = rest.to_owned();
    }
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(start) = rest.find(['(', '[']) {
        out.push_str(&rest[..start]);
        let close = if rest.as_bytes()[start] == b'(' { ')' } else { ']' };
        let Some(end) = rest[start..].find(close).map(|e| start + e) else {
            rest = &rest[start..];
            break;
        };
        if !is_edition_note(&rest[start + 1..end]) {
            out.push_str(&rest[start..=end]);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    let mut s = out.trim().to_owned();
    while let Some((head, tail)) = s.rsplit_once(" - ") {
        if !is_edition_note(tail) {
            break;
        }
        s = head.trim().to_owned();
    }
    let key = title_key(&s);
    if key.is_empty() { title_key(name) } else { key }
}

/// An artist without the guests a track names: "Velvet Harbor feat. Mira Sol" is
/// Velvet Harbor, as Navidrome reads it.
#[must_use]
pub fn main_artist(name: &str) -> &str {
    let lower = name.to_lowercase();
    let cut = [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " (feat", " [feat", " (ft", " with "]
        .iter()
        .filter_map(|m| lower.find(m))
        .min();
    // Lowercasing can change byte offsets for some scripts: only cut where it lines up.
    match cut {
        Some(at) if lower.len() == name.len() && name.is_char_boundary(at) => name[..at].trim(),
        _ => name.trim(),
    }
}

/// Whether an album artist names a compilation.
#[must_use]
pub fn is_various(name: &str) -> bool {
    matches!(loose(name).as_str(), "variousartists" | "various" | "va" | "compilation" | "compilations")
}

/// What one piece of an album holds, for telling whether two pieces are one album.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Songs {
    /// Title keys (see [`song_key`]).
    pub titles: std::collections::BTreeSet<String>,
    /// Disc and track number of each track that has one.
    pub places: std::collections::BTreeSet<(u32, u32)>,
    /// Tracks without a number.
    pub unnumbered: usize,
    /// Tracks whose number another of its tracks has too.
    pub doubled: usize,
    /// The track totals its tracks name, per disc.
    pub totals: std::collections::BTreeSet<(u32, u32)>,
    /// The years its tracks name.
    pub years: std::collections::BTreeSet<String>,
    /// The MusicBrainz releases its tracks name, lowercased.
    pub releases: std::collections::BTreeSet<String>,
    /// Its album's whole names (see [`edition_key`]).
    pub names: std::collections::BTreeSet<String>,
    /// The discs its album's names say ("Glass Orchard CD2").
    pub named_discs: std::collections::BTreeSet<u32>,
    /// The discs its disc tags say.
    pub tagged_discs: std::collections::BTreeSet<u32>,
    /// Tracks without a disc tag.
    pub untagged_discs: usize,
}

impl Songs {
    /// What these tracks hold.
    #[must_use]
    pub fn of<'a>(tracks: impl IntoIterator<Item = &'a (PathBuf, crate::album_tags::Read)>) -> Self {
        let mut songs = Self::default();
        for (path, read) in tracks {
            songs.add(path, read);
        }
        songs.titles.remove("");
        songs
    }

    /// Add one track.
    pub fn add(&mut self, path: &Path, read: &crate::album_tags::Read) {
        use crate::album_tags::Field;
        let first = |f: Field| read.values.get(&f).and_then(|v| v.first()).map(String::as_str);
        self.titles.insert(song_key(read.title.as_deref(), path));
        let disc = disc_of(read);
        match read.track {
            Some(n) if n > 0 => {
                if !self.places.insert((disc, n)) {
                    self.doubled += 1;
                }
            }
            _ => self.unnumbered += 1,
        }
        if let Some(total) = read.track_total.filter(|t| *t > 0) {
            self.totals.insert((disc, total));
        }
        if let Some(year) = first(Field::Year).or_else(|| first(Field::Date)).and_then(|y| y.get(..4)) {
            self.years.insert(year.to_owned());
        }
        if let Some(release) = first(Field::ReleaseId) {
            self.releases.insert(release.trim().to_lowercase());
        }
        if let Some(album) = first(Field::Album) {
            let (base, disc) = album_disc(album);
            self.names.insert(edition_key(&base));
            self.named_discs.extend(disc);
        }
        match read.disc.filter(|d| *d > 0) {
            Some(d) => {
                self.tagged_discs.insert(d);
            }
            None => self.untagged_discs += 1,
        }
    }

    /// Both together.
    #[must_use]
    pub fn with(mut self, other: &Self) -> Self {
        self.doubled += other.doubled + self.places.intersection(&other.places).count();
        self.titles.extend(other.titles.iter().cloned());
        self.places.extend(other.places.iter().copied());
        self.unnumbered += other.unnumbered;
        self.totals.extend(other.totals.iter().copied());
        self.years.extend(other.years.iter().cloned());
        self.releases.extend(other.releases.iter().cloned());
        self.names.extend(other.names.iter().cloned());
        self.named_discs.extend(other.named_discs.iter().copied());
        self.tagged_discs.extend(other.tagged_discs.iter().copied());
        self.untagged_discs += other.untagged_discs;
        self
    }

    /// Whether the two name the same release: the same year, or neither names one, and
    /// the same release id, or neither names one. One naming a year or release id the
    /// other doesn't proves nothing. A release id only one names is let off when both
    /// name one year.
    fn same_release(&self, other: &Self) -> bool {
        let agree = |a: &std::collections::BTreeSet<String>, b: &std::collections::BTreeSet<String>| {
            (a.is_empty() && b.is_empty()) || !a.is_disjoint(b)
        };
        let years = agree(&self.years, &other.years);
        let one_year = !self.years.is_empty() && years;
        let releases = agree(&self.releases, &other.releases)
            || (one_year && (self.releases.is_empty() || other.releases.is_empty()));
        years && releases
    }

    /// Whether the two fit one tracklist: every track numbered, no place taken twice,
    /// both name the same track total for each disc and every place is within it.
    pub(crate) fn one_tracklist(&self, other: &Self) -> bool {
        let gaps = self.unnumbered + other.unnumbered + self.doubled + other.doubled;
        if gaps > 0 || self.places.is_empty() || other.places.is_empty() {
            return false;
        }
        if !self.places.is_disjoint(&other.places) {
            return false;
        }
        let total = |s: &Self, disc: u32| {
            let named: Vec<u32> = s.totals.iter().filter(|(d, _)| *d == disc).map(|(_, t)| *t).collect();
            if named.len() == 1 { Some(named[0]) } else { None }
        };
        self.places
            .iter()
            .chain(&other.places)
            .map(|(d, _)| *d)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .all(|disc| match (total(self, disc), total(other, disc)) {
                (Some(a), Some(b)) if a == b => {
                    self.places.iter().chain(&other.places).filter(|(d, _)| *d == disc).all(|(_, n)| *n <= a)
                }
                _ => false,
            })
    }

    /// Whether the two number one tracklist with no track total to go by: every track
    /// numbered, no place taken twice, and on each disc together they're 1 to its last
    /// number, with no gap.
    pub(crate) fn numbered_through(&self, other: &Self) -> bool {
        let gaps = self.unnumbered + other.unnumbered + self.doubled + other.doubled;
        if gaps > 0 || self.places.is_empty() || other.places.is_empty() || !self.places.is_disjoint(&other.places) {
            return false;
        }
        let all: std::collections::BTreeSet<(u32, u32)> = self.places.union(&other.places).copied().collect();
        let discs: std::collections::BTreeSet<u32> = all.iter().map(|(d, _)| *d).collect();
        discs.into_iter().all(|disc| {
            let numbers: Vec<u32> = all.iter().filter(|(d, _)| *d == disc).map(|(_, n)| *n).collect();
            numbers.iter().zip(1..).all(|(n, want)| *n == want)
        })
    }

    /// Whether `other` fills in the album this holds, so they're pieces of one album:
    ///
    /// - no song in common, and both name one release (see `same_release`) or fit one
    ///   tracklist: the rest of it; neither, and no place numbered in both: maybe the
    ///   rest, maybe another album ([`Fill::Unsure`]);
    /// - a few songs in common, each with songs of its own: halves that overlap;
    /// - one holds all of the other's songs and at least twice as many, under the same
    ///   name: half a copy and a whole one.
    ///
    /// Two whole editions share most of their songs, and two albums of one name number
    /// the same places with other songs, so those stay two.
    ///
    /// Where their names say other discs ("Glass Orchard" and "Glass Orchard (Disc 2)"),
    /// they're sure only as two discs that fit together: both named for their discs, or
    /// both tagged with theirs, of one release, no song or place in both. Otherwise at
    /// most [`Fill::Unsure`].
    #[must_use]
    pub fn fills_in(&self, other: &Self) -> Fill {
        let fill = self.fills_in_by_songs(other);
        if self.named_discs == other.named_discs {
            return fill;
        }
        let apart = |a: &std::collections::BTreeSet<u32>, b: &std::collections::BTreeSet<u32>| {
            !a.is_empty() && !b.is_empty() && a.is_disjoint(b)
        };
        let named = apart(&self.named_discs, &other.named_discs);
        let tagged =
            self.untagged_discs == 0 && other.untagged_discs == 0 && apart(&self.tagged_discs, &other.tagged_discs);
        let fit = (named || tagged)
            && self.titles.is_disjoint(&other.titles)
            && self.places.is_disjoint(&other.places)
            && self.doubled + other.doubled == 0
            && self.same_release(other);
        match fill {
            _ if fit => Fill::Yes,
            Fill::No => Fill::No,
            Fill::Yes | Fill::Unsure => Fill::Unsure,
        }
    }

    fn fills_in_by_songs(&self, other: &Self) -> Fill {
        let (have, arriving) = (&self.titles, &other.titles);
        if have.is_empty() || arriving.is_empty() {
            return Fill::No;
        }
        let shared = have.intersection(arriving).count();
        let (small, big) =
            if have.len() <= arriving.len() { (have.len(), arriving.len()) } else { (arriving.len(), have.len()) };
        if shared == 0 {
            // Both number the same places with other songs: two albums, unless they're
            // one release whose songs are named differently.
            if !self.places.is_disjoint(&other.places) {
                return if self.same_release(other) { Fill::Unsure } else { Fill::No };
            }
            return if self.same_release(other) || self.one_tracklist(other) { Fill::Yes } else { Fill::Unsure };
        }
        let yes = if shared == small {
            !self.names.is_disjoint(&other.names) && small * 2 <= big
        } else {
            shared * 2 < small
        };
        if yes { Fill::Yes } else { Fill::No }
    }
}

/// Whether one piece of an album fills another in (see [`Songs::fills_in`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Yes,
    No,
    /// No song in common, nothing to show they're one release or one tracklist, and
    /// nothing to show they aren't: the rest of it, or another album of the same name.
    /// Left apart until someone says.
    Unsure,
}

/// Every folder of the album under any spelling of the artist's folder, whatever edition
/// its name says: "Glass Orchard" and "Glass Orchard (Deluxe Edition)" both. Fullest first.
#[must_use]
pub fn piece_folders(root: &Path, artist: &str, album: &str) -> Vec<PathBuf> {
    let (wanted_artist, wanted_album) = (artist_key(main_artist(artist)), base_album_key(album));
    if wanted_artist.is_empty() || wanted_album.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found: Vec<(usize, PathBuf)> = Vec::new();
    for artist_dir in entries.flatten().map(|e| e.path()) {
        let matches = artist_dir.is_dir()
            && artist_dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| artist_key(n) == wanted_artist);
        if !matches {
            continue;
        }
        let Ok(albums) = std::fs::read_dir(&artist_dir) else { continue };
        for dir in albums.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let name = dir.file_name().and_then(|n| n.to_str()).map(base_album_key).unwrap_or_default();
            let count = audio_count(&dir);
            if name == wanted_album && count > 0 {
                found.push((count, dir));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, dir)| dir).collect()
}

fn audio_count(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| entries.flatten().filter(|e| is_audio(&e.path())).count())
}

/// Every folder in the library holding this album: under any spelling of the artist's
/// folder, whatever year or format the folder name carries. Fullest first.
#[must_use]
pub fn album_folders(root: &Path, album_artist: &str, album: &str) -> Vec<PathBuf> {
    let (wanted_artist, wanted_album) = (artist_key(album_artist), album_key(album));
    if wanted_artist.is_empty() || wanted_album.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found: Vec<(usize, PathBuf)> = Vec::new();
    for artist_dir in entries.flatten().map(|e| e.path()) {
        let matches = artist_dir.is_dir()
            && artist_dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| artist_key(n) == wanted_artist);
        if !matches {
            continue;
        }
        let Ok(albums) = std::fs::read_dir(&artist_dir) else { continue };
        for dir in albums.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let name = dir.file_name().and_then(|n| n.to_str()).map(album_key).unwrap_or_default();
            let count = audio_count(&dir);
            if name == wanted_album && count > 0 {
                found.push((count, dir));
            }
        }
    }
    // Fullest first; the path breaks ties, so the answer doesn't depend on disk order.
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, dir)| dir).collect()
}

/// Which release an album is, for matching it to another: its MusicBrainz release id
/// when both have one, otherwise its album artist, its whole name (edition notes such as
/// "2011 Remaster", `[Explicit]` or "50" included) and its year when both know it. Never
/// a loose name match: two editions of one album are two albums.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edition {
    pub release_id: Option<String>,
    pub artist: String,
    pub album: String,
    pub year: Option<String>,
}

pub use delune_core::album_match::album_disc;

/// The disc a track's album names at its end ("Glass Orchard CD2"), if it names one.
#[must_use]
pub fn named_disc(read: &crate::album_tags::Read) -> Option<u32> {
    read.values.get(&crate::album_tags::Field::Album).and_then(|v| v.first()).and_then(|a| album_disc(a).1)
}

/// A track's disc: its disc tag, or the disc its album's name says ("Glass Orchard CD2")
/// where the tag says no more than disc 1, as each disc of a rip is often tagged disc 1 of
/// its own.
#[must_use]
pub fn disc_of(read: &crate::album_tags::Read) -> u32 {
    let tagged = read.disc.unwrap_or(1).max(1);
    named_disc(read).filter(|n| *n > 1 && tagged == 1).unwrap_or(tagged)
}

/// An album name with case, accents and punctuation folded, and nothing else dropped.
#[must_use]
pub fn edition_key(album: &str) -> String {
    loose(album.trim())
}

impl Edition {
    #[must_use]
    pub fn new(artist: &str, album: &str, year: Option<&str>, release_id: Option<&str>) -> Self {
        let year = year.and_then(|y| y.get(..4)).filter(|y| y.chars().all(|c| c.is_ascii_digit())).map(str::to_owned);
        Self {
            release_id: release_id.map(str::trim).filter(|r| !r.is_empty()).map(str::to_lowercase),
            artist: artist_key(artist),
            album: edition_key(album),
            year,
        }
    }

    /// The edition album-level tags name; `None` without an album name.
    #[must_use]
    pub fn of(values: &crate::album_tags::Values, artist: Option<&str>) -> Option<Self> {
        use crate::album_tags::Field;
        let first = |f: Field| values.get(&f).and_then(|v| v.first()).map(String::as_str);
        let album = first(Field::Album)?;
        let artist = first(Field::AlbumArtist).or(artist).unwrap_or_default();
        let year = first(Field::Year).or_else(|| first(Field::Date));
        Some(Self::new(artist, album, year, first(Field::ReleaseId)))
    }

    /// The edition a folder's tracks make, from the track most of them agree with.
    #[must_use]
    pub fn of_folder(dir: &Path) -> Option<Self> {
        let reads: Vec<crate::album_tags::Read> =
            crate::album_tags::audio_in(dir).iter().filter_map(|f| crate::album_tags::read(f).ok()).collect();
        let artist = reads.iter().find_map(|r| r.artist.clone());
        Self::of(&crate::album_tags::reference(&reads), artist.as_deref())
    }

    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        if let (Some(a), Some(b)) = (&self.release_id, &other.release_id) {
            return a == b;
        }
        !self.album.is_empty()
            && self.artist == other.artist
            && self.album == other.album
            && match (&self.year, &other.year) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

/// Find the library's folder for an album.
///
/// Tries where the naming template would put it, then every folder of the album under
/// any spelling of the artist's folder (see [`album_folders`]), taking the fullest.
/// With `wanted`, a folder only counts when its tracks are that very edition (see
/// [`Edition::same`]). `None` when nothing fits.
#[must_use]
pub fn find_existing(
    root: &Path,
    template: &Template,
    options: &NamingOptions,
    album_artist: &str,
    album: &str,
    year: Option<u16>,
    wanted: Option<&Edition>,
) -> Option<ExistingAlbum> {
    let fields = TrackFields {
        title: "x".into(),
        artist: album_artist.to_owned(),
        album_artist: album_artist.to_owned(),
        album: album.to_owned(),
        year,
        track: 1,
        disc: 1,
        disc_count: 1,
        ..TrackFields::default()
    };
    let rendered = template.render(&fields, options);
    let edition_fits = |dir: &PathBuf| wanted.is_none_or(|w| Edition::of_folder(dir).is_some_and(|e| e.same(w)));
    let at_template = rendered
        .rsplit_once('/')
        .map(|(dir, _)| root.join(dir))
        .filter(|dir| dir.is_dir() && has_audio(dir))
        .filter(edition_fits);
    let others: Vec<PathBuf> = album_folders(root, album_artist, album).into_iter().filter(edition_fits).collect();
    // The template's folder, unless another copy of the album is clearly the main one.
    let found = match (at_template, others.first()) {
        (Some(template_dir), Some(fullest)) if audio_count(fullest) > audio_count(&template_dir) => {
            Some(fullest.clone())
        }
        (Some(template_dir), _) => Some(template_dir),
        (None, fullest) => fullest.cloned(),
    };
    // A folder named another way ("Glass Orchard (Deluxe Edition)") whose tracks name
    // this very album.
    let found = found.or_else(|| {
        piece_folders(root, album_artist, album).into_iter().filter(edition_fits).find(|dir| {
            Edition::of_folder(dir)
                .is_some_and(|e| e.album == edition_key(album) && e.artist == artist_key(album_artist))
        })
    });

    existing_at(root, &found?, album_artist, album, year)
}

/// The library's copy of an album in folder `dir`, filed as `album` by `album_artist`.
#[must_use]
pub fn existing_at(
    root: &Path,
    dir: &Path,
    album_artist: &str,
    album: &str,
    year: Option<u16>,
) -> Option<ExistingAlbum> {
    let dir = dir.to_path_buf();
    let folder = dir.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
    let mut tracks = Vec::new();
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).filter(|p| is_audio(p)).collect();
    files.sort();
    for path in files {
        let file = path.file_name()?.to_str()?.to_owned();
        let info = inspect::inspect(&path).ok();
        let tags = info.as_ref().map(|i| i.tags.clone()).unwrap_or_default();
        let (number, name_title) = crate::import::parse_file_name(&path);
        tracks.push(ExistingTrack {
            title: tags.title.unwrap_or(name_title),
            track: tags.track.or(number),
            disc: tags.disc,
            track_total: tags.track_total,
            quality: info.map(|i| i.quality),
            file,
        });
    }
    Some(ExistingAlbum { folder, album_artist: album_artist.to_owned(), album: album.to_owned(), year, tracks })
}

/// Whether a tracklist can number this album: one disc, and it covers what's there.
#[must_use]
pub fn usable(tracklist: &[ListedTrack], existing: &ExistingAlbum) -> bool {
    !tracklist.is_empty()
        && existing.tracks.iter().all(|t| t.disc.unwrap_or(1) <= 1)
        && existing.tracks.iter().filter(|t| position(tracklist, &t.title).is_some()).count() * 2
            >= existing.tracks.len()
}

/// What staged tracks nobody aimed at an album join in the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Joining {
    pub existing: Option<ExistingAlbum>,
    /// `existing` is another edition's copy these fill in: they take its album tags.
    pub fills_in: bool,
    /// The library has the album, but as another edition these don't fill in.
    pub other_edition: bool,
    /// The library has part of an album by this name from another year or release, and
    /// these hold none of its songs: the rest of it, or another album. Its folder.
    pub unsure: Option<String>,
}

/// A song's key, from its title tag or else its file name.
#[must_use]
pub fn song_key(title: Option<&str>, path: &Path) -> String {
    let named = title.map(title_key).filter(|k| !k.is_empty());
    named.unwrap_or_else(|| title_key(&file_title(path.file_name().and_then(|n| n.to_str()).unwrap_or_default())))
}

/// The names to look for the library's copy of staged tracks under, best first: what
/// Navidrome calls the album (`navidrome`, when it knows it), what the download was
/// called (`called`: its artist, when it has one, and album), and the tracks' own tags.
#[must_use]
pub fn join_names(
    navidrome: Option<(String, String)>,
    called: (Option<String>, String),
    staged: &[(PathBuf, crate::album_tags::Read)],
) -> Vec<(String, String)> {
    use crate::album_tags::{self, Field};
    let reference = album_tags::reference(&staged.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>());
    let tag = |f: Field| reference.get(&f).and_then(|v| v.first()).cloned();
    let tagged_artist = tag(Field::AlbumArtist).or_else(|| staged.iter().find_map(|(_, r)| r.artist.clone()));
    let mut names: Vec<(String, String)> = Vec::new();
    names.extend(navidrome);
    if let Some(artist) = called.0 {
        names.push((artist, called.1));
    }
    if let (Some(artist), Some(album)) = (tagged_artist, tag(Field::Album)) {
        names.push((artist, album));
    }
    names.dedup();
    names
}

/// The library album a download was aimed at, by its library names: its folder, and its
/// own year so new tracks are named as the album's are.
#[must_use]
pub fn target_album(
    root: &Path,
    template: &Template,
    options: &NamingOptions,
    artist: &str,
    album: &str,
) -> Option<ExistingAlbum> {
    let found = find_existing(root, template, options, artist, album, None, None)?;
    let year = Edition::of_folder(&root.join(&found.folder)).and_then(|e| e.year).and_then(|y| y.parse().ok());
    Some(ExistingAlbum { year: year.or(found.year), ..found })
}

/// Find what tracks staged without a target join: the very same edition when the
/// library has it (under any of `names`, each an album artist and album; see
/// [`join_names`]), otherwise a copy of the album, of whatever edition, that they fill
/// in (see [`Songs::fills_in`]): half an album and the rest of it are one album. A copy
/// they may or may not be the rest of is only joined when someone said so: `confirmed`,
/// its folder.
#[must_use]
pub fn joining(
    root: &Path,
    template: &Template,
    options: &NamingOptions,
    names: &[(String, String)],
    year: Option<u16>,
    staged: &[(PathBuf, crate::album_tags::Read)],
    confirmed: Option<&str>,
) -> Joining {
    use crate::album_tags::{self, Field};
    let reads: Vec<album_tags::Read> = staged.iter().map(|(_, r)| r.clone()).collect();
    let reference = album_tags::reference(&reads);
    let artist = reads.iter().find_map(|r| r.artist.clone());
    let wanted = Edition::of(&reference, artist.as_deref())
        .or_else(|| names.first().map(|(a, b)| Edition::new(a, b, year.map(|y| y.to_string()).as_deref(), None)));
    let arriving = Songs::of(staged);
    let songs_in = |dir: &Path| -> Vec<(PathBuf, album_tags::Read)> {
        album_tags::audio_in(dir).into_iter().filter_map(|p| album_tags::read(&p).ok().map(|r| (p, r))).collect()
    };
    let folder_of = |dir: &Path| dir.strip_prefix(root).unwrap_or(dir).to_string_lossy().replace('\\', "/");
    let mut found = Joining::default();
    for (artist, album) in names {
        let Some(existing) = find_existing(root, template, options, artist, album, year, wanted.as_ref()) else {
            continue;
        };
        // The same edition only as far as one side doesn't say its year or release, and
        // no song in common: maybe the rest, maybe another album of the name.
        let dir = root.join(&existing.folder);
        let theirs = Edition::of_folder(&dir);
        let assumed = match (&wanted, &theirs) {
            (Some(w), Some(t)) => {
                w.year.is_some() != t.year.is_some() || w.release_id.is_some() != t.release_id.is_some()
            }
            _ => true,
        };
        let have = Songs::of(&songs_in(&dir));
        if !assumed || !have.titles.is_disjoint(&arriving.titles) {
            return Joining { existing: Some(existing), ..Joining::default() };
        }
        match have.fills_in(&arriving) {
            Fill::Yes => return Joining { existing: Some(existing), ..Joining::default() },
            Fill::Unsure if confirmed == Some(folder_of(&dir).as_str()) => {
                return Joining { existing: Some(existing), ..Joining::default() };
            }
            Fill::Unsure => {
                found.unsure.get_or_insert(folder_of(&dir));
            }
            Fill::No => {}
        }
        found.other_edition = true;
    }
    let mut seen = Vec::new();
    for (artist, album) in names {
        for dir in piece_folders(root, artist, album) {
            if seen.contains(&dir) {
                continue;
            }
            seen.push(dir.clone());
            found.other_edition = true;
            let have = songs_in(&dir);
            let songs = Songs::of(&have);
            // Some of its songs and others it lacks: maybe the rest with a few over,
            // maybe another album sharing a few. Left for someone to say.
            let partly = !songs.titles.is_disjoint(&arriving.titles)
                && !arriving.titles.is_subset(&songs.titles)
                && !songs.titles.is_subset(&arriving.titles);
            let fill = match songs.fills_in(&arriving) {
                Fill::No if partly => Fill::Unsure,
                fill => fill,
            };
            match fill {
                Fill::Yes => {}
                Fill::Unsure => {
                    let folder = folder_of(&dir);
                    if confirmed != Some(folder.as_str()) {
                        found.unsure.get_or_insert(folder);
                        continue;
                    }
                }
                Fill::No => continue,
            }
            let theirs = album_tags::reference(&have.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>());
            let first = |f: Field| theirs.get(&f).and_then(|v| v.first()).cloned();
            let its_artist = first(Field::AlbumArtist)
                .or_else(|| have.iter().find_map(|(_, r)| r.artist.as_deref().map(|a| main_artist(a).to_owned())))
                .unwrap_or_else(|| artist.clone());
            let its_album = first(Field::Album).unwrap_or_else(|| album.clone());
            let its_year = Edition::of_folder(&dir).and_then(|e| e.year).and_then(|y| y.parse().ok());
            if let Some(existing) = existing_at(root, &dir, &its_artist, &its_album, its_year) {
                return Joining { existing: Some(existing), fills_in: true, other_edition: false, unsure: None };
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(titles: &[&str]) -> Vec<ListedTrack> {
        titles
            .iter()
            .enumerate()
            .map(|(i, t)| ListedTrack { position: u32::try_from(i + 1).unwrap(), title: (*t).into() })
            .collect()
    }

    #[test]
    fn finds_places_in_the_tracklist() {
        let tracklist = list(&["Lights Burn Dimmer", "Beto's Horns", "Beto's Horns (Dapa remix)", "Jungle"]);
        assert_eq!(position(&tracklist, "lights burn dimmer"), Some(1));
        assert_eq!(position(&tracklist, "Beto’s Horns"), Some(2), "exact beats the remix");
        assert_eq!(position(&tracklist, "Beto's Horns (Dapa Remix)"), Some(3), "a remix is its own song");
        assert_eq!(position(&tracklist, "Jungle (feat. Elley Duhé)"), Some(4), "brackets don't count");
        assert_eq!(position(&tracklist, "Kyle"), None);
    }

    #[test]
    fn bracketed_notes_dont_count_but_versions_do() {
        assert_eq!(title_key("Time (2011 Remaster)"), title_key("Time"));
        assert_eq!(title_key("Jungle [feat. Elley Duhé]"), "jungle");
        assert_ne!(title_key("solo (KETTAMA remix)"), title_key("solo"));
        assert_eq!(title_key("Rock & Roll (Live)"), "rockandrolllive");
        assert_eq!(title_key("Unclosed (bracket"), "unclosedbracket");
    }

    #[test]
    fn titles_come_out_of_file_names() {
        assert_eq!(file_title("Fred again. - USB - 04 - solo.flac"), "solo");
        assert_eq!(file_title("Fred again. - USB - 31 - solo (KETTAMA remix).flac"), "solo (KETTAMA remix)");
        assert_eq!(file_title("03. Time.flac"), "Time");
        assert_eq!(file_title("Aquarius.flac"), "Aquarius");
        assert!(same_song(&title_key(&file_title("01 - solo.flac")), &title_key("Solo")));
        assert!(!same_song(&title_key(&file_title("31 - solo (KETTAMA remix).flac")), &title_key("solo")));
    }

    #[test]
    fn finds_the_album_folder() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Fred again..").join("2022 - USB");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 - Kyle.flac"), "x").unwrap();
        let template = Template::parse("{album_artist}/[{year} - ]{album}/{track} - {title}").unwrap();
        let options = NamingOptions::default();

        let found = find_existing(root.path(), &template, &options, "Fred again..", "USB", Some(2022), None).unwrap();
        assert_eq!(found.folder, "Fred again../2022 - USB");
        assert_eq!(found.tracks[0].title, "Kyle");
        assert_eq!(found.tracks[0].track, Some(1));

        // A different year in Navidrome: found by name under the artist.
        let found = find_existing(root.path(), &template, &options, "Fred again..", "USB", Some(2024), None).unwrap();
        assert_eq!(found.folder, "Fred again../2022 - USB");
        assert!(find_existing(root.path(), &template, &options, "Fred again..", "Actual Life", None, None).is_none());
    }

    #[test]
    fn base_album_keys_drop_edition_notes_only() {
        for name in [
            "Glass Orchard",
            "Glass Orchard (Deluxe Edition)",
            "Glass Orchard (Deluxe)",
            "Glass Orchard [Bonus Tracks]",
            "Glass Orchard (Remastered)",
            "Glass Orchard - 2011 Remaster",
            "Glass Orchard (20th Anniversary Edition)",
            "1998 - Glass Orchard [FLAC]",
            "Glass Orchard (1998) [24bit FLAC]",
            "GLASS ORCHARD",
            "Glass Orchard!",
            "Glåss Orchard",
            "Glass Orchard (Super Deluxe Edition) [Explicit]",
        ] {
            assert_eq!(base_album_key(name), "glassorchard", "{name}");
        }
        for name in ["Glass Orchard (Live)", "Glass Orchard Remixes", "Glass Orchard II", "Glass Orchard (Demos)"] {
            assert_ne!(base_album_key(name), "glassorchard", "{name}");
        }
        assert_eq!(base_album_key("(Deluxe)"), title_key("(Deluxe)"), "a name that's all note keeps it");
    }

    #[test]
    fn guests_are_not_the_artist() {
        for name in [
            "Velvet Harbor feat. Mira Sol",
            "Velvet Harbor ft. Mira Sol",
            "Velvet Harbor (feat. Mira Sol)",
            "Velvet Harbor featuring Mira Sol",
            "Velvet Harbor",
        ] {
            assert_eq!(main_artist(name), "Velvet Harbor", "{name}");
        }
        assert_eq!(main_artist("Feather"), "Feather");
        assert!(is_various("Various Artists") && is_various("VA") && !is_various("Velvet Harbor"));
    }

    /// Songs numbered `places` on disc 1 of a `total`-track album, from `year`.
    fn songs(places: std::ops::Range<u32>, total: Option<u32>, year: Option<&str>, name: &str) -> Songs {
        Songs {
            titles: places.clone().map(|n| format!("song{n}")).collect(),
            places: places.clone().map(|n| (1, n)).collect(),
            totals: total.map(|t| (1, t)).into_iter().collect(),
            years: year.map(str::to_owned).into_iter().collect(),
            names: [edition_key(name)].into(),
            ..Songs::default()
        }
    }

    #[test]
    fn halves_fill_in_but_editions_and_other_albums_dont() {
        let half = |r, total, year| songs(r, total, year, "Glass Orchard");
        let y98 = Some("1998");
        let y08 = Some("2008");
        assert_eq!(half(1..7, None, y98).fills_in(&half(7..13, None, y98)), Fill::Yes, "the rest");
        assert_eq!(half(1..7, None, y98).fills_in(&half(7..13, None, None)), Fill::Unsure, "the rest, no year");
        assert_eq!(half(1..7, None, None).fills_in(&half(7..13, None, None)), Fill::Yes, "neither names a year");
        assert_eq!(
            half(1..7, Some(12), y98).fills_in(&half(7..13, Some(12), None)),
            Fill::Yes,
            "no year, one tracklist"
        );
        let mut tagged = half(1..7, None, y98);
        tagged.releases.insert("a1".into());
        assert_eq!(tagged.fills_in(&half(7..13, None, y98)), Fill::Yes, "a release id, the same year");
        assert_eq!(tagged.fills_in(&half(7..13, None, None)), Fill::Unsure, "a release id, no year");
        let mut retagged = half(7..13, None, y98);
        retagged.releases.insert("b2".into());
        assert_eq!(tagged.fills_in(&retagged), Fill::Unsure, "another release id");
        assert_eq!(half(1..7, Some(12), y98).fills_in(&half(7..13, Some(12), y08)), Fill::Yes, "one tracklist");
        assert_eq!(half(1..7, None, y98).fills_in(&half(7..13, None, y08)), Fill::Unsure, "another year, no proof");
        assert_eq!(half(1..7, Some(12), y98).fills_in(&half(7..13, Some(14), y08)), Fill::Unsure, "totals differ");
        let mut other = half(1..11, Some(10), y08);
        other.titles = (1..11).map(|n| format!("other{n}")).collect();
        assert_eq!(half(1..11, Some(10), y98).fills_in(&other), Fill::No, "an album of that name");
        let mut undated = half(1..11, None, None);
        undated.titles = (1..11).map(|n| format!("other{n}")).collect();
        assert_eq!(half(1..11, None, Some("1994")).fills_in(&undated), Fill::No, "no year, numbered alike");
        let mut same_year = half(1..11, None, y98);
        same_year.titles = (1..11).map(|n| format!("other{n}")).collect();
        assert_eq!(half(1..11, None, y98).fills_in(&same_year), Fill::Unsure, "numbered alike, one year");
        assert_eq!(half(1..7, None, y98).fills_in(&half(6..13, None, y08)), Fill::Yes, "one song again");
        assert_eq!(half(1..7, None, y98).fills_in(&half(5..13, None, y98)), Fill::Yes, "two songs again");
        assert_eq!(half(1..7, None, y98).fills_in(&half(1..13, None, y08)), Fill::Yes, "half a copy and a whole one");
        let deluxe = songs(1..13, None, y08, "Glass Orchard (Deluxe)");
        assert_eq!(half(1..7, None, y98).fills_in(&deluxe), Fill::No, "under another name, another edition");
        assert_eq!(half(1..13, None, y98).fills_in(&half(1..13, None, y08)), Fill::No, "two whole copies");
        assert_eq!(half(1..13, None, y98).fills_in(&half(1..15, None, y08)), Fill::No, "a deluxe edition");
        assert_eq!(half(1..9, None, y98).fills_in(&half(3..13, None, y98)), Fill::No, "mostly the same songs");
        assert_eq!(Songs::default().fills_in(&half(1..13, None, y98)), Fill::No);
    }

    #[test]
    fn album_and_artist_keys_ignore_decoration() {
        for name in ["USB", "2022 - USB", "USB (2025)", "USB (0000)", "USB [FLAC]", "USB (2022) [24bit FLAC]"] {
            assert_eq!(album_key(name), "usb", "{name}");
        }
        assert_ne!(album_key("USB002 REMIXES"), "usb");
        assert_ne!(album_key("USB (Deluxe)"), "usb");
        assert_eq!(artist_key("Fred again.."), artist_key("Fred again._"));
        assert_eq!(artist_key("The Beatles"), artist_key("Beatles"));
    }

    #[test]
    fn copies_under_other_spellings_are_found_and_the_fullest_wins() {
        let root = tempfile::tempdir().unwrap();
        let small = root.path().join("Fred again").join("USB (2026)");
        let big = root.path().join("Fred again._").join("USB (2025)");
        let other = root.path().join("Fred again._").join("USB002 REMIXES");
        for (dir, n) in [(&small, 2), (&big, 5), (&other, 9)] {
            std::fs::create_dir_all(dir).unwrap();
            for i in 1..=n {
                std::fs::write(dir.join(format!("{i:02} - Song {i}.flac")), "x").unwrap();
            }
        }
        assert_eq!(album_folders(root.path(), "Fred again..", "USB"), [big.clone(), small.clone()]);
        // The template would put it in "Fred again../USB", which doesn't exist; and even
        // the template's own folder gives way to a fuller copy.
        let template = Template::parse("{album_artist}/{album} ({year})/{track} - {title}").unwrap();
        let options = NamingOptions::default();
        let found = find_existing(root.path(), &template, &options, "Fred again", "USB", Some(2026), None).unwrap();
        assert_eq!(found.folder, "Fred again._/USB (2025)");
        assert_eq!(found.tracks.len(), 5);
    }
}
