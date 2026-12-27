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
    // Full-width brackets and dashes ("（Deluxe）") are brackets and dashes.
    let title: String = title.chars().map(crate::text::narrow).collect();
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
    let mut words: Vec<String> = fold(&parts.join(" ")).split_whitespace().map(str::to_owned).collect();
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

    #[test]
    fn keys_index_the_same_album_together() {
        assert_eq!(album_key("The Beatles", "Abbey Road (Remastered)"), album_key("beatles", "Abbey Road"));
        assert_ne!(album_key("Burial", "Untrue"), album_key("Burial", "Untrue (Live)"));
    }
}
