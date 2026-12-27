//! Whether a shared file or a library song is the song someone means.
//!
//! The same rules as the web's `titleKey` (web/src/lib/track-name.ts) and the iPhone's
//! `LibraryCopy.songKey`, held to one table: fixtures/matching/tracks.json. Case, accents,
//! full-width letters, punctuation and notes ("(Remastered)", "[feat. X]", "- 2011
//! Remaster", "feat. X") don't count, and "&" reads as "and". A version ("(Remix)",
//! "(Live)") stays: that's another recording. Only the same key is the same song: "Night"
//! isn't "Nightmare". A missed match costs a download; a wrong one hides a song the
//! library doesn't have.

use crate::text::{compose_kana, is_combining_mark, narrow, push_folded};

const AUDIO: &[&str] =
    &["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape", "dsf", "dff"];

/// Lower case, full-width as plain, accents off; punctuation and brackets kept.
fn lower(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in compose_kana(title).chars().map(narrow) {
        if is_combining_mark(c) {
            continue;
        }
        for l in c.to_lowercase().filter(|&l| !is_combining_mark(l)) {
            push_folded(&mut out, l);
        }
    }
    out
}

/// Whether a bracket group is a note on the recording: who's on it, a remaster, a label.
fn is_note(inner: &str) -> bool {
    let start = inner.trim_start();
    let word = |w: &str| {
        start.strip_prefix(w).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    };
    start.starts_with("feat")
        || word("ft")
        || word("with")
        || word("prod")
        || word("from")
        || word("taken from")
        || ["remaster", "explicit", "clean", "bonus", "album version", "mono", "stereo"]
            .iter()
            .any(|n| inner.contains(n))
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && word.chars().all(|c| c.is_ascii_digit())
}

/// A dash tail that only labels the recording: "2011 Remaster", "Remastered", "Mono".
fn is_dash_label(part: &str) -> bool {
    let words: Vec<String> = part.split_whitespace().map(str::to_lowercase).collect();
    // Where it's from: "From \"Paper Ships\"", "Taken from the film".
    match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["from", _, ..] | ["taken", "from", _, ..] => return true,
        _ => {}
    }
    let mut rest: &[String] = &words;
    if rest.first().is_some_and(|w| is_year(w)) {
        rest = &rest[1..];
    }
    if rest.first().is_some_and(|w| w == "digital" || w == "digitally") {
        rest = &rest[1..];
    }
    let core = match rest {
        [a, b, ..] if (a == "bonus" && b == "track") || (a == "album" && b == "version") => 2,
        [a, ..] if matches!(a.as_str(), "remaster" | "remastered" | "explicit" | "clean" | "mono" | "stereo") => 1,
        _ => return false,
    };
    match &rest[core..] {
        [] => true,
        [w] => w == "version" || is_year(w),
        _ => false,
    }
}

/// Split on a dash that's a word of its own, as "Artist - Title" names are.
/// En and em dashes count too.
fn dash_parts(text: &str) -> Vec<String> {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .split(|w| matches!(*w, "-" | "\u{2013}" | "\u{2014}"))
        .map(|run| run.join(" "))
        .collect()
}

/// A bracketed number reads as a plain one: "(01) Title" and "[01] Title" are "01 Title".
fn tidy_stem(stem: &str) -> String {
    let stem = stem.trim();
    let mut chars = stem.chars();
    let close = match chars.next() {
        Some('(') => ')',
        Some('[') => ']',
        _ => return stem.to_owned(),
    };
    let inner = &stem[1..];
    let n = inner.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&n) && inner[n..].starts_with(close) {
        format!("{} {}", &inner[..n], inner[n + 1..].trim_start())
    } else {
        stem.to_owned()
    }
}

/// A dash segment that names a version ("Live", "Radio Edit"): another recording, never an artist.
fn is_version(part: &str) -> bool {
    const WORDS: &[&str] = &[
        "live",
        "remix",
        "mix",
        "edit",
        "acoustic",
        "instrumental",
        "demo",
        "reprise",
        "version",
        "session",
        "unplugged",
        "rework",
        "dub",
        "extended",
        "karaoke",
        "cappella",
        "stripped",
        "cover",
    ];
    part.split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w.to_lowercase().as_str()))
}

