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
    title_key(s)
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
    let mut s = name.trim().to_owned();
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

/// Whether songs `arriving` fill in a copy of an album holding `have` (both title keys,
/// see [`title_key`]), so they're pieces of one album rather than two editions:
///
/// - no song in common: the rest of it;
/// - a few in common, each with songs of its own: halves that overlap;
/// - one holds all of the other's songs and at least twice as many, under the same
///   name (`same_name`): half a copy and a whole one.
///
/// Two whole editions share most of their songs, so they stay two.
#[must_use]
pub fn fills_in(
    have: &std::collections::BTreeSet<String>,
    arriving: &std::collections::BTreeSet<String>,
    same_name: bool,
) -> bool {
    if have.is_empty() || arriving.is_empty() {
        return false;
    }
    let shared = have.intersection(arriving).count();
    let (small, big) =
        if have.len() <= arriving.len() { (have.len(), arriving.len()) } else { (arriving.len(), have.len()) };
    if shared == 0 {
        return true;
    }
    if shared == small {
        return same_name && small * 2 <= big;
    }
    shared * 2 < small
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
}

/// A song's key, from its title tag or else its file name.
#[must_use]
pub fn song_key(title: Option<&str>, path: &Path) -> String {
    let named = title.map(title_key).filter(|k| !k.is_empty());
    named.unwrap_or_else(|| title_key(&file_title(path.file_name().and_then(|n| n.to_str()).unwrap_or_default())))
}

/// Find what tracks staged without a target join: the very same edition when the
/// library has it (under any of `names`, each an album artist and album), otherwise a
/// copy of the album, of whatever edition, that they fill in (see [`fills_in`]): half an
/// album and the rest of it are one album.
#[must_use]
pub fn joining(
    root: &Path,
    template: &Template,
    options: &NamingOptions,
    names: &[(String, String)],
    year: Option<u16>,
    staged: &[(PathBuf, crate::album_tags::Read)],
) -> Joining {
    use crate::album_tags::{self, Field};
    let reads: Vec<album_tags::Read> = staged.iter().map(|(_, r)| r.clone()).collect();
    let reference = album_tags::reference(&reads);
    let artist = reads.iter().find_map(|r| r.artist.clone());
    let wanted = Edition::of(&reference, artist.as_deref())
        .or_else(|| names.first().map(|(a, b)| Edition::new(a, b, year.map(|y| y.to_string()).as_deref(), None)));
    for (artist, album) in names {
        if let Some(existing) = find_existing(root, template, options, artist, album, year, wanted.as_ref()) {
            return Joining { existing: Some(existing), ..Joining::default() };
        }
    }
    let arriving: std::collections::BTreeSet<String> =
        staged.iter().map(|(p, r)| song_key(r.title.as_deref(), p)).filter(|k| !k.is_empty()).collect();
    let arriving_name = reference.get(&Field::Album).and_then(|v| v.first()).map(|a| edition_key(a));
    let mut seen = Vec::new();
    let mut other_edition = false;
    for (artist, album) in names {
        for dir in piece_folders(root, artist, album) {
            if seen.contains(&dir) {
                continue;
            }
            seen.push(dir.clone());
            other_edition = true;
            let have: Vec<(PathBuf, album_tags::Read)> = album_tags::audio_in(&dir)
                .into_iter()
                .filter_map(|p| album_tags::read(&p).ok().map(|r| (p, r)))
                .collect();
            let titles = have.iter().map(|(p, r)| song_key(r.title.as_deref(), p)).filter(|k| !k.is_empty()).collect();
            let theirs = album_tags::reference(&have.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>());
            let first = |f: Field| theirs.get(&f).and_then(|v| v.first()).cloned();
            let same_name = first(Field::Album).map(|a| edition_key(&a)) == arriving_name;
            if !fills_in(&titles, &arriving, same_name) {
                continue;
            }
            let its_artist = first(Field::AlbumArtist)
                .or_else(|| have.iter().find_map(|(_, r)| r.artist.as_deref().map(|a| main_artist(a).to_owned())))
                .unwrap_or_else(|| artist.clone());
            let its_album = first(Field::Album).unwrap_or_else(|| album.clone());
            let its_year = Edition::of_folder(&dir).and_then(|e| e.year).and_then(|y| y.parse().ok());
            if let Some(existing) = existing_at(root, &dir, &its_artist, &its_album, its_year) {
                return Joining { existing: Some(existing), fills_in: true, other_edition: false };
            }
        }
    }
    Joining { existing: None, fills_in: false, other_edition }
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

    #[test]
    fn halves_fill_in_but_editions_dont() {
        let set = |r: std::ops::Range<u32>| r.map(|n| format!("song{n}")).collect::<std::collections::BTreeSet<_>>();
        assert!(fills_in(&set(0..6), &set(6..12), false), "the rest");
        assert!(fills_in(&set(0..6), &set(5..12), false), "one song again");
        assert!(fills_in(&set(0..6), &set(4..12), false), "two songs again");
        assert!(fills_in(&set(0..6), &set(0..12), true), "half a copy and a whole one");
        assert!(!fills_in(&set(0..6), &set(0..12), false), "under another name, it's another edition");
        assert!(!fills_in(&set(0..12), &set(0..12), true), "two whole copies");
        assert!(!fills_in(&set(0..12), &set(0..14), true), "a deluxe edition");
        assert!(!fills_in(&set(0..8), &set(2..12), false), "mostly the same songs");
        assert!(!fills_in(&set(0..0), &set(0..12), true));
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
