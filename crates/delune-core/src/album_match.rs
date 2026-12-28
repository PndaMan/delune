//! Whether two names are the same album: a Soulseek folder or a catalogue hit
//! against what the library holds.
//!
//! Case, punctuation, accents, "&" against "and", a leading "The", featured
//! artists and edition labels ("(Deluxe Edition)", "- EP", "(2019 Remaster)") don't
//! make another album. Words that name another release do: "(Live)", "(Remixes)",
//! "Vol. 2". Ids win over names when both sides have one. A missed mark is fine; a
//! wrong one isn't, so anything unsure is "not the same".

use crate::text::fold;

/// An album as one side names it.
#[derive(Debug, Clone, Copy, Default)]
pub struct AlbumName<'a> {
    pub artist: Option<&'a str>,
    pub title: &'a str,
    /// MusicBrainz release group id.
    pub mbid: Option<&'a str>,
    pub deezer_id: Option<u64>,
}

/// Words in brackets or after a dash that label an edition of the same album.
const EDITION_WORDS: &[&str] = &[
    "anniversary",
    "bit",
    "bonus",
    "cd",
    "clean",
    "collectors",
    "deluxe",
    "digital",
    "disc",
    "disk",
    "edition",
    "ep",
    "expanded",
    "explicit",
    "flac",
    "hires",
    "hi",
    "japan",
    "japanese",
    "khz",
    "limited",
    "lossless",
    "lp",
    "mp3",
    "mono",
    "remaster",
    "remastered",
    "reissue",
    "res",
    "single",
    "special",
    "stereo",
    "super",
    "track",
    "tracks",
    "version",
    "vinyl",
    "web",
];

/// Joining words an edition label may carry: "(The Remastered Edition)".
const FILLER: &[&str] = &["the", "and", "with", "a"];

fn edition_word(word: &str) -> bool {
    if EDITION_WORDS.contains(&word) || FILLER.contains(&word) || disc_number(word) {
        return true;
    }
    // Years, sample rates and bit depths ("2019", "24", "96", "44"), and ordinals
    // ("10th"): labels, as long as some edition word comes with them.
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let suffix = &word[digits.len()..];
    !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && matches!(suffix, "" | "st" | "nd" | "rd" | "th" | "bit" | "khz")
}

/// "cd2", "disc1": one disc of an album split across folders.
fn disc_number(word: &str) -> bool {
    ["cd", "disc", "disk"].iter().any(|p| {
        word.strip_prefix(p).is_some_and(|n| !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit()))
    })
}

/// Whether a bracket group or dash tail only labels an edition: every word is an
/// edition word, and at least one isn't just a number or a joining word.
fn is_label(words: &[String]) -> bool {
    // "(feat. Bo Rix)": who sings on it, not another album. "(with …)" can be the title's own
    // words ("Songs (With Love)"), so it stays.
    if words.len() > 1 && matches!(words[0].as_str(), "feat" | "ft" | "featuring") {
        return true;
    }
    let labelled = !words.is_empty()
        && words.iter().all(|w| edition_word(w))
        && words
            .iter()
            .any(|w| EDITION_WORDS.contains(&w.as_str()) || w.ends_with("bit") || w.ends_with("khz") || disc_number(w));
    labelled || is_year_only(words)
}

/// "(2003)": a release year on its own.
fn is_year_only(words: &[String]) -> bool {
    words.len() == 1 && words[0].len() == 4 && words[0].parse::<u16>().is_ok_and(|y| (1900..=2099).contains(&y))
}

/// Words that name a disc of an album: "CD2", "Disc 1", "Disk 3".
const DISC_WORDS: &[&str] = &["cd", "disc", "disk"];