/// Every title a shared file name could hold, best guess ([`file_title_in`]) first. After a
/// track number, any one dash segment, first or last, may be an artist: "01 - Other Guy -
/// Title" on a compilation, "01 Title - Velvet Harbor". A segment that names a version
/// ("- Live") never is, and the album or its artist (`context`) is never the title. The
/// whole name is a guess too, for titles that start with a number ("99 Lanterns").
#[must_use]
pub fn file_titles(file_name: &str, context: &[&str]) -> Vec<String> {
    let primary = file_title_in(file_name, context);
    let leaf = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let Some(dot) = leaf.rfind('.').filter(|&d| d > 0) else { return vec![primary] };
    if !AUDIO.contains(&leaf[dot + 1..].to_ascii_lowercase().as_str()) {
        return vec![primary];
    }
    let stem = tidy_stem(&leaf[..dot]).replace('_', " ");
    let stem = stem.trim().to_owned();
    let mut titles = vec![primary, stem.clone()];
    let parts = dash_parts(&stem);
    let number = |p: &str| (1..=3).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit());
    let rest: Option<Vec<String>> = match parts.iter().position(|p| number(p)) {
        Some(i) if i + 1 < parts.len() => Some(parts[i + 1..].to_vec()),
        _ => after_position(&stem).map(dash_parts),
    };
    if let Some(rest) = rest.filter(|r| !r.is_empty()) {
        titles.push(rest.join(" - "));
        if rest.len() > 1 {
            titles.push(rest[1..].join(" - "));
            // "03 - Glass Hours - Glass Hours Again": what's left is the album's name, not the
            // title, unless what's dropped is a name the context knows ("03 Glass Hours - Velvet Harbor").
            let known = |part: &str| context.iter().any(|c| !c.is_empty() && song_key(c) == song_key(part));
            let before = rest[..rest.len() - 1].join(" - ");
            let tail = &rest[rest.len() - 1];
            if !is_version(tail) && (!known(&before) || known(tail)) {
                titles.push(before);
            }
        }
    }
    let mut seen = Vec::new();
    titles.retain(|t| {
        !t.is_empty() && !seen.contains(t) && {
            seen.push(t.clone());
            true
        }
    });
    titles
}

/// The comparison key for a song title.
#[must_use]
pub fn song_key(title: &str) -> String {
    let lowered = lower(title);
    // Bracket groups: dropped when they're a note, else kept as words.
    let mut kept = String::with_capacity(lowered.len());
    let mut rest = lowered.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        kept.push_str(&rest[..open]);
        let close = if rest.as_bytes()[open] == b'(' { ')' } else { ']' };
        let inside = &rest[open + 1..];
        let Some(end) = inside.find(close) else {
            // One that never closes is only a character.
            kept.push_str(&rest[open..=open]);
            rest = inside;
            continue;
        };
        let inner = &inside[..end];
        if !is_note(inner) {
            kept.push(' ');
            kept.push_str(inner);
            kept.push(' ');
        }
        rest = &inside[end + 1..];
    }
    kept.push_str(rest);
    let parts = dash_parts(&kept);
    let mut text = parts
        .iter()
        .enumerate()
        .filter(|(i, part)| *i == 0 || !is_dash_label(part))
        .map(|(_, part)| part.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    // A featured artist without brackets: "Glass Hours feat. Bo Rix".
    if let Some(cut) = bare_feature(&text) {
        text.truncate(cut);
    }
    text.replace('&', "and").replace("colour", "color").chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Where " feat. ", " ft. " or " featuring " starts, if anywhere.
fn bare_feature(text: &str) -> Option<usize> {
    text.char_indices().filter(|(_, c)| c.is_whitespace()).find_map(|(i, c)| {
        let after = &text[i + c.len_utf8()..];
        let marker = ["feat. ", "feat ", "ft. ", "featuring "]
            .iter()
            .any(|m| after.strip_prefix(m.trim_end()).is_some_and(|r| r.starts_with(char::is_whitespace)));
        marker.then_some(i)
    })
}

/// Whether two titles are the same song.
#[must_use]
pub fn same_song(a: &str, b: &str) -> bool {
    let key = song_key(a);
    !key.is_empty() && key == song_key(b)
}

/// The song title in a shared file name, read the way the web reads it (`parseTrackName`):
/// "Artist - Album - 03 - Time.flac", "03. Time.flac", "2-04 Lift.flac" and "A1 Time.flac"
/// are all "Time". A file that isn't audio keeps its whole name.
#[must_use]
pub fn file_title(file_name: &str) -> String {
    file_title_in(file_name, &[])
}

/// [`file_title`], knowing the album and its artist (`context`): "03 - Velvet Harbor -
/// Sundial.flac" is then "Sundial" too, unless all that follows the name is a label.
#[must_use]
pub fn file_title_in(file_name: &str, context: &[&str]) -> String {
    let leaf = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let Some(dot) = leaf.rfind('.').filter(|&d| d > 0) else { return leaf.to_owned() };
    if !AUDIO.contains(&leaf[dot + 1..].to_ascii_lowercase().as_str()) {
        return leaf.to_owned();
    }
    let tidied = tidy_stem(&leaf[..dot]);
    let raw = tidied.as_str();

    // Scene releases: "01-artist-title_words.flac".
    if !raw.contains(' ')
        && let Some((number, rest)) = raw.split_once('-')
        && (1..=3).contains(&number.len())
        && number.chars().all(|c| c.is_ascii_digit())
        && !rest.is_empty()
        && !rest.starts_with('-')
    {
        let parts: Vec<String> =
            rest.split('-').map(|p| p.replace('_', " ").trim().to_owned()).filter(|p| !p.is_empty()).collect();
        let title = if parts.len() > 1 { parts[1..].join(" - ") } else { parts.first().cloned().unwrap_or_default() };
        if !title.is_empty() {
            return title;
        }
    }

    let stem = raw.replace('_', " ");
    let stem = stem.trim();
    let mut parts = dash_parts(stem);
    let number = |p: &str| (1..=3).contains(&p.trim().len()) && p.trim().chars().all(|c| c.is_ascii_digit());
    if let Some(i) = parts.iter().position(|p| number(p))
        && i + 1 < parts.len()
    {
        let known: Vec<String> = context.iter().map(|c| song_key(c)).filter(|k| !k.is_empty()).collect();
        let mut rest = &parts[i + 1..];
        while rest.len() > 1 && known.contains(&song_key(&rest[0])) && !is_dash_label(&rest[1]) {
            rest = &rest[1..];
        }
        return rest.join(" - ");
    }
    if let Some(title) = after_position(stem) {
        return title.to_owned();
    }
    while parts.len() > 1 && parts.last().is_some_and(|p| is_dash_label(p)) {
        parts.pop();
    }
    parts.pop().unwrap_or_else(|| stem.to_owned())
}

fn is_separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | '-' | ')')
}

