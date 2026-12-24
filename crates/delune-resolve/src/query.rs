//! Turning a resolved release into words Soulseek will match.
//!
//! Soulseek matches every word against file paths, so each extra word is another
//! chance to miss. Store titles carry plenty of words no shared folder has:
//! "(Deluxe Edition)", "- 2011 Remaster", "feat. Someone", "(Official Video)". We
//! drop those, keep the artist and the title, and strip a leading `-`, which
//! Soulseek reads as "exclude this word".

use delune_core::album_match::artist_key;

/// Words that mark a bracketed or dashed suffix as edition noise rather than part of the title.
const NOISE: &[&str] = &[
    "remaster",
    "remastered",
    "deluxe",
    "edition",
    "expanded",
    "anniversary",
    "bonus",
    "explicit",
    "clean",
    "version",
    "official",
    "video",
    "audio",
    "lyrics",
    "lyric",
    "visualizer",
    "visualiser",
    "hd",
    "hq",
    "4k",
    "mv",
    "feat",
    "feat.",
    "ft",
    "ft.",
    "featuring",
    "with",
    "prod",
    "prod.",
    "mono",
    "stereo",
    "mix",
    "single",
];

const OPEN: [char; 3] = ['(', '[', '{'];
const CLOSE: [char; 3] = [')', ']', '}'];

/// "Discovery (Deluxe Edition) [2011 Remaster]" → "Discovery".
///
/// Bracketed groups go (folder names rarely repeat them), and so does a trailing
/// " - …" part made of edition words, but a dash that belongs to the title
/// ("Selected Ambient Works 85-92", "Pt. 1 - Pt. 2") stays. So do brackets that are
/// the name: a title wholly in them ("(III)") or part of a word ("(G)I-DLE").
#[must_use]
pub fn clean_title(title: &str) -> String {
    let cleaned = drop_noise_tail(&drop_brackets(title));
    if !cleaned.is_empty() {
        return cleaned;
    }
    // Nothing outside brackets: the first ones hold the title, "(III) [Remastered]".
    match title.split(|c| OPEN.contains(&c) || CLOSE.contains(&c)).find(|part| has_words(part)) {
        Some(inside) => drop_noise_tail(inside.trim()),
        None => cleaned,
    }
}

/// `title` without its bracketed groups, except those that are part of a word. A
/// bracket that never closes only takes edition words with it: "Album (Deluxe".
fn drop_brackets(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(open) = rest.find(OPEN) {
        out.extend(rest[..open].chars().filter(|c| !CLOSE.contains(c)));
        let group = &rest[open..];
        if let Some(len) = group_len(group) {
            rest = &group[len..];
            if part_of_word(&out, &group[1..len - 1], rest) {
                out.push_str(&group[..len]);
            }
        } else {
            rest = &group[1..];
            if is_noise(rest.split(OPEN).next().unwrap_or(rest)) {
                return out;
            }
            out.push(' ');
        }
    }
    out.extend(rest.chars().filter(|c| !CLOSE.contains(c)));
    out
}

/// The length of the bracketed group `s` starts with, brackets included.
fn group_len(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in s.char_indices() {
        if OPEN.contains(&c) {
            depth += 1;
        } else if CLOSE.contains(&c) {
            depth -= 1;
            if depth == 0 {
                return Some(at + 1);
            }
        }
    }
    None
}

/// Whether a bracketed group belongs to the word it touches: "(G)I-DLE", "f(x)",
/// but not "Hello(Live)" or "[MV]Hello".
fn part_of_word(before: &str, inside: &str, after: &str) -> bool {
    let one_word = !inside.is_empty() && inside.chars().all(char::is_alphanumeric) && !is_noise(inside);
    one_word
        && (after.starts_with(char::is_alphanumeric)
            || (before.ends_with(char::is_alphanumeric) && inside.chars().count() == 1))
}

fn has_words(s: &str) -> bool {
    s.contains(char::is_alphanumeric)
}

