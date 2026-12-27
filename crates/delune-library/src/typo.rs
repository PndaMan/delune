//! Telling a misspelled album tag from another album.
//!
//! One track in an album's folder that says "Glass Orchrd" while the rest say "Glass
//! Orchard" is the same album, misspelled: the fix retags it where it is. A track of
//! "Glass Orchard Vol. 2", a deluxe or live edition, another artist's, another year's,
//! one whose number another track already has, or one on another disc set, is another
//! album, and moves out as before. When unsure, it's another album.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::album_tags::{Field, Read};
use crate::merge::{album_key, artist_key, main_artist, title_key};
use crate::tidy::Identity;

/// The shortest album key (case, accents and punctuation folded) a letter's difference
/// is judged on. Below it, one letter makes another word: "Ivy" and "Icy".
const SHORTEST: usize = 6;

/// Words that name an edition, a volume or a part: two names that differ in these are
/// two albums, however close they are.
const MARKERS: &[&str] = &[
    "acoustic",
    "anniversary",
    "b",
    "bonus",
    "box",
    "cd",
    "chapter",
    "clean",
    "collector",
    "collectors",
    "complete",
    "deluxe",
    "demo",
    "demos",
    "disc",
    "edit",
    "edition",
    "edits",
    "ep",
    "expanded",
    "explicit",
    "extended",
    "instrumental",
    "instrumentals",
    "limited",
    "live",
    "lp",
    "mix",
    "mixes",
    "mono",
    "part",
    "pt",
    "rarities",
    "reissue",
    "remaster",
    "remastered",
    "remix",
    "remixed",
    "remixes",
    "session",
    "sessions",
    "sides",
    "single",
    "special",
    "stereo",
    "super",
    "unplugged",
    "version",
    "vol",
    "volume",
];

const NUMERALS: &[&str] = &[
    "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii", "one", "two", "three", "four", "five",
    "six", "seven", "eight", "nine", "ten",
];

/// The edition words and numbers in an album name.
fn markers(album: &str) -> BTreeSet<String> {
    album
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty() && (MARKERS.contains(w) || NUMERALS.contains(w) || w.chars().any(|c| c.is_ascii_digit()))
        })
        .map(str::to_owned)
        .collect()
}

/// Edits from `a` to `b`, a swap of neighbours counting as one.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// Whether album name `odd` is clearly `album` misspelled: one letter off (added,
/// missing, wrong or two swapped) once case, accents, punctuation and "&" are folded,
/// on a name long enough for that to mean anything, with the same edition words and
/// numbers.
#[must_use]
pub fn misspelt(album: &str, odd: &str) -> bool {
    let (a, b) = (album_key(album), album_key(odd));
    if a.is_empty() || b.is_empty() || markers(album) != markers(odd) {
        return false;
    }
    a == b || (a.chars().count().min(b.chars().count()) >= SHORTEST && distance(&a, &b) <= 1)
}

fn first(read: &Read, field: Field) -> Option<&str> {
    read.values.get(&field).and_then(|v| v.first()).map(String::as_str)
}

fn most_common<T: Ord + Clone>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: BTreeMap<T, usize> = BTreeMap::new();
    for v in values {
        *counts.entry(v).or_default() += 1;
    }
    let most = counts.values().max().copied()?;
    let mut top = counts.into_iter().filter(|(_, n)| *n == most);
    let (value, _) = top.next()?;
    // A tie says nothing.
    top.next().is_none().then_some(value)
}

fn artist(read: &Read) -> Option<String> {
    first(read, Field::AlbumArtist)
        .or(read.artist.as_deref())
        .map(|a| artist_key(main_artist(a)))
        .filter(|a| !a.is_empty())
}

fn year(read: &Read) -> Option<String> {
    [Field::Year, Field::Date, Field::ReleaseDate]
        .into_iter()
        .find_map(|f| first(read, f))
        .and_then(|y| y.get(..4))
        .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_owned)
}

/// The folder's album, as its tracks (`members`) agree on it.
struct Album {
    name: String,
    artist: Option<String>,
    year: Option<String>,
    release: Option<String>,
    disc_total: Option<String>,
    track_total: Option<u32>,
    /// Discs and numbers taken, and the highest number per disc.
    taken: BTreeSet<(u32, u32)>,
    titles: BTreeSet<String>,
    last: u32,
    size: usize,
}

