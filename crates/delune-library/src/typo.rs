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

/// Compatibility forms folded as NFKC folds them, for the ones album names use for
/// numbers: full-width letters and digits ("３"), and the Roman numeral signs ("Ⅲ", "ⅻ").
fn compatible(album: &str) -> String {
    const ROMAN: [&str; 12] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii"];
    let mut out = String::new();
    for c in album.chars() {
        match u32::from(c) {
            n @ 0xFF01..=0xFF5E => out.extend(char::from_u32(n - 0xFEE0)),
            0x3000 => out.push(' '),
            n @ 0x2160..=0x216B => {
                out.push(' ');
                out.push_str(ROMAN[(n - 0x2160) as usize]);
                out.push(' ');
            }
            n @ 0x2170..=0x217B => {
                out.push(' ');
                out.push_str(ROMAN[(n - 0x2170) as usize]);
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out
}

/// Whether `word` (lower case) is a Roman numeral from i to mmm.
fn roman(word: &str) -> bool {
    fn digit(rest: &str, one: char, five: char, ten: char) -> &str {
        for form in [
            format!("{one}{ten}"),
            format!("{one}{five}"),
            format!("{five}{one}{one}{one}"),
            format!("{five}{one}{one}"),
            format!("{five}{one}"),
            format!("{five}"),
            format!("{one}{one}{one}"),
            format!("{one}{one}"),
            format!("{one}"),
        ] {
            if let Some(after) = rest.strip_prefix(form.as_str()) {
                return after;
            }
        }
        rest
    }
    if word.is_empty() || !word.chars().all(|c| "ivxlcdm".contains(c)) {
        return false;
    }
    let thousands = word.len() - word.trim_start_matches('m').len();
    if thousands > 3 {
        return false;
    }
    let rest = digit(&word[thousands..], 'c', 'd', 'm');
    let rest = digit(rest, 'x', 'l', 'c');
    digit(rest, 'i', 'v', 'x').is_empty()
}

/// The edition words and numbers in an album name: words naming an edition, numbers,
/// Roman numerals and single letters ("Side A", "Tape C").
fn markers(album: &str) -> BTreeSet<String> {
    compatible(album)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty()
                && (MARKERS.contains(w)
                    || NUMERALS.contains(w)
                    || w.chars().any(char::is_numeric)
                    || w.chars().count() == 1
                    || roman(w))
        })
        .map(str::to_owned)
        .collect()
}

/// The words of an album name, folded as its key is.
fn words(album: &str) -> Vec<String> {
    compatible(album).split_whitespace().map(album_key).filter(|w| !w.is_empty()).collect()
}

/// Whether `a` and `b` are one word's singular and plural: "song"/"songs",
/// "box"/"boxes", "city"/"cities", "man"/"men".
fn plural(a: &str, b: &str) -> bool {
    let (one, many) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let swaps = [("man", "men"), ("oo", "ee"), ("ouse", "ice")];
    many == format!("{one}s")
        || many == format!("{one}es")
        || one.strip_suffix('y').is_some_and(|stem| many == format!("{stem}ies"))
        || one.strip_suffix('f').is_some_and(|stem| many == format!("{stem}ves"))
        || one.strip_suffix("fe").is_some_and(|stem| many == format!("{stem}ves"))
        || [(a, b), (b, a)].iter().any(|(x, y)| x.strip_suffix("is").is_some_and(|stem| **y == format!("{stem}es")))
        || swaps.iter().any(|(s, p)| {
            [(a, b), (b, a)]
                .iter()
                .any(|(x, y)| x.match_indices(s).any(|(i, _)| format!("{}{p}{}", &x[..i], &x[i + s.len()..]) == **y))
        })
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

/// The shortest word a one-letter slip is believed in: "Night Life" and "Night Lite" are
/// two names, and so are "Ember" and "Embr".
const SHORTEST_WORD: usize = 5;

/// Whether album name `odd` is clearly `album` misspelled: the same once case, accents,
/// punctuation and "&" are folded, or one letter off (added, missing, wrong or two
/// swapped) inside one word of at least five letters, on a name long enough for that to
/// mean anything, with the same edition words, numbers and single letters, and not
/// just a plural.
#[must_use]
pub fn misspelt(album: &str, odd: &str) -> bool {
    let (a, b) = (album_key(album), album_key(odd));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    if markers(album) != markers(odd) || a.chars().count().min(b.chars().count()) < SHORTEST {
        return false;
    }
    let (x, y) = (words(album), words(odd));
    if x == y {
        return true;
    }
    let differ: Vec<(&String, &String)> = x.iter().zip(&y).filter(|(p, q)| p != q).collect();
    // A plural is another word, not a slip: "Hollow Man" and "Hollow Men" are two albums.
    x.len() == y.len()
        && differ.len() == 1
        && differ[0].0.chars().count().min(differ[0].1.chars().count()) >= SHORTEST_WORD
        && distance(differ[0].0, differ[0].1) <= 1
        && !plural(differ[0].0, differ[0].1)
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
    /// `joining`: how many tracks join with it, which the numbering makes room for.
    fn fits(&self, read: &Read, joining: usize, taken: &mut BTreeSet<(u32, u32)>) -> bool {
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
        let room = u32::try_from(self.size + joining).unwrap_or(u32::MAX);
        if number > self.track_total.unwrap_or(0).max(self.last + 1).max(room) {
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
/// album itself isn't taken, unless the folder is named for the album (`named`); one
/// held by a track that doesn't fit the album's numbering never is.
#[must_use]
pub fn misspellings(members: &[(PathBuf, Read)], others: &[&(PathBuf, Identity)], named: bool) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let Some(album) = Album::of(members) else { return out };
    if album.size < if named { 1 } else { 2 } {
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
        if (paths.len() >= album.size && !named) || !misspelt(&album.name, &name) {
            continue;
        }
        let fits = |p: &Path, trial: &mut BTreeSet<(u32, u32)>| {
            crate::album_tags::read(p).is_ok_and(|r| album.fits(&r, paths.len(), trial))
        };
        if named {
            // The folder names the album: each track that fits joins it, the rest move out.
            out.extend(paths.iter().filter(|p| fits(p, &mut taken)).map(|p| p.to_path_buf()));
        } else {
            let mut trial = taken.clone();
            if paths.iter().all(|p| fits(p, &mut trial)) {
                taken = trial;
                out.extend(paths.iter().map(|p| p.to_path_buf()));
            }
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
            ("Glass Orchard ２", "Glass Orchard 2"),
            ("Glass Orchard Ⅱ", "Glass Orchard Ⅱ"),
            ("Hollow Man", "Holow Man"),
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
            ("Glass Orchard Ⅱ", "Glass Orchard Ⅲ"),
            ("Glass Orchard ⅱ", "Glass Orchard ⅲ"),
            ("Glass Orchard Pt. Ⅱ", "Glass Orchard Pt. Ⅲ"),
            ("Glass Orchard Ⅺ", "Glass Orchard Ⅻ"),
            ("Glass Orchard ２", "Glass Orchard ３"),
            ("Glass Orchard Vol. ２", "Glass Orchard Vol. 3"),
            ("Hollow Man", "Hollow Men"),
            ("Love Song", "Love Songs"),
            ("Night Shift", "Night Shifts"),
            ("Iron Woman", "Iron Women"),
            ("Wild Horse", "Wild Horses"),
            ("Glass Orchard", "Glass Orchards"),
            ("Lost Boxes", "Lost Box"),
            ("Paper Goose", "Paper Geese"),
            ("Crisis Garden", "Crises Garden"),
            ("Glass Orchard XIV", "Glass Orchard XV"),
            ("Glass Orchard XIX", "Glass Orchard XX"),
            ("Glass Orchard Side A", "Glass Orchard Side C"),
            ("Glass Orchard Tape C", "Glass Orchard Tape D"),
            ("Night Life", "Night Lite"),
            ("Salt & Ember", "Salt & Embr"),
            ("Slat & Ember", "Salt & Ember"),
        ] {
            assert!(!misspelt(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn roman_numerals_are_told_from_words() {
        for w in ["i", "iv", "ix", "xiv", "xix", "xx", "xxx", "xl", "mcm", "mmm", "mcmxcix"] {
            assert!(roman(w), "{w}");
        }
        for w in ["", "iiii", "vv", "il", "mmmm", "glass", "xm", "vx"] {
            assert!(!roman(w), "{w}");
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