/// `title` without a trailing " - 2011 Remaster" or "feat. Someone".
fn drop_noise_tail(title: &str) -> String {
    let mut parts: Vec<&str> = title.split(" - ").collect();
    while parts.len() > 1 && parts.last().is_some_and(|p| is_noise(p)) {
        parts.pop();
    }
    let mut joined = parts.join(" - ");

    // "Song feat. Someone" without brackets.
    for marker in [" feat. ", " feat ", " ft. ", " ft ", " featuring "] {
        // ASCII-only case folding keeps byte offsets valid for truncation.
        let found = joined.as_bytes().windows(marker.len()).position(|w| w.eq_ignore_ascii_case(marker.as_bytes()));
        if let Some(at) = found {
            joined.truncate(at);
            break;
        }
    }
    collapse(&joined)
}

fn is_noise(part: &str) -> bool {
    let lower = part.to_lowercase();
    lower.split(|c: char| !c.is_alphanumeric() && c != '.').any(|word| {
        NOISE.contains(&word) || (word.len() == 4 && word.starts_with(['1', '2']) && word.parse::<u16>().is_ok())
    }) && lower.split_whitespace().count() <= 4
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The Soulseek search for an artist and a title.
#[must_use]
pub fn search_query(artist: Option<&str>, title: &str) -> String {
    let title = clean_title(title);
    let artist = artist.map(clean_title).filter(|a| {
        let lower = a.to_lowercase();
        // "Beck - Sea Change" names Beck already; "Airbag" doesn't name Air.
        let named = title.to_lowercase().strip_prefix(&lower).is_some_and(|r| !r.starts_with(char::is_alphanumeric));
        !a.is_empty() && lower != "various artists" && lower != "various" && !named
    });
    let words = match artist {
        Some(artist) => format!("{artist} {title}"),
        None => title,
    };
    words
        .split_whitespace()
        .map(|w| w.trim_start_matches('-'))
        .filter(|w| !w.is_empty() && *w != "&" && *w != "-")
        .collect::<Vec<_>>()
        .join(" ")
}

/// Words so common that requiring them rarely narrows a search but often misses
/// folders that leave them out ("Dark Side of the Moon" vs "Dark Side Moon").
const FILLER: &[&str] = &["the", "a", "an", "and", "of", "to", "in", "on", "at", "for", "vol", "vol.", "pt", "pt."];

/// Broader searches to try, in order, when `query` finds nothing: the query
/// without edition noise, then without filler words and punctuation. Soulseek
/// requires every word, so each step drops words that shared folders often lack.
/// At most two, none equal to `query` or each other, none shorter than 3 characters.
#[must_use]
pub fn broader_queries(query: &str) -> Vec<String> {
    let cleaned = search_query(None, query);
    let bare = cleaned
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty() && !FILLER.contains(&w.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out: Vec<String> = Vec::new();
    for candidate in [cleaned, bare] {
        let differs = candidate.to_lowercase() != query.trim().to_lowercase();
        if differs && candidate.chars().count() >= 3 && !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

/// Words that, at the end of an album title, name an edition rather than the album:
/// "Discovery Deluxe Edition", "Rumours 35th Anniversary Expanded Edition".
const EDITION_TAIL: &[&str] = &[
    "deluxe",
    "edition",
    "expanded",
    "anniversary",
    "remaster",
    "remastered",
    "super",
    "special",
    "collectors",
    "limited",
    "bonus",
    "tracks",
    "version",
    "explicit",
    "reissue",
];
/// The words among [`EDITION_TAIL`] that are enough on their own to call it an edition.
const EDITION_CORE: &[&str] = &["deluxe", "edition", "expanded", "anniversary", "remaster", "remastered", "reissue"];

/// [`clean_title`], then without an edition named outside brackets and a disc
/// marker: "Discovery Deluxe Edition" is "Discovery", "Mellon Collie CD1" is
/// "Mellon Collie". A title that is nothing but such words stays as it is.
#[must_use]
pub fn strip_edition(title: &str) -> String {
    let cleaned = clean_title(title);
    let mut words: Vec<&str> = cleaned.split_whitespace().collect();
    let folded = |w: &str| delune_core::text::fold(w);

    // "CD1", "CD 2", "Disc 3", "Disk Two".
    let is_disc = |w: &str| {
        let f = folded(w);
        f.strip_prefix("cd").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    let is_disc_word = |w: &str| matches!(folded(w).as_str(), "cd" | "disc" | "disk");
    let is_count = |w: &str| {
        let f = folded(w);
        !f.is_empty()
            && (f.chars().all(|c| c.is_ascii_digit()) || matches!(f.as_str(), "one" | "two" | "three" | "four"))
    };
    if words.len() > 1 && words.last().is_some_and(|w| is_disc(w)) {
        words.pop();
    } else if words.len() > 2 && words.last().is_some_and(|w| is_count(w)) && is_disc_word(words[words.len() - 2]) {
        words.truncate(words.len() - 2);
    }

    let is_tail = |w: &str| {
        let f = folded(w);
        EDITION_TAIL.contains(&f.as_str())
            || (f.len() == 4 && f.starts_with(['1', '2']) && f.chars().all(|c| c.is_ascii_digit()))
            || ["st", "nd", "rd", "th"]
                .iter()
                .any(|s| f.strip_suffix(s).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
    };
    let tail = words.iter().rev().take_while(|w| is_tail(w)).count();
    if tail > 0
        && tail < words.len()
        && words[words.len() - tail..].iter().any(|w| EDITION_CORE.contains(&folded(w).as_str()))
    {
        words.truncate(words.len() - tail);
    }
    let out = words.join(" ");
    let out = out.trim_end_matches([' ', '-', ':', ',']);
    if out.is_empty() { cleaned } else { out.to_owned() }
}

/// Album titles too common to search for alone.
const GENERIC_TITLES: &[&str] = &[
    "greatest hits",
    "the best of",
    "best of",
    "live",
    "untitled",
    "remixes",
    "the remixes",
    "demos",
    "singles",
    "the singles",
    "collection",
    "the collection",
    "anthology",
    "unplugged",
    "self titled",
    "ep",
    "the ep",
    "lp",
    "rarities",
    "b sides",
];

/// Whether a title says enough on its own to search for: two real words or one
/// long one, and not "Greatest Hits".
fn distinctive(title: &str) -> bool {
    let folded = delune_core::text::fold(title);
    if GENERIC_TITLES.contains(&folded.as_str()) {
        return false;
    }
    let real: Vec<&str> = folded.split_whitespace().filter(|w| w.len() > 1 && !FILLER.contains(w)).collect();
    let letters: usize = real.iter().map(|w| w.len()).sum();
    (real.len() >= 2 && letters >= 8) || real.iter().any(|w| w.len() >= 7)
}

/// The first of several credited artists: "Jay-Z & Kanye West" is "Jay-Z".
fn primary_artist(artist: &str) -> Option<&str> {
    let lower = artist.to_lowercase();
    [" & ", ", ", " x ", " feat. ", " feat ", " ft. ", " with ", " vs. ", " vs ", " / "]
        .iter()
        .filter_map(|sep| lower.find(sep))
        .min()
        .map(|at| artist[..at].trim())
        .filter(|a| !a.is_empty())
}

/// Words Soulseek can use: no lone letters (peers ignore them), no filler, no
/// punctuation around words.
fn bare(query: &str) -> String {
    query
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| w.chars().count() > 1 && !FILLER.contains(&w.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Most searches one album hunt makes before waiting to try again.
pub const MOST_ALBUM_QUERIES: usize = 6;

/// The Soulseek searches for an album, best first, each a different way shared
/// folders name it. Every search requires all its words, so later ones drop words
/// folders often lack:
///
/// 1. artist and title, as [`search_query`] makes it;
/// 2. without an edition named outside brackets ("Deluxe Edition", "CD1");
/// 3. without accents ("Bjork Homogenic"), when there are any;
/// 4. without filler words and lone letters;
/// 5. the title alone, when it's distinctive enough;
/// 6. the first of several credited artists with the title;
/// 7. the artist and the title's first two words, for long titles that folders shorten.
///
/// No two the same, none shorter than 3 characters, at most [`MOST_ALBUM_QUERIES`].
#[must_use]
pub fn album_queries(artist: &str, album: &str) -> Vec<String> {
    let title = strip_edition(album);
    let title = if title.is_empty() { clean_title(album) } else { title };
    let first = search_query(Some(artist), album);
    let plain = search_query(Some(artist), &title);
    let mut candidates = vec![first, plain.clone()];
    if delune_core::text::has_accents(&plain) {
        candidates.push(delune_core::text::fold(&plain));
    }
    candidates.push(bare(&delune_core::text::fold(&plain)));
    if distinctive(&title) {
        candidates.push(search_query(None, &title));
    }
    if let Some(primary) = primary_artist(artist) {
        candidates.push(bare(&search_query(Some(primary), &title)));
    }
    let title_words: Vec<&str> =
        title.split_whitespace().filter(|w| !FILLER.contains(&w.to_lowercase().as_str())).collect();
    if title_words.len() >= 3 {
        candidates.push(bare(&search_query(Some(artist), &title_words[..2].join(" "))));
    }

    let mut out: Vec<String> = Vec::new();
    for candidate in candidates {
        let candidate = collapse(&candidate);
        // Peers compare case-insensitively, but not always without accents.
        let key = candidate.to_lowercase();
        let usable = candidate.chars().count() >= 3 && candidate.split_whitespace().any(|w| w.chars().count() > 1);
        if usable && !out.iter().any(|q| q.to_lowercase() == key) {
            out.push(candidate);
        }
    }
    out.truncate(MOST_ALBUM_QUERIES);
    out
}

/// `query` without the words of a phrase Soulseek won't search for, when what's
/// left is still worth searching: "Artist Album" with a banned artist becomes
/// "Album". `None` when too little is left.
#[must_use]
pub fn without_phrase(query: &str, phrase: &str) -> Option<String> {
    let banned = delune_core::text::words(phrase);
    let kept: Vec<&str> = query
        .split_whitespace()
        .filter(|w| {
            let f = delune_core::text::fold(w);
            !f.split_whitespace().all(|part| banned.iter().any(|b| b == part))
        })
        .collect();
    let out = kept.join(" ");
    let letters: usize = kept.iter().map(|w| w.chars().filter(|c| c.is_alphanumeric()).count()).sum();
    (letters >= 4 && out != query.trim()).then_some(out)
}

/// Split a video title like "Radiohead - No Surprises (Official Video)" into artist
/// and title, using the channel name to decide which side is the artist.
///
/// YouTube's auto-generated "Artist - Topic" channels upload plain track titles, so
/// the channel is the artist. Otherwise "Artist - Title" is by far the most common
/// shape; without a dash the channel is the best guess.
#[must_use]
pub fn split_video_title(title: &str, channel: &str) -> (String, String) {
    let channel = channel.trim();
    if let Some(artist) = channel.strip_suffix(" - Topic") {
        return (artist.trim().to_owned(), clean_title(title));
    }
    let channel = channel.strip_suffix("VEVO").unwrap_or(channel).trim();
    // An artist's own channel: all after the dash is the song, even "Prince - 1999".
    if let Some((artist, track)) = title.split_once(" - ")
        && has_words(artist)
        && has_words(track)
        && artist_key(artist) == artist_key(channel)
    {
        return (artist.trim().to_owned(), clean_title(track));
    }
    let cleaned = clean_title(title);
    match cleaned.split_once(" - ") {
        Some((artist, track)) if !artist.trim().is_empty() && !track.trim().is_empty() => {
            (artist.trim().to_owned(), track.trim().to_owned())
        }
        _ => (channel.to_owned(), cleaned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_editions_outside_brackets_and_disc_markers() {
        assert_eq!(strip_edition("Discovery Deluxe Edition"), "Discovery");
        assert_eq!(strip_edition("Rumours 35th Anniversary Expanded Edition"), "Rumours");
        assert_eq!(
            strip_edition("Mellon Collie and the Infinite Sadness CD1"),
            "Mellon Collie and the Infinite Sadness"
        );
        assert_eq!(strip_edition("Physical Graffiti Disc 2"), "Physical Graffiti");
        assert_eq!(strip_edition("In Rainbows (Explicit) [2016 Remaster]"), "In Rainbows");
        assert_eq!(strip_edition("1999"), "1999", "a year that is the title stays");
        assert_eq!(strip_edition("Deluxe"), "Deluxe", "a title of nothing but edition words stays");
        assert_eq!(strip_edition("Special Herbs"), "Special Herbs", "not an edition without an edition word");
        assert_eq!(strip_edition("Abbey Road - Remastered 2009"), "Abbey Road");
    }

    #[test]
    fn album_queries_go_from_exact_to_broad() {
        assert_eq!(
            album_queries("Fleetwood Mac", "Rumours 35th Anniversary Expanded Edition"),
            ["Fleetwood Mac Rumours 35th Anniversary Expanded Edition", "Fleetwood Mac Rumours", "Rumours"]
        );
        assert_eq!(album_queries("Björk", "Homogenic"), ["Björk Homogenic", "bjork homogenic", "Homogenic"]);
        assert_eq!(
            album_queries("Pink Floyd", "The Dark Side of the Moon (2011 Remaster)"),
            [
                "Pink Floyd The Dark Side of the Moon",
                "pink floyd dark side moon",
                "The Dark Side of the Moon",
                "Pink Floyd Dark Side"
            ]
        );
        let jay = album_queries("JAY-Z & Kanye West", "Watch The Throne (Deluxe)");
        assert_eq!(jay[0], "JAY-Z Kanye West Watch The Throne");
        assert!(jay.contains(&"JAY-Z Watch Throne".to_owned()), "{jay:?}");
        assert_eq!(album_queries("Burial", "Untrue"), ["Burial Untrue"], "short single words aren't searched alone");
        assert!(!album_queries("Queen", "Greatest Hits").contains(&"Greatest Hits".to_owned()), "too common alone");
        for queries in [album_queries("A", "B"), album_queries("Sigur Rós", "( )")] {
            assert!(queries.len() <= MOST_ALBUM_QUERIES);
            assert!(queries.iter().all(|q| q.chars().count() >= 3), "{queries:?}");
        }
    }

    #[test]
    fn banned_phrases_are_left_out_when_enough_is_left() {
        assert_eq!(without_phrase("Some Artist Great Album", "some artist").as_deref(), Some("Great Album"));
        assert_eq!(without_phrase("Some Artist EP", "some artist"), None, "too little left");
        assert_eq!(without_phrase("Burial Untrue", "nothing"), None, "nothing to leave out");
    }

    #[test]
    fn broader_queries_drop_noise_then_filler() {
        assert_eq!(
            broader_queries("Pink Floyd The Dark Side of the Moon (2011 Remaster)"),
            ["Pink Floyd The Dark Side of the Moon", "Pink Floyd Dark Side Moon"]
        );
        assert_eq!(broader_queries("Daft Punk - Discovery"), ["Daft Punk Discovery"]);
        assert!(broader_queries("burial untrue").is_empty());
        assert!(broader_queries("The The").is_empty(), "nothing useful left");
        assert_eq!(broader_queries("Sigur Rós: ()"), ["Sigur Rós:", "Sigur Rós"]);
    }

    #[test]
    fn strips_edition_noise_but_keeps_real_titles() {
        assert_eq!(clean_title("Discovery (Deluxe Edition) [2011 Remaster]"), "Discovery");
        assert_eq!(clean_title("Wish You Were Here - 2011 Remastered Version"), "Wish You Were Here");
        assert_eq!(clean_title("Paper Tiger - Remastered"), "Paper Tiger");
        assert_eq!(clean_title("Selected Ambient Works 85-92"), "Selected Ambient Works 85-92");
        assert_eq!(clean_title("Shine On You Crazy Diamond - Pts. 1-5"), "Shine On You Crazy Diamond - Pts. 1-5");
        assert_eq!(clean_title("Walk On Water feat. Beyoncé"), "Walk On Water");
        assert_eq!(clean_title("No Surprises (Official Video)"), "No Surprises");
    }

    #[test]
    fn titles_in_brackets_are_searched_for() {
        assert_eq!(search_query(Some("Crystal Castles"), "(III)"), "Crystal Castles III");
        assert_eq!(search_query(Some("Crystal Castles"), "(II) [Remastered]"), "Crystal Castles II");
        assert_eq!(clean_title("(III) - Remastered"), "III");
        assert_eq!(
            search_query(Some("Lynyrd Skynyrd"), "(Pronounced 'Lĕh-'nérd 'Skin-'nérd) [Expanded Edition]"),
            "Lynyrd Skynyrd Pronounced 'Lĕh-'nérd 'Skin-'nérd"
        );
        assert_eq!(album_queries("Crystal Castles", "(III)"), ["Crystal Castles III"]);
        assert_eq!(clean_title("(What's the Story) Morning Glory?"), "Morning Glory?");
        assert_eq!(clean_title("÷ (Deluxe)"), "÷");
        assert_eq!(clean_title("( )"), "", "Sigur Rós's untitled album has no words to keep");
    }

    #[test]
    fn a_bracket_that_never_closes_keeps_the_title() {
        assert_eq!(clean_title("Discovery (Deluxe"), "Discovery");
        assert_eq!(clean_title("Wish You Were Here [2011 Remaster"), "Wish You Were Here");
        assert_eq!(clean_title("(What's the Story Morning Glory?"), "What's the Story Morning Glory?");
        assert_eq!(clean_title("Doolittle (Pixies"), "Doolittle Pixies");
        assert_eq!(clean_title("Doolittle) [Remastered]"), "Doolittle");
    }

    #[test]
    fn brackets_inside_a_word_are_part_of_the_name() {
        assert_eq!(search_query(Some("(G)I-DLE"), "I Burn (Deluxe)"), "(G)I-DLE I Burn");
        assert_eq!(search_query(Some("f(x)"), "4 Walls"), "f(x) 4 Walls");
        assert_eq!(clean_title("[MV]Hello"), "Hello");
        assert_eq!(clean_title("Discovery(Deluxe)"), "Discovery");
        assert_eq!(clean_title("Alive(Live)"), "Alive");
    }

    #[test]
    fn builds_queries_soulseek_can_match() {
        assert_eq!(
            search_query(Some("Radiohead"), "OK Computer OKNOTOK 1997 2017"),
            "Radiohead OK Computer OKNOTOK 1997 2017"
        );
        assert_eq!(search_query(Some("Various Artists"), "Now 100"), "Now 100");
        assert_eq!(search_query(Some("Daft Punk"), "Discovery (Deluxe)"), "Daft Punk Discovery");
        assert_eq!(search_query(Some("Simon & Garfunkel"), "-Bookends"), "Simon Garfunkel Bookends");
        assert_eq!(search_query(Some("Beck"), "Beck - Sea Change"), "Beck Sea Change");
        assert_eq!(search_query(Some("Air"), "Airbag"), "Air Airbag", "only a whole name counts as named");
    }

    #[test]
    fn splits_video_titles() {
        assert_eq!(
            split_video_title("Radiohead - No Surprises", "Radiohead"),
            ("Radiohead".into(), "No Surprises".into())
        );
        assert_eq!(split_video_title("Walk On Water", "Eminem - Topic"), ("Eminem".into(), "Walk On Water".into()));
        assert_eq!(
            split_video_title("Adele - Hello (Official Music Video)", "AdeleVEVO"),
            ("Adele".into(), "Hello".into())
        );
        assert_eq!(split_video_title("Flickermood", "Forss"), ("Forss".into(), "Flickermood".into()));
        assert_eq!(
            split_video_title("The Smashing Pumpkins - 1979 (Official Music Video)", "SmashingPumpkinsVEVO"),
            ("The Smashing Pumpkins".into(), "1979".into()),
            "a year can be the whole song title"
        );
    }
}