impl Album {
    fn of(members: &[(PathBuf, Read)]) -> Option<Self> {
        let reads: Vec<&Read> = members.iter().map(|(_, r)| r).collect();
        let name = most_common(reads.iter().filter_map(|r| first(r, Field::Album)).map(str::to_owned))?;
        let one = |values: Vec<Option<String>>| -> Result<Option<String>, ()> {
            let set: BTreeSet<String> = values.into_iter().flatten().collect();
            match set.len() {
                0 => Ok(None),
                1 => Ok(set.into_iter().next()),
                _ => Err(()),
            }
        };
        // Tracks that disagree among themselves leave nothing to measure a misspelling by.
        let release = one(reads.iter().map(|r| first(r, Field::ReleaseId).map(str::to_lowercase)).collect()).ok()?;
        let disc_total = one(reads.iter().map(|r| first(r, Field::DiscTotal).map(str::to_owned)).collect()).ok()?;
        let track_total = reads.iter().filter_map(|r| r.track_total).max();
        let mut taken = BTreeSet::new();
        for r in &reads {
            let number = r.track?;
            // Two tracks in one place: copies, not one album to measure by.
            if !taken.insert((r.disc.unwrap_or(1), number)) {
                return None;
            }
        }
        Some(Self {
            name,
            artist: most_common(reads.iter().filter_map(|r| artist(r))),
            year: most_common(reads.iter().filter_map(|r| year(r))),
            release,
            disc_total,
            track_total,
            last: taken.iter().map(|(_, n)| *n).max().unwrap_or(0),
            taken,
            titles: reads.iter().filter_map(|r| r.title.as_deref()).map(title_key).filter(|t| !t.is_empty()).collect(),
            size: reads.len(),
        })
    }

    /// Whether `read` could be one of this album's tracks, as far as its place, artist,
    /// year, release and discs say.
    fn fits(&self, read: &Read, taken: &mut BTreeSet<(u32, u32)>) -> bool {
        let same = |a: Option<&String>, b: Option<String>| match (a, b) {
            (Some(a), Some(b)) => *a == b,
            _ => true,
        };
        if !same(self.artist.as_ref(), artist(read)) || !same(self.year.as_ref(), year(read)) {
            return false;
        }
        // Another release id, or one where the album has none: another release.
        if first(read, Field::ReleaseId).map(str::to_lowercase) != self.release
            && read.values.contains_key(&Field::ReleaseId)
        {
            return false;
        }
        let disc_total = first(read, Field::DiscTotal).map(str::to_owned);
        if disc_total.is_some() && self.disc_total.is_some() && disc_total != self.disc_total {
            return false;
        }
        let disc = read.disc.unwrap_or(1);
        if !self.taken.iter().any(|(d, _)| *d == disc) {
            return false;
        }
        if read.track_total.is_some() && self.track_total.is_some() && read.track_total != self.track_total {
            return false;
        }
        let Some(number) = read.track.filter(|n| *n >= 1) else { return false };
        if number > self.track_total.unwrap_or(0).max(self.last + 1) {
            return false;
        }
        if read.title.as_deref().map(title_key).is_some_and(|t| self.titles.contains(&t)) {
            return false;
        }
        taken.insert((disc, number))
    }
}

/// Of `others` (tracks in a folder naming another album than its `members`), those whose
/// album is the members' album misspelled. A misspelling held by as many tracks as the
/// album itself, or by a track that doesn't fit the album's numbering, isn't taken.
#[must_use]
pub fn misspellings(members: &[(PathBuf, Read)], others: &[&(PathBuf, Identity)]) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let Some(album) = Album::of(members) else { return out };
    if album.size < 2 {
        return out;
    }
    let mut groups: BTreeMap<String, Vec<&Path>> = BTreeMap::new();
    for (path, id) in others {
        if let Some(name) = &id.album {
            groups.entry(name.clone()).or_default().push(path);
        }
    }
    let mut taken = album.taken.clone();
    for (name, paths) in groups {
        if paths.len() >= album.size || !misspelt(&album.name, &name) {
            continue;
        }
        let mut trial = taken.clone();
        let fits = paths.iter().all(|p| crate::album_tags::read(p).is_ok_and(|r| album.fits(&r, &mut trial)));
        if fits {
            taken = trial;
            out.extend(paths.iter().map(|p| p.to_path_buf()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_letter_off_on_a_long_enough_name_is_a_misspelling() {
        for (a, b) in [
            ("Rumours", "Rumors"),
            ("Glass Orchard", "Glass Orhcard"),
            ("Glass Orchard", "glass orchard"),
            ("Salt & Ember", "Salt and Ember"),
            ("Café Meridian", "Cafe Meridian"),
        ] {
            assert!(misspelt(a, b), "{a} / {b}");
        }
        for (a, b) in [
            ("Ivy", "Icy"),
            ("Glass Orchard Vol. 1", "Glass Orchard Vol. 2"),
            ("Glass Orchard Part I", "Glass Orchard Part II"),
            ("Glass Orchard", "Glass Orchard Live"),
            ("Glass Orchard", "Glass Orchard (Deluxe)"),
            ("Glass Orchard", "Brass Orchard"),
            ("Glass Orchard 2", "Glass Orchard 3"),
        ] {
            assert!(!misspelt(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn a_swap_is_one_edit() {
        assert_eq!(distance("orchard", "orhcard"), 1);
        assert_eq!(distance("rumours", "rumors"), 1);
        assert_eq!(distance("abc", "abc"), 0);
        assert_eq!(distance("glass", "brass"), 2);
    }
}