/// What follows the separators at the start of `rest`, when there are some and something follows.
fn title_after(rest: &str) -> Option<&str> {
    let title = rest.trim_start_matches(is_separator);
    (title.len() < rest.len() && !title.is_empty()).then_some(title)
}

/// The title after a leading "A1 ", "03. " or "2-04 ".
fn after_position(stem: &str) -> Option<&str> {
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).count();
    // Vinyl sides.
    if let Some(first) = stem.chars().next()
        && ('A'..='H').contains(&first)
    {
        let n = digits(&stem[1..]);
        if (1..=2).contains(&n)
            && let Some(title) = title_after(&stem[1 + n..])
        {
            return Some(title);
        }
    }
    // "2-04": a disc, then the track.
    let bytes = stem.as_bytes();
    if bytes.len() > 2 && bytes[0].is_ascii_digit() && matches!(bytes[1], b'-' | b'.') {
        let n = digits(&stem[2..]);
        if (1..=3).contains(&n)
            && let Some(title) = title_after(&stem[2 + n..])
        {
            return Some(title);
        }
    }
    let n = digits(stem);
    if (1..=3).contains(&n) {
        return title_after(&stem[n..]);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(song_key("Glass Hours (2011 Remaster)"), "glasshours");
        assert_eq!(song_key("Glass Hours - 2011 Remaster"), "glasshours");
        assert_eq!(song_key("Glass Hours feat. Bo Rix"), "glasshours");
        assert_eq!(song_key("Glass Hours (Remix)"), "glasshoursremix");
        assert_eq!(song_key("Glass Hours - Live"), "glasshourslive");
        assert_eq!(song_key("ＮＥＯＮ ＬＡＲＣＨ"), "neonlarch");
        assert_eq!(song_key("Salt & Ember"), "saltandember");
        assert_eq!(song_key("ひかり"), "ひかり");
        assert!(!same_song("Night", "Nightmare"));
        assert!(!same_song("?!", "..."));
    }

    /// The shared table (fixtures/matching/tracks.json) the web and iOS read too.
    #[test]
    fn the_shared_track_table_holds() {
        #[derive(serde::Deserialize)]
        struct Case {
            id: String,
            library: String,
            file: String,
            owned: bool,
            artist: Option<String>,
            album: Option<String>,
        }
        #[derive(serde::Deserialize)]
        struct Table {
            artist: String,
            album: String,
            cases: Vec<Case>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/tracks.json");
        let table: Table = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(table.cases.len() > 1000);
        let wrong: Vec<String> = table
            .cases
            .iter()
            .filter(|c| {
                !std::path::Path::new(&c.file).extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")) && {
                    let context =
                        [c.artist.as_ref().unwrap_or(&table.artist).as_str(), c.album.as_ref().unwrap_or(&table.album)];
                    file_titles(&c.file, &context).iter().any(|t| same_song(t, &c.library)) != c.owned
                }
            })
            .map(|c| format!("{}: {:?} against {:?}", c.id, c.file, c.library))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn guesses_from_a_file_name() {
        let ctx = ["Velvet Harbor", "Glass Hours"];
        assert_eq!(
            file_titles("01 - Other Guy - Song Title.flac", &ctx),
            ["Other Guy - Song Title", "01 - Other Guy - Song Title", "Song Title", "Other Guy"]
        );
        assert_eq!(
            file_titles("01 Song Title - Live.flac", &ctx),
            ["Song Title - Live", "01 Song Title - Live", "Live"]
        );
        assert_eq!(file_titles("(01) Song Title.flac", &ctx), ["Song Title", "01 Song Title"]);
        assert_eq!(file_titles("[01] - Song Title.flac", &ctx), ["Song Title", "01 - Song Title"]);
        assert_eq!(file_titles("(1999) Song.flac", &ctx), ["(1999) Song"]);
        assert_eq!(file_titles("cover.jpg", &ctx), ["cover.jpg"]);
        assert_eq!(
            file_titles("03 - Glass Hours - Glass Hours Again.flac", &ctx),
            ["Glass Hours Again", "03 - Glass Hours - Glass Hours Again", "Glass Hours - Glass Hours Again"]
        );
        assert_eq!(
            file_titles("03 Glass Hours - Velvet Harbor.flac", &ctx),
            ["Glass Hours - Velvet Harbor", "03 Glass Hours - Velvet Harbor", "Velvet Harbor", "Glass Hours"]
        );
        assert_eq!(file_titles("01 \u{2013} Velvet Harbor \u{2014} Song.flac", &ctx)[0], "Song");
        assert_eq!(tidy_stem("[01]Song"), "01 Song");
        assert_eq!(tidy_stem("(01 Song"), "(01 Song");
        assert_eq!(tidy_stem("(0001) Song"), "(0001) Song");
        assert_eq!(tidy_stem("x"), "x");
        for version in ["Live", "Radio Edit", "Bo Rix Remix", "live at home"] {
            assert!(is_version(version), "{version:?}");
        }
        for name in ["Velvet Harbor", "Oliver", "Mixology", ""] {
            assert!(!is_version(name), "{name:?}");
        }
        assert!(!same_song(&file_titles("01 - Other Guy - Nightmare.flac", &ctx)[2], "Night"));
    }

    #[test]
    fn notes_in_brackets() {
        for note in ["feat. bo", "featuring bo", "ft. bo", "ft", "with bo", "prod. bo", " with bo", "2011 remaster"] {
            assert!(is_note(note), "{note:?}");
        }
        for words in ["ftw", "with_bo", "withering", "producer", "live", "bo rix remix", "", "featherless"] {
            assert_eq!(is_note(words), words.starts_with("feat"), "{words:?}");
        }
        for label in ["explicit", "clean", "bonus track", "album version", "mono", "stereo", "remastered"] {
            assert!(is_note(label), "{label:?}");
        }
    }

    #[test]
    fn dash_labels() {
        let labels = [
            "2011 Remaster",
            "Remastered",
            "Remaster",
            "Digital Remaster",
            "Digitally Remastered 2009",
            "Bonus Track",
            "Album Version",
            "Remaster Version",
            "Remaster 2011",
            "Explicit",
            "Clean",
            "Mono",
            "Stereo",
            "  Remastered  ",
        ];
        for label in labels {
            assert!(is_dash_label(label), "{label:?}");
        }
        let not = [
            "Bonus",
            "Album",
            "Album Mix",
            "Track Bonus",
            "Remaster Mix",
            "Mono Live",
            "Live",
            "",
            "2011",
            "Remastered 2011 Version",
            "Remaster 201",
            "Remaster 20111",
            "Remaster 20a1",
            "201 Remaster",
            "Digital",
            "Bonus Version",
            "Album Track",
            "Version Remaster",
        ];
        for words in not {
            assert!(!is_dash_label(words), "{words:?}");
        }
        assert!(is_year("2011") && !is_year("201") && !is_year("20a1") && !is_year("20111"));
    }

    #[test]
    fn dashes_split_only_as_words() {
        let parts = |s: &str| dash_parts(s);
        assert_eq!(parts("a - b"), ["a", "b"]);
        assert_eq!(parts("a   -   b - c"), ["a", "b", "c"]);
        assert_eq!(parts("a-b"), ["a-b"]);
        assert_eq!(parts("a -b"), ["a -b"]);
        assert_eq!(parts("a- b"), ["a- b"]);
        assert_eq!(parts("solo"), ["solo"]);
        assert_eq!(song_key("Glass Hours - Live - 2011 Remaster"), "glasshourslive");
        assert_eq!(song_key("Glass Hours - Bonus"), "glasshoursbonus");
    }

    #[test]
    fn brackets() {
        assert_eq!(song_key("Glass (Hours"), "glasshours", "one that never closes is a character");
        assert_eq!(song_key("Glass [Hours (Live)"), "glasshourslive");
        assert_eq!(song_key("Glass Hours [Explicit] (Live)"), "glasshourslive");
        assert_eq!(song_key("(Intro)"), "intro");
        assert_eq!(song_key("Glass Hours (with Bo Rix) [Remix]"), "glasshoursremix");
        assert_eq!(song_key("Glass Hours featuring Bo"), "glasshours");
        assert_eq!(song_key("Glass Hours ft. Bo"), "glasshours");
        assert_eq!(song_key("Glass Hours ft Bo"), "glasshoursftbo", "\"ft\" without a dot is a word");
        assert_eq!(song_key("Featuring Glass"), "featuringglass", "only after the title");
        assert_eq!(song_key("Colour Field"), "colorfield");
        assert_eq!(song_key("Bjo\u{308}rk"), "bjork");
    }

    #[test]
    fn titles_from_file_names() {
        assert_eq!(file_title("Velvet Harbor - Glass Hours - 03 - Sundial.flac"), "Sundial");
        assert_eq!(file_title("03. Sundial.flac"), "Sundial");
        assert_eq!(file_title("2-04 Sundial.flac"), "Sundial");
        assert_eq!(file_title("A1 Sundial.flac"), "Sundial");
        assert_eq!(file_title("03_Glass_Hours.flac"), "Glass Hours");
        assert_eq!(file_title("01-velvet_harbor-sundial.flac"), "sundial");
        assert_eq!(file_title("Sundial - 2011 Remaster.flac"), "Sundial");
        assert_eq!(file_title("Velvet Harbor - Sundial.flac"), "Sundial");
        assert_eq!(file_title("cover.jpg"), "cover.jpg");
        assert_eq!(file_title("2041.flac"), "2041");
        assert_eq!(file_title("B12 Sundial.flac"), "Sundial");
        assert_eq!(file_title("I12 Sundial.flac"), "I12 Sundial", "sides go A to H");
        assert_eq!(file_title("A123 Sundial.flac"), "A123 Sundial");
        assert_eq!(file_title("1.04 Sundial.flac"), "Sundial");
        assert_eq!(file_title("2-1234 Sundial.flac"), "1234 Sundial", "as the web reads it");
        assert_eq!(file_title("1234 Sundial.flac"), "1234 Sundial");
        assert_eq!(file_title("03 .flac"), "03");
        assert_eq!(file_title("03).Sundial.flac"), "Sundial");
        assert_eq!(file_title("Music/Album/03 Sundial.FLAC"), "Sundial");
        assert_eq!(file_title("Music\\Album\\03 Sundial.mp3"), "Sundial");
        assert_eq!(file_title(".flac"), ".flac");
        assert_eq!(file_title("notes.txt"), "notes.txt");
        assert_eq!(file_title("01-velvet_harbor-glass_hours-live.flac"), "glass hours - live");
        assert_eq!(file_title("01--x.flac"), "x");
        assert_eq!(file_title("1234-x.flac"), "1234-x");
        assert_eq!(file_title("Velvet Harbor - Glass Hours - 1234 - x.flac"), "x");
    }
}