/// Spelled-out disc numbers, only in brackets or after a dash: "(Disc Two)".
const SPELLED: &[&str] = &["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];

/// Words a title may start with that don't make it a name of its own: "The Disc 2" is no
/// disc 2 of "The".
const LEADING: &[&str] = &["the", "a", "an"];

/// A disc's number, 1 to 99, in digits, or spelled out where `spelled`.
fn disc_count(word: &str, spelled: bool) -> Option<u32> {
    if (1..=2).contains(&word.len()) && word.chars().all(|c| c.is_ascii_digit()) {
        return word.parse().ok().filter(|n| *n > 0);
    }
    SPELLED.iter().position(|w| spelled && *w == word).and_then(|i| u32::try_from(i + 1).ok())
}

/// "cd2", "disc1", "disk3": a disc word and its number written together.
fn glued_disc(word: &str) -> Option<u32> {
    DISC_WORDS
        .iter()
        .find_map(|p| word.strip_prefix(p))
        .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
        .and_then(|n| disc_count(n, false))
}

/// Formats and quality a rip notes, written bare at the end of a name: "Glass Hours FLAC".
/// Only words no title ends with: not "Opus", "Web" or "8bit".
const BARE_FORMATS: &[&str] = &["flac", "mp3", "alac", "aac", "aiff", "hires", "vinylrip"];

/// What else a bracket or a dash tail may hold and still only note the rip: "[WEB]",
/// "(Vinyl)", "[MP3 V0]", "- 24-96".
const BRACKET_FORMATS: &[&str] = &[
    "web", "vinyl", "rip", "cd", "320", "256", "lossless", "log", "cue", "v0", "v2", "kbps", "khz", "bit", "lp", "dr",
    "opus", "ogg", "wav",
];

/// Bit depths and sample rates, as "24-96" pairs them.
const DEPTHS: &[&str] = &["16", "24", "32"];
const RATES: &[&str] = &["44", "48", "88", "96", "176", "192", "352", "384"];

/// Where a note stands: bare at the end of a name, or held by a bracket or a dash.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Bare,
    Held,
}

/// The letter and number runs of `text`: where each starts and ends.
fn runs(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

/// A disc marker or rip note at the end of `text`: where it starts, and the disc it
/// names. Bare, a word of the title's own must come before it ("The Disc 2" keeps its
/// name), a number is a disc only right after "CD" or "Disc", and only words no title ends
/// with count ("FLAC", "Hi-Res", "CD2", "Disc 1"). Held by a bracket or a dash, more do.
fn note_at_end(text: &str, place: Place) -> Option<(usize, Option<u32>)> {
    let held = place == Place::Held;
    let runs = runs(text);
    let n = runs.len();
    let word = |back: usize| (back < n).then(|| text[runs[n - 1 - back].0..runs[n - 1 - back].1].to_lowercase());
    // Between the run `back` from the end and the one before it.
    let gap = |back: usize| (back + 1 < n).then(|| &text[runs[n - 2 - back].1..runs[n - 1 - back].0]);
    let joined_by = |back: usize, allowed: &[char]| {
        gap(back).is_some_and(|g| g.chars().all(|c| allowed.contains(&c) || c.is_whitespace()))
    };
    let found = |used: usize, disc: Option<u32>| {
        let before = (0..n - used).map(|i| text[runs[i].0..runs[i].1].to_lowercase());
        let named = before.filter(|w| !LEADING.contains(&w.as_str())).count() > 0;
        (held || named).then(|| (runs[n - used].0, disc))
    };

    // A disc: "CD2", "Disc 1", "CD-2", "Disc 1 of 2", "CD 1/2".
    let of = if word(0).as_deref().and_then(|w| disc_count(w, held)).is_some()
        && (word(1).as_deref() == Some("of") || gap(0).is_some_and(|g| g.trim() == "/"))
    {
        if word(1).as_deref() == Some("of") { 2 } else { 1 }
    } else {
        0
    };
    if let Some(disc) = word(of).as_deref().and_then(glued_disc) {
        return found(of + 1, Some(disc));
    }
    if let Some(disc) = word(of).as_deref().and_then(|w| disc_count(w, held))
        && word(of + 1).is_some_and(|w| DISC_WORDS.contains(&w.as_str()))
        && joined_by(of, &['-', '.', '#', ':', '_'])
    {
        return found(of + 2, Some(disc));
    }

    // A format or the rip's quality.
    let last = word(0)?;
    let before = word(1);
    let pair = |a: &str, b: &str, joins: &[char]| before.as_deref() == Some(a) && last == b && joined_by(0, joins);
    if pair("hi", "res", &['-']) || pair("vinyl", "rip", &['-', '_']) {
        return found(2, None);
    }
    let depth = before.as_deref().is_some_and(|d| DEPTHS.contains(&d));
    if held
        && depth
        && (RATES.contains(&last.as_str()) && joined_by(0, &['-', '/']) || last == "bit" && joined_by(0, &['-']))
    {
        return found(2, None);
    }
    if !held && matches!(last.as_str(), "v0" | "v2" | "320") && before.as_deref() == Some("mp3") {
        return found(2, None);
    }
    let number_with = |unit: &str, sizes: &[&str]| {
        last.strip_suffix(unit).is_some_and(|d| {
            if sizes.is_empty() {
                !d.is_empty() && d.len() <= 3 && d.chars().all(|c| c.is_ascii_digit())
            } else {
                sizes.contains(&d)
            }
        })
    };
    let note = BARE_FORMATS.contains(&last.as_str())
        || (held
            && (BRACKET_FORMATS.contains(&last.as_str())
                || number_with("bit", DEPTHS)
                || number_with("khz", &[])
                || number_with("kbps", &[])));
    if note {
        return found(1, None);
    }
    None
}

/// Whether a bracket group or dash tail only names a disc or notes the rip: the disc it
/// names, if any.
struct Note {
    disc: Option<u32>,
}

fn held_note(inner: &str) -> Option<Note> {
    let mut rest = inner;
    let mut disc = None;
    loop {
        if !rest.chars().any(char::is_alphanumeric) {
            // Something was a note: "(&)" and "- &" are a title's own.
            return (rest.len() < inner.len()).then_some(Note { disc });
        }
        let (cut, found) = note_at_end(rest, Place::Held)?;
        disc = disc.or(found);
        rest = &rest[..cut];
    }
}

/// Separators left at the end once a note is cut off: "Glass Hours - CD1" is "Glass Hours".
fn is_gap(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '_' | ',' | '–' | '—' | ':' | '/' | '+')
}

/// An album name without the disc it says it is, or the format or quality its rip notes,
/// at its end: "Glass Hours CD1", "Glass Hours - Disc 2", "Glass Hours [24-96]" and "Glass
/// Hours FLAC" are all "Glass Hours", and the first two say disc 1 and disc 2. A bare
/// number ("Glass Hours 2"), "Vol. 2", "Part II" and a title's own words ("Disco Inferno",
/// "CD Baby Sessions", "Magnum Opus", "Charlotte's Web") stay. A name that's only a note
/// keeps it. For comparing names: an album's tags keep theirs.
#[must_use]
pub fn album_disc(title: &str) -> (String, Option<u32>) {
    let narrowed: String = title.chars().map(crate::text::narrow).collect();
    let mut end = narrowed.len();
    let mut disc = None;
    loop {
        let head = narrowed[..end].trim_end_matches(is_gap);
        let opener = match head.chars().last() {
            Some(')') => Some('('),
            Some(']') => Some('['),
            Some('}') => Some('{'),
            _ => None,
        };
        let cut = if let Some(opener) = opener {
            head.rfind(opener).and_then(|open| held_note(&head[open + 1..head.len() - 1]).map(|n| (open, n.disc)))
        } else {
            note_at_end(head, Place::Bare).or_else(|| {
                // After a dash: "Glass Hours - WEB", "Glass Hours - 24-96".
                let dash = head.rfind(" - ")?;
                held_note(&head[dash + 3..]).map(|n| (dash, n.disc))
            })
        };
        let Some((at, found)) = cut else { break };
        if !head[..at].chars().any(char::is_alphanumeric) {
            break;
        }
        disc = disc.or(found);
        end = at;
    }
    let kept = narrowed[..end].trim_end_matches(is_gap).trim_start();
    if end == narrowed.len() || kept.is_empty() {
        return (narrowed, None);
    }
    (kept.to_owned(), disc)
}

/// The artist as compared: folded, without featured artists or a leading "The",
/// with no spaces. "The Flaming Lips feat. Yoko Ono" is "flaminglips".
#[must_use]
pub fn artist_key(name: &str) -> String {
    let mut words = fold(name).split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    // A compilation's artist, however it's spelled: "Various Artists", "Various", "VA", "V.A.".
    if matches!(
        words.iter().map(String::as_str).collect::<Vec<_>>().as_slice(),
        ["various" | "va"] | ["various", "artists"] | ["v", "a"]
    ) {
        return "variousartists".to_owned();
    }
    if let Some(cut) = words.iter().position(|w| matches!(w.as_str(), "feat" | "ft" | "featuring"))
        && cut > 0
    {
        words.truncate(cut);
    }
    if words.len() > 1 && words[0] == "the" {
        words.remove(0);
    }
    words.concat()
}

/// The title as compared: folded, without edition labels, with no spaces.
/// "OK Computer (Collector's Edition)" and "OK Computer" are both "okcomputer";
/// "Untrue (Live)" stays "untruelive".
#[must_use]
pub fn title_key(title: &str) -> String {
    // Full-width brackets and dashes ("（Deluxe）") are brackets and dashes, and a disc
    // or the rip's format at the end isn't another album: "Glass Hours CD2", "… [24-96]".
    let (title, _) = album_disc(title);
    let title = title.as_str();
    // Bracket groups: dropped when they only label an edition, else kept as words.
    let mut kept = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{']) {
        kept.push_str(&rest[..open]);
        let close = match rest.as_bytes()[open] {
            b'(' => ')',
            b'[' => ']',
            _ => '}',
        };
        let group = &rest[open + 1..];
        let Some((inner, after)) = group.split_once(close) else {
            rest = group;
            continue;
        };
        if !is_label(&fold(inner).split_whitespace().map(str::to_owned).collect::<Vec<_>>()) {
            kept.push(' ');
            // A bracket within: look at that one by itself, "(Live (Deluxe Edition))".
            if inner.contains(['(', '[', '{']) {
                rest = group;
                continue;
            }
            kept.push_str(inner);
        }
        kept.push(' ');
        rest = after;
    }
    kept.push_str(rest);

    // Dash tails that only label an edition: "Selections - EP", "Abbey Road - Remastered 2009".
    let mut parts: Vec<&str> = kept.split(" - ").collect();
    while parts.len() > 1 {
        let tail: Vec<String> = fold(parts[parts.len() - 1]).split_whitespace().map(str::to_owned).collect();
        if is_label(&tail) {
            parts.pop();
        } else {
            break;
        }
    }
    // A note the edition label hid: "Glass Hours FLAC (Deluxe Edition)".
    let (joined, _) = album_disc(&parts.join(" - "));
    let mut words: Vec<String> = fold(&joined).split_whitespace().map(str::to_owned).collect();
    // A trailing "EP" or "Single" with no dash: "2000 Followers EP".
    while words.len() > 1 && matches!(words[words.len() - 1].as_str(), "ep" | "single" | "lp") {
        words.pop();
    }
    if words.is_empty() {
        return fold(title).replace(' ', "");
    }
    words.concat()
}

/// The key an index of albums is kept by: artist and title as compared.
#[must_use]
pub fn album_key(artist: &str, title: &str) -> String {
    format!("{}\u{1f}{}", artist_key(artist), title_key(title))
}

/// Whether `a` and `b` are the same album. Matching MusicBrainz or Deezer ids
/// decide when both sides have one; otherwise the artist and title must both agree.
/// Without an artist on either side it's never a match: a bare "Greatest Hits"
/// says nothing about whose.
#[must_use]
pub fn same_album(a: &AlbumName<'_>, b: &AlbumName<'_>) -> bool {
    let id = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_ascii_lowercase);
    if let (Some(x), Some(y)) = (id(a.mbid), id(b.mbid)) {
        return x == y;
    }
    if let (Some(x), Some(y)) = (a.deezer_id, b.deezer_id) {
        return x == y;
    }
    let (Some(artist_a), Some(artist_b)) = (a.artist, b.artist) else { return false };
    let (artist_a, artist_b) = (artist_key(artist_a), artist_key(artist_b));
    let (title_a, title_b) = (title_key(a.title), title_key(b.title));
    !artist_a.is_empty() && !title_a.is_empty() && artist_a == artist_b && title_a == title_b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named<'a>(artist: &'a str, title: &'a str) -> AlbumName<'a> {
        AlbumName { artist: Some(artist), title, ..AlbumName::default() }
    }

    fn same(a: (&str, &str), b: (&str, &str)) -> bool {
        same_album(&named(a.0, a.1), &named(b.0, b.1))
    }

    #[test]
    fn spelling_differences_are_the_same_album() {
        assert!(same(("eVOID", "Here Comes the Rot!"), ("Evoid", "here comes the rot")));
        assert!(same(("Sigur Rós", "Ágætis byrjun"), ("Sigur Ros", "Agaetis Byrjun")));
        assert!(same(("Björk", "Homogenic"), ("Bjork", "Homogenic")));
        assert!(same(("The Beatles", "Abbey Road"), ("Beatles", "Abbey Road")));
        assert!(same(("Simon & Garfunkel", "Bookends"), ("Simon and Garfunkel", "Bookends")));
        assert!(same(("Guns N' Roses", "Appetite for Destruction"), ("Guns N Roses", "Appetite For Destruction")));
        assert!(same(("Daft Punk feat. Pharrell", "Random Access Memories"), ("Daft Punk", "Random Access Memories")));
        // Decomposed accents, as macOS names files.
        assert!(same(("Bjo\u{308}rk", "Debut"), ("Björk", "Debut")));
    }

    #[test]
    fn edition_labels_are_the_same_album() {
        assert!(same(("eVOID", "2000 Followers EP"), ("eVOID", "2000 Followers")));
        assert!(same(("Bonobo", "Selections - EP"), ("Bonobo", "Selections")));
        assert!(same(("Radiohead", "OK Computer (Collector's Edition)"), ("Radiohead", "OK Computer")));
        assert!(same(("The Beatles", "Abbey Road (2019 Remaster)"), ("The Beatles", "Abbey Road")));
        assert!(same(("The Beatles", "Abbey Road - Remastered 2009"), ("The Beatles", "Abbey Road")));
        assert!(same(("Taylor Swift", "1989 (Deluxe)"), ("Taylor Swift", "1989")));
        assert!(same(("Burial", "Untrue [FLAC 24bit]"), ("Burial", "Untrue")));
        assert!(same(("Burial", "Untrue (2007)"), ("Burial", "Untrue")));
        assert!(same(("Daft Punk", "Discovery (20th Anniversary Edition)"), ("Daft Punk", "Discovery")));
        assert!(same(("Mitski", "Puberty 2 [Explicit]"), ("Mitski", "Puberty 2")));
        assert!(same(("Miles Davis", "Kind of Blue [24bit 96kHz]"), ("Miles Davis", "Kind of Blue")));
        assert!(same(("Miles Davis", "Kind of Blue [24bit]"), ("Miles Davis", "Kind of Blue")));
        assert!(same(("Nirvana", "Bleach (Live (Deluxe Edition))"), ("Nirvana", "Bleach (Live)")));
    }

    #[test]
    fn ids_decide_when_both_sides_have_one() {
        let mb = |artist, title, id| AlbumName { artist: Some(artist), title, mbid: Some(id), deezer_id: None };
        // Named differently (a translation), the same release group.
        assert!(same_album(&mb("Sigur Rós", "( )", "abc-123"), &mb("Sigur Ros", "Untitled", "ABC-123")));
        // Named the same, different release groups (a reissue with new songs, say).
        assert!(!same_album(&mb("Radiohead", "Kid A", "abc-123"), &mb("Radiohead", "Kid A", "def-456")));
        let dz = |title, id| AlbumName { artist: Some("Burial"), title, mbid: None, deezer_id: Some(id) };
        assert!(same_album(&dz("Untrue", 1), &dz("Untrue (Remastered)", 1)));
        assert!(!same_album(&dz("Untrue", 1), &dz("Untrue", 2)));
        // One side's id alone doesn't decide: the names do.
        assert!(same_album(&mb("Burial", "Untrue", "abc"), &named("Burial", "Untrue")));
    }

    #[test]
    fn other_releases_are_not_the_same_album() {
        assert!(!same(("Burial", "Untrue"), ("Burial", "Untrue (Live)")));
        assert!(!same(("Burial", "Untrue"), ("Burial", "Untrue (Remixes)")));
        assert!(!same(("eVOID", "Here Comes the Rot!"), ("eVOID", "Here Comes the Rot! (Instrumentals)")));
        assert!(!same(("Radiohead", "Kid A"), ("Radiohead", "Kid A Mnesia")));
        assert!(!same(("Various", "Vol. 1"), ("Various", "Vol. 2")));
        assert!(!same(("Nas", "Illmatic (Part 1)"), ("Nas", "Illmatic (Part 2)")));
        assert!(!same(("Bonobo", "Black Sands"), ("Bonobo", "Black Sands Remixed")));
        assert!(!same(("New Order", "Blue Monday"), ("New Order", "Blue Monday (12inch Version)")));
    }

    #[test]
    fn names_made_of_joining_words_are_kept() {
        assert!(same(("FT Island", "Five Treasure Box"), ("FTISLAND", "Five Treasure Box")));
        assert!(!same(("The", "Demo"), ("", "Demo")));
        assert_eq!(artist_key("The"), "the");
        assert_ne!(artist_key("FT Island"), artist_key("Island"));
    }

    #[test]
    fn a_bracket_that_never_closes_is_ignored() {
        assert!(same(("Oasis", "(What's the Story Morning Glory?"), ("Oasis", "(What's the Story) Morning Glory?")));
        assert!(same(("Pixies", "Doolittle [Live (Deluxe Edition)"), ("Pixies", "Doolittle (Live)")));
    }

    #[test]
    fn another_artist_is_not_the_same_album() {
        assert!(!same(("Queen", "Greatest Hits"), ("ABBA", "Greatest Hits")));
        assert!(!same(("eVOID", "2000 Followers"), ("Void", "2000 Followers")));
        // No artist on one side says nothing about whose it is.
        let bare = AlbumName { title: "Greatest Hits", ..AlbumName::default() };
        assert!(!same_album(&bare, &named("Queen", "Greatest Hits")));
    }

    #[test]
    fn titles_in_other_scripts_are_compared_not_dropped() {
        assert!(same(("宇多田ヒカル", "初恋"), ("宇多田ヒカル", "初恋")));
        assert!(!same(("宇多田ヒカル", "初恋"), ("宇多田ヒカル", "Fantôme")));
        assert!(!same(("坂本龍一", "音楽図鑑"), ("坂本龍一", "千のナイフ")));
        assert!(!same(("", ""), ("", "")));
    }

    #[test]
    fn titles_that_are_only_a_label_keep_it() {
        assert_eq!(title_key("EP"), "ep");
        assert_eq!(title_key("Single"), "single");
        assert_eq!(title_key("Single EP"), "single");
        assert!(!same(("Mount Kimbie", "EP"), ("Mount Kimbie", "EP 2")));
        assert_eq!(title_key("1989"), "1989");
    }

    /// The shared table (fixtures/matching/albums.json) the web and iOS read too.
    #[test]
    fn the_shared_album_table_holds() {
        #[derive(serde::Deserialize)]
        struct Side {
            artist: String,
            title: String,
        }
        #[derive(serde::Deserialize)]
        struct Case {
            id: String,
            a: Side,
            b: Side,
            same: bool,
        }
        #[derive(serde::Deserialize)]
        struct Table {
            cases: Vec<Case>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/albums.json");
        let table: Table = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(table.cases.len() > 400);
        let wrong: Vec<String> = table
            .cases
            .iter()
            .filter(|c| {
                let (a, b) = (named(&c.a.artist, &c.a.title), named(&c.b.artist, &c.b.title));
                let keyed = album_key(&c.a.artist, &c.a.title) == album_key(&c.b.artist, &c.b.title);
                same_album(&a, &b) != c.same || same_album(&b, &a) != c.same || (c.same && !keyed)
            })
            .map(|c| format!("{}: {:?}/{:?} vs {:?}/{:?}", c.id, c.a.artist, c.a.title, c.b.artist, c.b.title))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn discs_and_featured_artists_are_labels() {
        for disc in ["cd1", "cd12", "disc2", "disk3"] {
            assert!(disc_number(disc), "{disc}");
        }
        for not in ["cd", "cd123", "cdx", "disco", "disc", "dvd1", "1cd"] {
            assert!(!disc_number(not), "{not}");
        }
        assert_eq!(title_key("Glass Hours [Disc12]"), "glasshours");
        assert_eq!(title_key("Glass Hours [Disc123]"), "glasshoursdisc123");
        assert_eq!(title_key("Glass Hours (Feat)"), "glasshoursfeat", "a word, not who's on it");
        assert_eq!(title_key("Glass Hours (feat. Bo Rix)"), "glasshours");
        assert_eq!(title_key("Glass Hours (Featuring Bo Rix)"), "glasshours");
        assert_eq!(title_key("Glass Hours (ft. Bo Rix)"), "glasshours");
        assert_eq!(artist_key("V A"), "variousartists");
        assert_eq!(artist_key("Various Artists Choir"), "variousartistschoir");
        assert_eq!(artist_key("VA Lane"), "valane");
    }

    /// From a review: a multi-disc or hi-res rip was taken for another album, so its
    /// discs and the half already in the library stayed apart. Fails on main.
    #[test]
    fn disc_markers_and_rip_notes_are_the_same_album() {
        for title in ["Glass Hours CD1", "Glass Hours CD 2", "Glass Hours Disc2", "Glass Hours [24-96]"] {
            assert!(same(("Velvet Harbor", title), ("Velvet Harbor", "Glass Hours")), "{title}");
        }
    }

    /// Every way a rip names its disc, every way it notes its format, alone and together.
    #[test]
    fn every_disc_marker_and_rip_note_is_the_same_album() {
        let discs: &[(&str, u32)] = &[
            ("CD1", 1),
            ("CD 2", 2),
            ("CD-2", 2),
            ("cd2", 2),
            ("Disc 1", 1),
            ("Disc2", 2),
            ("DISC 2", 2),
            ("Disk 3", 3),
            ("Disc 12", 12),
            ("(Disc 1)", 1),
            ("[CD2]", 2),
            ("{CD 2}", 2),
            ("(Disk 2)", 2),
            ("- CD1", 1),
            ("- Disc 2", 2),
            ("– CD2", 2),
            ("_CD2", 2),
            ("(CD 1 of 2)", 1),
            ("Disc 2 of 2", 2),
            ("CD 1/2", 1),
            ("[Disc 2/3]", 2),
            ("(Disc One)", 1),
            ("- Disc One", 1),
            ("(Disc Two)", 2),
            ("CD#2", 2),
            ("Disc.2", 2),
        ];
        let notes = [
            "[24-96]",
            "[24bit]",
            "- 24-192",
            "[24/96]",
            "FLAC",
            "[FLAC]",
            "(Hi-Res)",
            "Hi-Res",
            "[320]",
            "[MP3 V0]",
            "MP3 V0",
            "MP3 320",
            "- WEB",
            "[WEB]",
            "Vinyl rip",
            "(Vinyl Rip)",
            "[16-44]",
            "(24 bit)",
            "[24bit]",
            "[96kHz]",
            "[FLAC 24-96]",
            "[WEB FLAC]",
            "[320kbps]",
            "[Lossless]",
            "(CD FLAC)",
            "[24-192 FLAC]",
        ];
        let artists = ["Velvet Harbor", "The Paper Kites", "Mira Sol"];
        let titles = ["Glass Hours", "Salt Road", "Quiet Engines Vol. 2", "Glass Hours 2", "Part II", "Ember & Ash"];
        let mut count = 0;
        let mut wrong = Vec::new();
        for artist in artists {
            for title in titles {
                let mut check = |name: String, disc: Option<u32>| {
                    count += 1;
                    if !same((artist, &name), (artist, title))
                        || album_key(artist, &name) != album_key(artist, title)
                        || album_disc(&name).1 != disc
                    {
                        wrong.push(format!("{name:?} vs {title:?}: disc {:?}", album_disc(&name).1));
                    }
                };
                for (disc, n) in discs {
                    check(format!("{title} {disc}"), Some(*n));
                    for note in notes.iter().step_by(5) {
                        check(format!("{title} {disc} {note}"), Some(*n));
                        check(format!("{title} {note} {disc}"), Some(*n));
                    }
                }
                for note in notes {
                    check(format!("{title} {note}"), None);
                    check(format!("{title} - {note}"), None);
                }
            }
        }
        assert!(count > 1500, "{count}");
        assert!(wrong.is_empty(), "{} of {count} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// Numbers, volumes, parts and a title's own disc words name other albums.
    #[test]
    fn real_titles_stay_apart_from_disc_markers() {
        let apart = [
            ("Glass Hours Vol. 1", "Glass Hours Vol. 2"),
            ("Glass Hours Volume 1", "Glass Hours Volume 2"),
            ("Glass Hours Part I", "Glass Hours Part II"),
            ("Glass Hours, Pt. 1", "Glass Hours, Pt. 2"),
            ("Glass Hours 1", "Glass Hours 2"),
            ("Glass Hours", "Glass Hours 2"),
            ("Glass Hours", "Glass Hours II"),
            ("Glass Hours", "Glass Hours (2)"),
            ("Glass Hours", "Glass Hours 24"),
            ("Glass Hours", "Glass Hours 320"),
            ("Glass Hours", "Glass Hours 1/2"),
            ("Glass Hours 2 CD1", "Glass Hours CD1"),
            ("Glass Hours Vol. 2 CD1", "Glass Hours Vol. 1 CD1"),
            ("Disco Inferno", "Inferno"),
            ("Disco Inferno", "Disco"),
            ("Glass Hours Disco", "Glass Hours"),
            ("Glass Hours Disco 2", "Glass Hours"),
            ("CD Baby Sessions", "Baby Sessions"),
            ("CD Baby Sessions", "Sessions"),
            ("Glass Hours CD", "Glass Hours"),
            ("Glass Hours Disc", "Glass Hours"),
            ("Spider Web", "Spider"),
            ("Glass Hours Vinyl", "Glass Hours"),
            ("Glass Hours (Live) CD1", "Glass Hours"),
            ("Glass Hours Remixes [FLAC]", "Glass Hours"),
            ("Glass Hours CD123", "Glass Hours"),
        ];
        for (a, b) in apart {
            assert!(!same(("Velvet Harbor", a), ("Velvet Harbor", b)), "{a:?} and {b:?}");
            assert!(!same(("Velvet Harbor", b), ("Velvet Harbor", a)), "{b:?} and {a:?}");
        }
        // Titles that only end like a note keep their names.
        for title in ["Magnum Opus", "The Disc Two", "CHARLOTTE'S WEB", "Live at Studio 24-96", "Chiptunes 8bit"] {
            assert_eq!(album_disc(title), (title.to_owned(), None), "{title}");
        }
        for (title, cut) in [
            ("Magnum Opus", "Magnum"),
            ("The Disc Two", "The"),
            ("The Disc 2", "The"),
            ("CHARLOTTE'S WEB", "CHARLOTTE'S"),
            ("Live at Studio 24-96", "Live at Studio"),
            ("Chiptunes 8bit", "Chiptunes"),
            ("Glass Hours Disc Two", "Glass Hours"),
            ("Glass Hours Wav", "Glass Hours"),
            ("Glass Hours Ogg", "Glass Hours"),
            ("Glass Hours 24bit", "Glass Hours"),
        ] {
            assert!(!same(("Velvet Harbor", title), ("Velvet Harbor", cut)), "{title:?} and {cut:?}");
        }
        // Punctuation alone isn't a note.
        for title in ["Aaa - &", "Aaa (&)", "Aaa [+]"] {
            assert_eq!(album_disc(title), (title.to_owned(), None), "{title}");
        }
        // A name that's only a disc or a note keeps it.
        for only in ["CD1", "Disc 2", "FLAC", "[24-96]", "320", "WEB"] {
            assert_eq!(album_disc(only).1, None, "{only}");
            assert!(!title_key(only).is_empty(), "{only}");
        }
        assert!(!same(("Velvet Harbor", "Disc 1"), ("Velvet Harbor", "Disc 2")));
        assert_eq!(album_disc("CD Baby Sessions"), ("CD Baby Sessions".to_owned(), None));
        assert_eq!(album_disc("Glass Hours Vol. 2"), ("Glass Hours Vol. 2".to_owned(), None));
        assert_eq!(album_disc("Glass Hours Vol. 2 - CD1"), ("Glass Hours Vol. 2".to_owned(), Some(1)));
        assert_eq!(album_disc("Glass Hours (Disc 2) [FLAC]"), ("Glass Hours".to_owned(), Some(2)));
    }

    #[test]
    fn keys_index_the_same_album_together() {
        assert_eq!(album_key("The Beatles", "Abbey Road (Remastered)"), album_key("beatles", "Abbey Road"));
        assert_ne!(album_key("Burial", "Untrue"), album_key("Burial", "Untrue (Live)"));
    }
}
