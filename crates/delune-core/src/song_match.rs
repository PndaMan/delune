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
            // A final sigma is a sigma: "ΑΝΕΜΟΣ" is "ανεμος".
            push_folded(&mut out, if l == 'ς' { 'σ' } else { l });
        }
    }
    out
}

/// Whether a bracket group drops out of a title ([`is_note`]).
fn drops(inner: &str) -> bool {
    is_note(inner)
}

/// Words that name another recording or song, even beside a note word.
const VERSION_WORDS: &[&str] = &[
    "remix",
    "mix",
    "edit",
    "live",
    "acoustic",
    "instrumental",
    "demo",
    "rework",
    "vip",
    "dub",
    "extended",
    "again",
    "pt",
    "part",
    "reprise",
    "interlude",
    "intro",
    "outro",
    "session",
    "sessions",
    "unplugged",
    "sped",
    "slowed",
    "orchestral",
    "karaoke",
    "cappella",
    "acapella",
    "stripped",
    "cover",
    "piano",
    "reverb",
    "nightcore",
    "recorded",
    "rerecorded",
    "8d",
    "take",
    "takes",
    "outtake",
    "alternate",
    "alt",
    "rehearsal",
    "skit",
];

fn names_version(text: &str) -> bool {
    alnum_words(&text.to_lowercase()).iter().any(|w| VERSION_WORDS.contains(&w.as_str()))
}

/// Whether a bracket group is only a note on the recording, by an allowlist: who's on it ("feat.
/// Bo Rix", "Produced by Bo Rix") unless that names a version or a group, or the release it's
/// from ([`source_note`]); how the file was made
/// ("24-96", "FLAC"); a catalogue number; or only [`TAG_WORDS`] ("2011 Remaster", "Official
/// Audio", "Original Mix"). Any other word is another recording: "(Reimagined)", "(Monologue)".
fn is_note(inner: &str) -> bool {
    let lowered = inner.to_lowercase();
    if is_quality(&lowered) || is_catalogue(&lowered) {
        return true;
    }
    let start = lowered.trim_start();
    let word = |w: &str| {
        start.strip_prefix(w).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    };
    // "With" is a credit like "feat.": "(with Bo Rix)" drops, "(with the Bo Rix Trio)" doesn't.
    if word("feat") || word("featuring") || word("ft") || word("with") || word("prod") || word("produced") {
        return plain_credit(&lowered);
    }
    if word("from") || word("taken from") {
        return source_note(&lowered);
    }
    only_tags(&alnum_words(&lowered))
}

/// Words that name a group, or how it played: "ft. Bo Rix Trio", "(feat. Orquesta Rix)" are other
/// recordings. A list, but missing a word only misses a mark.
const GROUP: &[&str] = &[
    "trio",
    "quartet",
    "quintet",
    "sextet",
    "septet",
    "octet",
    "combo",
    "orchestra",
    "orchestre",
    "orquesta",
    "orkest",
    "orch",
    "philharmonic",
    "philharmonia",
    "sinfonia",
    "symphony",
    "symphonic",
    "choir",
    "chorus",
    "singers",
    "band",
    "ensemble",
    "horns",
    "brass",
    "strings",
    "live",
    "unplugged",
    "session",
];

/// A credit that names no version and no group: "feat. Bo Rix".
fn plain_credit(text: &str) -> bool {
    !names_version(text) && !alnum_words(&text.to_lowercase()).iter().any(|w| GROUP.contains(&w.as_str()))
}

/// What a "From …" may name and still be the same recording: a release, or a quoted title.
const SOURCE_KINDS: &[&str] =
    &["film", "movie", "motion", "picture", "soundtrack", "ost", "series", "show", "game", "musical", "album", "ep"];

/// A source note: "From \"Paper Ships\"", "From the Motion Picture Soundtrack". "From the Concert"
/// and "From Live at the Hall" are other recordings.
fn source_note(text: &str) -> bool {
    let quoted = text.contains(['"', '\u{201c}', '\u{201d}', '\u{ab}', '\u{bb}', '\u{2018}', '\u{2019}'])
        || text.matches('\'').count() >= 2;
    let kind = alnum_words(&text.to_lowercase()).iter().any(|w| SOURCE_KINDS.contains(&w.as_str()));
    (quoted || kind) && plain_credit(text)
}

/// Letters that make a catalogue-like token a version ("RMX-1234", "LIVE1977") or a work number
/// ("BWV1007", "KV331"): significant, never dropped.
const NOT_CATALOGUE: &[&str] =
    &["rmx", "mix", "edit", "demo", "remix", "live", "take", "dub", "version", "ver", "rev", "v"];
const WORK_NUMBERS: &[&str] = &["bwv", "op", "k", "kv", "hob", "d", "rv", "hwv", "s", "woo"];

/// A catalogue number: one token of letters that name no version, then digits ("ABC-1234",
/// "SRCS1234"). "(Live 1977)" and "(Take 12)" aren't.
fn is_catalogue(text: &str) -> bool {
    let token = text.trim().to_lowercase();
    let letters: String = token.chars().take_while(char::is_ascii_alphabetic).collect();
    let digits = token[letters.len()..].trim_start_matches(['-', '_']);
    !token.contains(char::is_whitespace)
        && (2..=6).contains(&letters.len())
        && !VERSION_WORDS.contains(&letters.as_str())
        && !NOT_CATALOGUE.iter().any(|v| letters.contains(v))
        && !WORK_NUMBERS.contains(&letters.as_str())
        && (2..=6).contains(&digits.len())
        && digits.chars().all(|c| c.is_ascii_digit())
}

/// Words that only tag a recording, on their own.
const TAG_WORDS: &[&str] = &[
    "e",
    "explicit",
    "clean",
    "dirty",
    "uncensored",
    "mastered",
    "digital",
    "digitally",
    "mono",
    "stereo",
    "official",
    "audio",
    "video",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "bonus",
    "hidden",
    "album",
    "vinyl",
    "sacd",
    "deluxe",
    "single",
    "hq",
    "hd",
];
/// Words that tag a recording only after one of these: "Album Version", "Bonus Track", "Official
/// Music Video", "Remastered In 2011". "(Bonus Version)", "(Original Version)" and "(Mono Single
/// Version)" are versions; a remaster in any language ("Remasterizado") counts as "remastered".
const TAG_AFTER: &[(&str, &[&str])] = &[
    ("version", &["album", "explicit", "clean", "remastered"]),
    ("track", &["bonus", "hidden"]),
    ("rip", &["vinyl"]),
    ("for", &["mastered"]),
    ("itunes", &["for"]),
    ("edition", &["deluxe", "remastered"]),
    ("in", &["remastered"]),
    ("music", &["official"]),
    ("4k", &["official"]),
];
/// Two words that tag a recording only together.
const TAG_PAIRS: &[(&str, &str)] =
    &[("original", "mix"), ("lp", "version"), ("music", "video"), ("expanded", "edition")];

/// A remaster, in English or another language: "Remaster", "Remasterizado", "Remasterisé", "Rimasterizzato".
fn is_remaster(word: &str) -> bool {
    word.starts_with("remast") || word.starts_with("rimast")
}

/// Whether every word only tags a recording: [`TAG_WORDS`], [`TAG_AFTER`] and [`TAG_PAIRS`],
/// with the rest a quality tag or a year ("2011 Remaster", "Remastered 24-96").
fn only_tags(words: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    let mut rest: Vec<&str> = Vec::new();
    let mut prev: Option<&str> = None;
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if let Some(next) = words.get(i + 1)
            && TAG_PAIRS.contains(&(w, next.as_str()))
        {
            prev = Some(next.as_str());
            i += 2;
            continue;
        }
        let after = TAG_AFTER.iter().any(|(t, before)| *t == w && prev.is_some_and(|p| before.contains(&p)));
        if is_remaster(w) {
            prev = Some("remastered");
        } else if TAG_WORDS.contains(&w) || after {
            prev = Some(w);
        } else {
            rest.push(w);
        }
        i += 1;
    }
    rest.is_empty() || is_quality(&rest.join(" "))
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && word.chars().all(|c| c.is_ascii_digit())
}

const FORMATS: &[&str] = &["flac", "mp3", "alac", "aac", "wav", "ogg", "opus", "m4a", "aiff", "dsd", "mqa"];
const QUALITY_WORDS: &[&str] = &["hq", "hires", "lossless", "web", "cd", "vinyl", "v0"];

/// "96", "320", "44.1": a rate or a depth.
fn is_rate(word: Option<&str>) -> bool {
    word.is_some_and(|w| {
        let (whole, tenths) = w.split_once('.').unwrap_or((w, "0"));
        (2..=3).contains(&whole.len())
            && whole.chars().all(|c| c.is_ascii_digit())
            && tenths.len() == 1
            && tenths.chars().all(|c| c.is_ascii_digit())
    })
}

/// Runs of digits ("44.1" too) and of letters: "24bit" is "24", "bit".
fn runs(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        if chars[i].is_ascii_digit() {
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
        } else if chars[i].is_alphabetic() {
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
        } else {
            i += 1;
            continue;
        }
        out.push(chars[start..i].iter().collect());
    }
    out
}

/// A tag that only says how the file was made: "24-96", "24bit-96kHz", "FLAC", "320kbps", "HQ",
/// "Hi-Res", a year. Read word by word, as the web's `isQuality` reads it.
#[must_use]
pub fn is_quality(text: &str) -> bool {
    let lowered = text.to_lowercase().replace("hi-res", "hires").replace("hi res", "hires");
    let mut words: Vec<String> = Vec::new();
    for word in
        lowered.split(|c: char| c.is_whitespace() || matches!(c, '-' | '/' | '_' | ',')).filter(|w| !w.is_empty())
    {
        if FORMATS.contains(&word) || QUALITY_WORDS.contains(&word) {
            words.push(word.to_owned());
            continue;
        }
        // "24bit" is "24" "bit"; "96khz" is "96" "khz". Anything else (brackets, dots) is dropped.
        words.extend(runs(word));
    }
    if words.is_empty() {
        return false;
    }
    let at = |i: usize| words.get(i).map(String::as_str);
    let mut i = 0;
    let mut after_format = false;
    while i < words.len() {
        let a = words[i].as_str();
        let format = FORMATS.contains(&a);
        i += if is_year(a) || QUALITY_WORDS.contains(&a) || format {
            1
        } else if is_rate(Some(a)) && matches!(at(i + 1), Some("kbps" | "khz")) {
            2
        } else if is_rate(Some(a)) && at(i + 1) == Some("bit") {
            if is_rate(at(i + 2)) { if at(i + 3) == Some("khz") { 4 } else { 3 } } else { 2 }
        } else if is_rate(Some(a)) && is_rate(at(i + 1)) {
            if at(i + 2) == Some("khz") { 3 } else { 2 }
        } else if is_rate(Some(a)) && after_format {
            // "MP3 320".
            1
        } else {
            return false;
        };
        after_format = format;
    }
    true
}

/// A bracket group that's a note or a tag, as [`song_key`] drops them.
fn bracket_notes_out(text: &str) -> (String, bool) {
    let mut kept = String::with_capacity(text.len());
    let mut dropped = false;
    let mut rest = text;
    while let Some(open) = rest.find(['(', '[']) {
        kept.push_str(&rest[..open]);
        let close = if rest.as_bytes()[open] == b'(' { ')' } else { ']' };
        let inside = &rest[open + 1..];
        let Some(end) = inside.find(close) else {
            kept.push_str(&rest[open..=open]);
            rest = inside;
            continue;
        };
        let inner = &inside[..end];
        if drops(&inner.to_lowercase()) {
            kept.push(' ');
            dropped = true;
        } else {
            kept.push_str(&rest[open..=open + 1 + end]);
        }
        rest = &inside[end + 1..];
    }
    kept.push_str(rest);
    (kept, dropped)
}

/// A dash tail that only labels the recording: "2011 Remaster", "Remastered", "Mono".
fn is_dash_label(part: &str) -> bool {
    // Tags in brackets go first: "2011 Remaster [24-96]".
    let (bare, dropped) = bracket_notes_out(part);
    if bare.trim().is_empty() {
        return dropped;
    }
    if is_quality(&bare) {
        return true;
    }
    let words: Vec<String> = bare.split_whitespace().map(str::to_lowercase).collect();
    // Where it's from: "From \"Paper Ships\"", "Taken from the film". Not "From Live at the Hall".
    match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["from", _, ..] | ["taken", "from", _, ..] => return source_note(&bare),
        _ => {}
    }
    // The same tags as in brackets: "- Remastered Edition", "- Official Music Video".
    if is_catalogue(&bare) || only_tags(&alnum_words(&bare.to_lowercase())) {
        return true;
    }
    let mut rest: &[String] = &words;
    if rest.first().is_some_and(|w| is_year(w)) {
        rest = &rest[1..];
    }
    // "24 Bit", "24-Bit".
    match rest {
        [n, bit, ..] if n.len() == 2 && n.chars().all(|c| c.is_ascii_digit()) && bit == "bit" => rest = &rest[2..],
        [w, ..]
            if w.get(..2).is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
                && matches!(w.get(2..), Some("-bit" | "bit")) =>
        {
            rest = &rest[1..];
        }
        _ => {}
    }
    if rest.first().is_some_and(|w| w == "digital" || w == "digitally") {
        rest = &rest[1..];
    }
    let core = match rest {
        [a, b, ..] if (a == "bonus" && b == "track") || (a == "album" && b == "version") => 2,
        [a, ..]
            if matches!(
                a.as_str(),
                "remaster" | "remastered" | "explicit" | "clean" | "mono" | "stereo" | "single"
            ) =>
        {
            1
        }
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

/// A bracketed number reads as a plain one: "(01) Title" and "[01] Title" are "01 Title". Beside
/// spaces, an underscore is a separator (`01 Velvet Harbor_Glass Hours`), and so is a dash
/// straight after the number ("01–Glass Hours").
fn tidy_stem(stem: &str) -> String {
    let stem = stem.trim();
    let stem = if stem.contains(' ') {
        stem.split('_').map(str::trim).collect::<Vec<_>>().join(" - ")
    } else {
        stem.to_owned()
    };
    let n = stem.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&n) {
        let after = stem[n..].trim_start();
        if let Some(title) = after.strip_prefix(['\u{2013}', '\u{2014}']) {
            return format!("{} - {}", &stem[..n], title.trim_start());
        }
    }
    let stem = stem.as_str();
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
        "acapella",
        "sped",
        "slowed",
        "reverb",
        "orchestral",
        "piano",
        "nightcore",
        "sessions",
        "interlude",
        "vip",
        "pt",
        "part",
        "intro",
        "outro",
        "again",
        "8d",
        "take",
        "takes",
        "outtake",
        "alternate",
        "alt",
        "rehearsal",
        "skit",
    ];
    let lowered = part.trim().to_lowercase();
    ROMAN.contains(&lowered.as_str())
        || part.split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w.to_lowercase().as_str()))
}

/// Roman numerals a title's part may end in: "Glass Hours II".
const ROMAN: &[&str] = &["ii", "iii", "iv", "vi", "vii", "viii", "ix", "xi", "xii"];

/// A trailing dash segment that isn't part of the title: a featured artist ("feat. Bo Rix"), a
/// label ("2011 Remaster") or only tags ("Official Audio", "FLAC"). The artist, when the context
/// knows it, is checked apart.
fn tail_drops(part: &str) -> bool {
    let lowered = part.trim().to_lowercase();
    let first = lowered.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
    (matches!(first, "feat" | "ft" | "featuring") && plain_credit(&lowered))
        || is_dash_label(part)
        || is_quality(&lowered)
        || only_tags(&alnum_words(&lowered))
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
            // The last segment goes only when it's the artist the context knows ("03 Glass Hours -
            // Velvet Harbor"), a featured artist or tags: "07 Glass Hours - Part 2" and "01 Love -
            // Song" keep it. "03 - Glass Hours - Official Audio" isn't the album "Glass Hours".
            let known = |part: &str| context.iter().any(|c| !c.is_empty() && song_key(c) == song_key(part));
            let before = rest[..rest.len() - 1].join(" - ");
            let tail = &rest[rest.len() - 1];
            if known(tail) || (tail_drops(tail) && !known(&before)) {
                titles.push(before);
            }
        }
    }
    // A scene title's own tail goes the same way: "ひかり - 24-bit remaster".
    let own = dash_parts(&titles[0]);
    if own.len() > 1 && tail_drops(&own[own.len() - 1]) {
        let before = own[..own.len() - 1].join(" - ");
        if !context.iter().any(|c| !c.is_empty() && song_key(c) == song_key(&before)) {
            titles.push(before);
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
        if !drops(inner) {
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
    // A trailing "2011 Remaster" without a dash or brackets.
    let words: Vec<&str> = text.split_whitespace().collect();
    if let [.., year, last] = words.as_slice()
        && words.len() > 2
        && is_year(year)
        && matches!(*last, "remaster" | "remastered")
    {
        text = words[..words.len() - 2].join(" ");
    }
    // A featured artist without brackets: "Glass Hours feat. Bo Rix".
    if let Some(cut) = bare_feature(&text)
        && plain_credit(&text[cut..])
    {
        text.truncate(cut);
    }
    text.replace('&', "and").replace("colour", "color").split(|c: char| !c.is_alphanumeric()).map(part_word).collect()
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

/// The key of a library song's title. A tag-less library can name a song "Velvet Harbor - Glass
/// Hours": the artist (`artists`) before the dash isn't part of the title.
#[must_use]
pub fn library_key(title: &str, artists: &[&str]) -> String {
    // "With" the album's artist is no other recording: "Glass Hours (with Velvet Harbor)".
    let trimmed = title.trim_end();
    let title = match trimmed.rfind(['(', '[']) {
        Some(open)
            if trimmed.ends_with([')', ']']) && {
                let words = alnum_words(&trimmed[open + 1..trimmed.len() - 1].to_lowercase());
                words.first().is_some_and(|w| w == "with")
                    && artists
                        .iter()
                        .any(|a| !a.is_empty() && alnum_words(&lower(a).replace('&', " and ")) == words[1..])
            } =>
        {
            &trimmed[..open]
        }
        _ => title,
    };
    let parts = dash_parts(title);
    if parts.len() > 1
        && !is_dash_label(&parts[1])
        && artists.iter().any(|c| !c.is_empty() && song_key(c) == song_key(&parts[0]))
    {
        return song_key(&parts[1..].join(" - "));
    }
    song_key(title)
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

/// The group every scene-named file in a folder ends in: "grp" for "01-velvet_harbor-glass_hours-grp"
/// beside "02-velvet_harbor-sundial-grp". Only when two or more files are scene-named and all of
/// them end in the same field, which names no version: one file's last field is its title's.
#[must_use]
pub fn scene_group(files: &[&str]) -> Option<String> {
    let mut group: Option<String> = None;
    let mut count = 0;
    for file in files {
        let leaf = file.rsplit(['/', '\\']).next().unwrap_or(file);
        let Some(dot) =
            leaf.rfind('.').filter(|&d| d > 0 && AUDIO.contains(&leaf[d + 1..].to_ascii_lowercase().as_str()))
        else {
            continue;
        };
        let Some(parts) = scene_parts(&tidy_stem(&leaf[..dot])) else { continue };
        let last = parts.last().filter(|_| parts.len() >= 3)?.to_lowercase();
        if group.as_ref().is_some_and(|g| *g != last) {
            return None;
        }
        group = Some(last);
        count += 1;
    }
    group.filter(|g| count >= 2 && !is_version(g))
}

/// A file's name without its folder's scene group ([`scene_group`]): "01-velvet_harbor-glass_hours.flac".
#[must_use]
pub fn without_group(file_name: &str, group: &str) -> String {
    let Some(dot) = file_name.rfind('.') else { return file_name.to_owned() };
    let Some(dash) = file_name[..dot].rfind('-') else { return file_name.to_owned() };
    let field = file_name[dash + 1..dot].replace('_', " ");
    if field.trim().to_lowercase() == group && scene_parts(&tidy_stem(&file_name[..dot])).is_some_and(|p| p.len() >= 3)
    {
        format!("{}{}", &file_name[..dash], &file_name[dot..])
    } else {
        file_name.to_owned()
    }
}

/// The dash parts of a scene release's name after its number: "01-velvet_harbor-glass_hours-grp"
/// is "velvet harbor", "glass hours", "grp".
fn scene_parts(raw: &str) -> Option<Vec<String>> {
    if !raw.contains(' ')
        && let Some((number, rest)) = raw.split_once('-')
        && (1..=3).contains(&number.len())
        && number.chars().all(|c| c.is_ascii_digit())
        && !rest.is_empty()
        && !rest.starts_with('-')
    {
        // A spaced dash is the title's own: "ひかり_-_24-bit_remaster" is "ひかり - 24-bit remaster".
        let (fields, tail) = rest.split_once("_-_").unwrap_or((rest, ""));
        let mut parts: Vec<String> =
            fields.split('-').map(|p| p.replace('_', " ").trim().to_owned()).filter(|p| !p.is_empty()).collect();
        if let Some(last) = parts.last_mut()
            && !tail.is_empty()
        {
            last.push_str(" - ");
            last.push_str(tail.replace('_', " ").trim());
        }
        return Some(parts);
    }
    None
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
    if let Some(parts) = scene_parts(raw) {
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

// --- The loose match: main's, less its reviewed mistakes ------------------------------------
//
// Ownership is the exact key, or the same once tag brackets are out, or main's tolerant match (a
// title inside the other, so a tag nobody listed, "[E]" or "(Official Audio)", doesn't lose a
// song) less the false positives reviewed in fixtures/matching: a title inside a word ("Night"
// in "Nightmare"), and an extra word that names another song ("Again", "Pt. 2", "Live"). The
// web (track-name.ts) and iOS (LibraryCopy) do the same.

/// main's version words: a longer title with one of them is another recording.
const LOOSE_VERSION: &[&str] = &[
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
/// Words that make a longer title another song, reviewed as main's mistakes.
const DISTINCT: &[&str] =
    &["again", "pt", "part", "reprise", "interlude", "remix", "live", "acoustic", "demo", "instrumental"];
/// Words that make a bracket name another recording or song: it stays in a bare title.
const KEEPS: &[&str] = &[
    "mix",
    "edit",
    "version",
    "rework",
    "vip",
    "dub",
    "extended",
    "session",
    "sessions",
    "unplugged",
    "sped",
    "slowed",
    "orchestral",
    "karaoke",
    "cappella",
    "acapella",
    "stripped",
    "cover",
    "piano",
    "reverb",
    "nightcore",
    "intro",
    "outro",
    "recorded",
    "rerecorded",
    "8d",
    "take",
    "takes",
    "outtake",
    "alternate",
    "alt",
    "rehearsal",
    "skit",
];
/// Words that name another song, not another recording: the loose match and the keys see to them.
const SONG_WORDS: &[&str] = &["again", "pt", "part"];

/// The words that name another recording: every word of a bracket that isn't only a note, and
/// version words in a dash tail that isn't only tags. "Lanterns (MTV Unplugged)" has "mtv" and
/// "unplugged", "Lanterns - Live" has "live", `Lanterns [E]` and "Live (Official Audio)" have none. Two titles that differ in these are other recordings.
#[must_use]
pub fn recording_marks(title: &str, artists: &[&str]) -> Vec<String> {
    let mut marks: Vec<String> = Vec::new();
    // In a bracket every word counts; in a dash tail, which may be the title's own, version words.
    let mut add = |text: &str, every: bool| {
        for w in alnum_words(&text.to_lowercase()) {
            let w = w.as_str();
            if (every || ((DISTINCT.contains(&w) || KEEPS.contains(&w)) && !SONG_WORDS.contains(&w)))
                && !marks.iter().any(|m| m == w)
            {
                marks.push(w.to_owned());
            }
        }
    };
    let named: Vec<Vec<String>> =
        artists.iter().map(|a| alnum_words(&lower(a).replace('&', " and "))).filter(|w| !w.is_empty()).collect();
    let mut outside = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{']) {
        outside.push_str(&rest[..open]);
        let close = match rest.as_bytes()[open] {
            b'(' => ')',
            b'[' => ']',
            _ => '}',
        };
        let inside = &rest[open + 1..];
        let Some(end) = inside.find(close) else {
            outside.push_str(&rest[open..=open]);
            rest = inside;
            continue;
        };
        let inner = &inside[..end];
        // Nor is a bracket naming the artist or a number: "Glass Hours (Velvet Harbor)", "(01)".
        if !decoration(inner, &named) {
            add(inner, true);
        }
        outside.push(' ');
        rest = &inside[end + 1..];
    }
    outside.push_str(rest);
    // A leading artist isn't a tail: "Velvet Harbor - Live Wire" has none.
    let mut parts = dash_parts(&outside);
    // A dash the name starts with splits nothing off: "– Sped Up" is one part.
    if parts.first().is_some_and(String::is_empty) {
        parts.remove(0);
    }
    if parts.len() > 1 && artists.iter().any(|a| !a.is_empty() && song_key(a) == song_key(&parts[0])) {
        parts.remove(0);
    }
    for part in parts.iter().skip(1) {
        if !is_dash_label(part) {
            add(part, false);
        }
    }
    marks.sort();
    marks
}

/// main's notes in brackets.
fn is_main_note(inner: &str) -> bool {
    let start = inner.trim_start();
    let word = |w: &str| {
        start.strip_prefix(w).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    };
    start.starts_with("feat")
        || word("ft")
        || word("with")
        || word("prod")
        || ["remaster", "explicit", "clean", "bonus", "album version", "mono", "stereo"]
            .iter()
            .any(|n| inner.contains(n))
}

fn alnum_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| part_word(w).to_owned()).collect()
}

/// "Pt" is "part": "Tide, Pt. 2" is "Tide, Part 2".
fn part_word(word: &str) -> &str {
    if word.eq_ignore_ascii_case("pt") { "part" } else { word }
}

/// main's title key, as words: case, Latin accents, punctuation and bracketed notes don't count.
#[must_use]
pub fn loose_words(title: &str) -> Vec<String> {
    let lowered = lower(title).replace(['\'', '\u{2019}'], "");
    let mut kept = String::with_capacity(lowered.len());
    let mut rest = lowered.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        kept.push_str(&rest[..open]);
        let close = if rest.as_bytes()[open] == b'(' { ')' } else { ']' };
        let inside = &rest[open + 1..];
        let Some(end) = inside.find(close) else {
            kept.push_str(&rest[open..=open]);
            rest = inside;
            continue;
        };
        if !(is_main_note(&inside[..end]) && is_note(&inside[..end])) {
            kept.push(' ');
            kept.push_str(&inside[..end]);
            kept.push(' ');
        }
        rest = &inside[end + 1..];
    }
    kept.push_str(rest);
    alnum_words(&kept.replace('&', "and").replace("colour", "color"))
}

/// Whether two titles are the same song by main's tolerant rule, less its reviewed mistakes.
/// "Glass Hours" and `Glass Hours [E]` are; "Night" and "Nightmare", or "Glass Hours" and
/// "Glass Hours Again", aren't.
#[must_use]
pub fn loose_same(a: &str, b: &str) -> bool {
    loose_same_by(a, b, false, &[])
}

/// Letters before a number that make it part of the title: a version, a part, a number.
const SIGNIFICANT: &[&str] = &["v", "ver", "rev", "mk", "no", "act", "pt", "part", "vol", "op"];

/// A word that only numbers or files a song: "01", "Track01", "D1".
fn filing(word: &str) -> bool {
    let digits = word.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    // "Pt2", "V2", "Rev2", "No2", "Op27" are significant; "D1" is a disc, "D960" a work.
    let letters = &word[..word.len() - digits.len()];
    if VERSION_WORDS.contains(&letters)
        || SIGNIFICANT.contains(&letters)
        || NOT_CATALOGUE.iter().any(|v| v.len() > 1 && letters.contains(v))
        || WORK_NUMBERS.iter().any(|w| *w == letters && *w != "d")
        || (letters == "d" && digits.len() > 2)
    {
        return false;
    }
    (word.len() > 1 && word.starts_with('0') && word.chars().all(|c| c.is_ascii_digit()))
        || (digits.len() < word.len()
            && !digits.is_empty()
            && word.len() - digits.len() <= 5
            && digits.len() <= 3
            && digits.chars().all(|c| c.is_ascii_digit()))
}

/// A bracket group that only decorates a title: a note ([`is_note`]), the artist (also "with" them)
/// or a number ("(01)").
fn decoration(inner: &str, artists: &[Vec<String>]) -> bool {
    let words = alnum_words(&inner.to_lowercase());
    // "With" the album's artist only: "(with Velvet Harbor)".
    let with_artist = words.first().is_some_and(|w| w == "with") && artists.iter().any(|a| a[..] == words[1..]);
    is_note(inner) || artists.contains(&words) || with_artist || (!words.is_empty() && words.iter().all(|w| filing(w)))
}

/// A title's words once its decorations are out: brackets that only decorate, dash labels
/// ("- 2011 Remaster", "- Single") and a featured artist ("ft Bo Rix").
fn core_words(title: &str, artists: &[Vec<String>]) -> Vec<String> {
    let lowered = lower(title).replace(['\'', '\u{2019}'], "");
    let mut kept = String::with_capacity(lowered.len());
    let mut rest = lowered.as_str();
    while let Some(open) = rest.find(['(', '[', '{']) {
        kept.push_str(&rest[..open]);
        let close = match rest.as_bytes()[open] {
            b'(' => ')',
            b'[' => ']',
            _ => '}',
        };
        let inside = &rest[open + 1..];
        let Some(end) = inside.find(close) else {
            kept.push_str(&rest[open..=open]);
            rest = inside;
            continue;
        };
        kept.push(' ');
        if !decoration(&inside[..end], artists) {
            kept.push_str(&inside[..end]);
            kept.push(' ');
        }
        rest = &inside[end + 1..];
    }
    kept.push_str(rest);
    let mut parts = dash_parts(&kept);
    while parts.len() > 1 && parts.last().is_some_and(|p| is_dash_label(p)) {
        parts.pop();
    }
    let mut words = alnum_words(&parts.join(" ").replace('&', " and ").replace("colour", "color"));
    if let Some(cut) = words.iter().skip(1).position(|w| matches!(w.as_str(), "ft" | "feat" | "featuring"))
        && plain_credit(&words[cut + 1..].join(" "))
    {
        words.truncate(cut + 1);
    }
    // A trailing "2011 Remaster" without a dash or brackets.
    if let [.., year, last] = words.as_slice()
        && words.len() > 2
        && is_year(year)
        && matches!(last.as_str(), "remaster" | "remastered")
    {
        words.truncate(words.len() - 2);
    }
    words
}

/// Whether the longer title only decorates the shorter: every word it has beyond the shorter's
/// is a decoration. "Love Song" isn't "Love", "Paper Moon" isn't "Moon"; "Glass Hours (Official
/// Audio)" and "Track01 Glass Hours" are "Glass Hours". As for the exact match, one whole dash
/// segment before the title may be an artist: "Other Guy - Glass Hours". One after it is the
/// title's own ("Love - Song") unless it's the artist or tags, which [`core_words`] sees to.
fn only_decorated(long: &str, short: &str, artists: &[Vec<String>]) -> bool {
    let parts = dash_parts(long);
    let mut longs = vec![long.to_owned()];
    if parts.len() > 1 && !is_version(&parts[0]) {
        longs.push(parts[1..].join(" - "));
    }
    longs.iter().any(|l| decorates(l, short, artists))
}

fn decorates(long: &str, short: &str, artists: &[Vec<String>]) -> bool {
    let (lw, sw) = (core_words(long, artists), core_words(short, artists));
    let key = sw.concat();
    if key.is_empty() {
        return false;
    }
    (0..lw.len()).any(|i| {
        let mut joined = String::new();
        let mut end = i;
        while end < lw.len() && joined.len() < key.len() {
            joined.push_str(&lw[end]);
            end += 1;
        }
        // What's left either side: numbers, or the artist.
        let aside = |words: &[String]| {
            let words: Vec<String> = words.iter().filter(|w| !filing(w)).cloned().collect();
            words.is_empty() || artists.contains(&words)
        };
        joined == key && aside(&lw[..i]) && aside(&lw[end..])
    })
}

/// [`loose_same`]; with `longer_a`, only `a` may be the longer title. `artists`: names that
/// may sit beside the title.
fn loose_same_by(a: &str, b: &str, longer_a: bool, artists: &[&str]) -> bool {
    let artists: Vec<Vec<String>> =
        artists.iter().map(|a| alnum_words(&lower(a).replace('&', " and "))).filter(|w| !w.is_empty()).collect();
    let (wa, wb) = (loose_words(a), loose_words(b));
    let (ka, kb) = (wa.concat(), wb.concat());
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    if ka == kb {
        return true;
    }
    if longer_a && ka.len() < kb.len() {
        return false;
    }
    let (words, long, short) = if ka.len() >= kb.len() { (&wa, &ka, &kb) } else { (&wb, &kb, &ka) };
    let (long_title, short_title) = if ka.len() >= kb.len() { (a, b) } else { (b, a) };
    if !only_decorated(long_title, short_title, &artists) {
        return false;
    }
    // main's rule.
    if short.chars().count() < 4 || !long.contains(short.as_str()) {
        return false;
    }
    let left = long.replacen(short.as_str(), "", 1);
    if LOOSE_VERSION.iter().any(|v| left.contains(v)) {
        return false;
    }
    // Less its mistakes: the shorter title must be whole words of the longer, and what's left
    // must not name another song.
    let mut starts = Vec::with_capacity(words.len());
    let mut at = 0;
    for w in words {
        starts.push(at);
        at += w.len();
    }
    let edge = |i: usize| i == at || starts.contains(&i);
    long.char_indices().map(|(i, _)| i).filter(|&i| long[i..].starts_with(short.as_str())).any(|i| {
        let end = i + short.len();
        edge(i)
            && edge(end)
            && !words
                .iter()
                .zip(&starts)
                .filter(|&(_, &s)| s < i || s >= end)
                .any(|(w, _)| DISTINCT.contains(&w.as_str()))
    })
}

/// A title with every bracket ("()", "[]", "{}") that's only a note (`is_note`) taken out:
/// `Glass Hours {Explicit}` and `Glass Hours [E]` are both "Glass Hours". "(Live)", "(Reimagined)",
/// "(Part II)" and "(2)" stay.
#[must_use]
pub fn bare_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{']) {
        out.push_str(&rest[..open]);
        let close = match rest.as_bytes()[open] {
            b'(' => ')',
            b'[' => ']',
            _ => '}',
        };
        let inside = &rest[open + 1..];
        let Some(end) = inside.find(close) else {
            out.push_str(&rest[open..=open]);
            rest = inside;
            continue;
        };
        if is_note(&inside[..end]) {
            out.push(' ');
        } else {
            out.push_str(&rest[open..=open + 1 + end]);
        }
        rest = &inside[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The spellings of a title the loose match tries: as it is, without a leading artist
/// (`artists`) or trailing labels ("- 2011 Remaster", "- Single"), and either one bare.
fn loose_forms(title: &str, artists: &[&str]) -> Vec<String> {
    let mut parts = dash_parts(title);
    if parts.len() > 1 && artists.iter().any(|a| !a.is_empty() && song_key(a) == song_key(&parts[0])) {
        parts.remove(0);
    }
    while parts.len() > 1 && parts.last().is_some_and(|p| is_dash_label(p)) {
        parts.pop();
    }
    let mut core = parts.join(" - ");
    // A trailing "2011 Remaster" without a dash or brackets.
    let words: Vec<&str> = core.split_whitespace().collect();
    if let [.., year, last] = words.as_slice()
        && words.len() > 2
        && is_year(year)
        && matches!(last.to_lowercase().as_str(), "remaster" | "remastered")
    {
        core = words[..words.len() - 2].join(" ");
    }
    let mut forms = vec![title.to_owned()];
    for form in [core.clone(), bare_title(title), bare_title(&core)] {
        if !forms.contains(&form) {
            forms.push(form);
        }
    }
    forms
}

/// main's reading of a file name (the web's frozen `parseTrackName`): what the loose match
/// compares.
#[must_use]
pub fn loose_title(file_name: &str) -> String {
    let leaf = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let Some(dot) = leaf.rfind('.').filter(|&d| d > 0) else { return leaf.to_owned() };
    if !AUDIO.contains(&leaf[dot + 1..].to_ascii_lowercase().as_str()) {
        return leaf.to_owned();
    }
    let raw = leaf[..dot].trim();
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
    let parts: Vec<String> =
        stem.split_whitespace().collect::<Vec<_>>().split(|w| *w == "-").map(|run| run.join(" ")).collect();
    let number = |p: &str| (1..=3).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit());
    if let Some(i) = parts.iter().position(|p| number(p))
        && i + 1 < parts.len()
    {
        return parts[i + 1..].join(" - ");
    }
    if let Some(title) = after_position(stem) {
        return title.trim_start_matches(|c: char| c == '-' || c == '.' || c.is_whitespace()).to_owned();
    }
    parts.last().cloned().unwrap_or_else(|| stem.to_owned())
}

/// How a title is a library song: 1 by the exact key, 2 the same once tag brackets are out
/// (`{Explicit}` is `[E]`), 3 by main's tolerant match less its reviewed mistakes, 0 not.
/// `tiers` limits which are tried; `artists`: the album's artist, who can lead a tag-less title.
#[must_use]
pub fn song_match(title: &str, library: &str, artists: &[&str], tiers: &[u8]) -> u8 {
    let key = song_key(title);
    if tiers.contains(&1) && !key.is_empty() && key == library_key(library, artists) {
        return 1;
    }
    // Past the exact key, two titles that name other recordings never match: `Lanterns [E]`
    // isn't "Lanterns (Sped Up)".
    if recording_marks(title, artists) != recording_marks(library, artists) {
        return 0;
    }
    let bare = song_key(&bare_title(title));
    if tiers.contains(&2) && !bare.is_empty() && bare == library_key(&bare_title(library), artists) {
        return 2;
    }
    if !tiers.contains(&3) {
        return 0;
    }
    // main's own match on the titles as they are; on their tidier forms, only the title read
    // from the file may have extra words (an artist, a tag), never the library's.
    if loose_same_by(title, library, false, artists) {
        return 3;
    }
    let mine = loose_forms(title, artists);
    let owns = loose_forms(library, artists).iter().any(|l| mine.iter().any(|f| loose_same_by(f, l, true, artists)));
    if owns { 3 } else { 0 }
}

/// All three tiers of [`song_match`].
pub const ALL_TIERS: &[u8] = &[1, 2, 3];

/// The readings of a file name the match tries: this reading's guesses ([`file_titles`]), held
/// to the exact and bare keys, and main's reading ([`loose_title`]) with the whole name, for
/// main's tolerant match. The guesses are pieces of the name, too loose for a tolerant match.
#[must_use]
pub fn file_readings(file_name: &str, context: &[&str]) -> (Vec<String>, Vec<String>) {
    let leaf = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    // A file that isn't audio is only its name: "Glass Hours.jpg" is no song.
    let Some(dot) = leaf.rfind('.').filter(|&d| d > 0 && AUDIO.contains(&leaf[d + 1..].to_ascii_lowercase().as_str()))
    else {
        return (vec![leaf.to_owned()], Vec::new());
    };
    // The whole name, less the album and artist it starts with: "Velvet Harbor - Glass Hours - 01
    // - Sundial" isn't the song "Glass Hours".
    let mut parts = dash_parts(leaf[..dot].replace('_', " ").trim());
    while parts.len() > 1 && context.iter().any(|c| !c.is_empty() && song_key(c) == song_key(&parts[0])) {
        parts.remove(0);
    }
    let stem = parts.join(" - ");
    let mut loose = vec![loose_title(file_name)];
    if !loose.contains(&stem) {
        loose.push(stem);
    }
    (file_titles(file_name, context), loose)
}

/// How a file is a library song, as [`song_match`]: the best of its readings. `context`: the
/// album's artist, then its title.
#[must_use]
pub fn file_match(file_name: &str, library: &str, context: &[&str]) -> u8 {
    let (titles, loose) = file_readings(file_name, context);
    let artists = &context[..context.len().min(1)];
    let best = titles.iter().map(|t| song_match(t, library, artists, &[1, 2])).filter(|&t| t > 0).min();
    best.unwrap_or_else(|| if loose.iter().any(|t| song_match(t, library, artists, &[3]) == 3) { 3 } else { 0 })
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

    /// The eleventh review: more tags, single quotes, and "Pt." as "Part".
    #[test]
    fn duets_quotes_and_parts() {
        let c = ["Velvet Harbor", "Glass Hours"];
        let owns = |file: &str, library: &str| file_match(file, library, &c) > 0;
        for tag in [
            "(Music Video)",
            "(With Lyrics)",
            "(From 'Paper Ships')",
            "(From \u{2018}Paper Ships\u{2019})",
            "(Expanded Edition)",
        ] {
            assert!(owns(&format!("01 Sundial {tag}.flac"), "Sundial"), "{tag}");
            assert!(owns("01 Sundial.flac", &format!("Sundial {tag}")), "{tag}");
        }
        for version in ["(Single Version)", "(Original Version)", "(From the Tour)"] {
            assert!(!owns(&format!("01 Sundial {version}.flac"), "Sundial"), "{version}");
        }
        assert!(owns("01 Tide, Pt. 2.flac", "Tide, Part 2"));
        assert!(owns("01 Tide, Part 2.flac", "Tide, Pt. 2"));
        assert!(!owns("01 Tide, Pt. 2.flac", "Tide, Part 1"));
        assert!(!owns("01 Tide.flac", "Tide, Part 2"));
    }

    /// The tenth review: who a credit names, where a title is from, work numbers, significant
    /// numbers, and tags after a dash.
    #[test]
    fn credits_sources_and_numbers_name_recordings() {
        let c = ["Velvet Harbor", "Glass Hours"];
        let owns = |file: &str, library: &str| file_match(file, library, &c) > 0;
        // "With" is a credit like "feat.": a duet is the song (the eleventh review).
        for duet in ["(with Bo Rix)", "(with Bo Rix & Mira Okonkwo)", "[with Bo Rix]", "(feat. Bo Rix)"] {
            assert!(owns(&format!("01 Sundial {duet}.flac"), "Sundial"), "{duet}");
            assert!(owns("01 Sundial.flac", &format!("Sundial {duet}")), "{duet}");
            assert!(owns(&format!("01 Sundial {duet}.flac"), "Sundial (with Bo Rix)"), "{duet}");
        }
        assert!(owns("01 Sundial.flac", "Sundial (with Velvet Harbor)"));
        assert!(owns("01 Sundial (with Velvet Harbor).flac", "Sundial"));
        for group in
            ["the Kestrel Trio", "Moss Quartet", "Harbor Orchestra", "Elm Philharmonic", "the Choir", "Brass Band"]
        {
            assert!(!owns(&format!("01 Sundial (feat. {group}).flac"), "Sundial"), "{group}");
            assert!(!owns(&format!("01 Sundial (with {group}).flac"), "Sundial"), "{group}");
        }
        assert!(owns("01 Sundial (feat. Bo Rix).flac", "Sundial"));
        // A source names a release kind or a quoted title; a venue or a tour is another recording.
        for source in [
            "From the Film",
            "From the Motion Picture Soundtrack",
            "From \u{201c}Paper Ships\u{201d}",
            "Taken from the Album",
        ] {
            assert!(owns(&format!("01 Sundial ({source}).flac"), "Sundial"), "{source}");
            assert!(owns(&format!("01 Sundial - {source}.flac"), "Sundial"), "{source}");
        }
        for venue in ["From the Concert", "From the Tour", "From Elm Hall", "From the Session", "From Live at Elm Hall"]
        {
            assert!(!owns(&format!("01 Sundial ({venue}).flac"), "Sundial"), "{venue}");
            assert!(!owns(&format!("01 Sundial - {venue}.flac"), "Sundial"), "{venue}");
        }
        // Catalogue numbers never hide a version; classical work numbers are the work.
        for code in ["RMX-1234", "MIX01", "EDIT2", "DEMO3", "LIVE77", "V2", "VER-2", "REV3", "TAKE4", "DUB1"] {
            assert!(!is_catalogue(code), "{code}");
            assert!(!owns(&format!("01 Sundial [{code}].flac"), "Sundial"), "{code}");
        }
        assert!(is_catalogue("ABC-1234"));
        for work in
            ["BWV 1007", "Op. 27", "K. 545", "KV 331", "Hob. XVI", "D. 960", "RV 269", "HWV 56", "S. 244", "WoO 59"]
        {
            assert!(!owns(&format!("01 Sundial ({work}).flac"), "Sundial"), "{work}");
        }
        // Numbers that name a version or a part stay; a disc number doesn't.
        for token in ["V2", "Ver2", "Rev2", "Mk2", "No2", "Act2", "Pt2", "Part2", "Rmx2"] {
            assert!(!owns(&format!("01 Sundial {token}.flac"), "Sundial"), "{token}");
            assert!(!owns(&format!("01 Sundial ({token}).flac"), "Sundial"), "{token}");
        }
        assert!(owns("01 Sundial (CD1).flac", "Sundial"));
        // The tags a bracket drops drop after a dash too, and so does a bare year's remaster.
        for tags in [
            " - Remastered Edition",
            " - Official Music Video",
            " - Remasterizado",
            " 2011 Remastered",
            " (Produced by Bo Rix)",
        ] {
            assert!(owns(&format!("01 Sundial{tags}.flac"), "Sundial"), "{tags}");
        }
        assert!(owns("01-velvet_harbor-ひかり_-_24-bit_remaster.mp3", "ひかり (2011)"));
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
                    (file_match(&c.file, &c.library, &context) > 0) != c.owned
                }
            })
            .map(|c| format!("{}: {:?} against {:?}", c.id, c.file, c.library))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// The oracle (fixtures/matching/oracle.json): titles crossed with every decoration, as the
    /// web and iOS read it too.
    #[test]
    fn the_oracle_holds() {
        #[derive(serde::Deserialize)]
        struct Oracle {
            artist: String,
            album: String,
            pairs: Vec<(String, String, u8, u8, String)>,
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/matching/oracle.json");
        let oracle: Oracle = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(oracle.pairs.len() > 10_000);
        let wrong: Vec<String> = oracle
            .pairs
            .iter()
            .filter(|(file, library, owned, ..)| {
                (file_match(file, library, &[&oracle.artist, &oracle.album]) > 0) != (*owned == 1)
            })
            .map(|(file, library, owned, ..)| format!("{file:?} against {library:?}: {owned}"))
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(4000)].join("\n"));
    }

    #[test]
    fn a_short_title_is_not_a_longer_one() {
        for (a, b) in
            [("Love", "Love Song"), ("Harbor Rain", "Rain"), ("Moon", "Paper Moon"), ("Flares", "Northern Flares")]
        {
            assert_eq!(song_match(a, b, &["Velvet Harbor"], ALL_TIERS), 0, "{a:?} against {b:?}");
            assert_eq!(song_match(b, a, &["Velvet Harbor"], ALL_TIERS), 0, "{b:?} against {a:?}");
        }
        assert_eq!(file_match("01 Rain.flac", "Harbor Rain", &["Velvet Harbor", "Glass Hours"]), 0);
        assert_eq!(file_match("01 Harbor Rain.flac", "Rain", &["Velvet Harbor", "Glass Hours"]), 0);
        // Decorations only: still the song.
        for file in
            ["Track01 Rain.flac", "01 Rain (Official Audio).flac", "01 Rain [CAT-0123].flac", "01 Rain ft Bo Rix.flac"]
        {
            assert!(file_match(file, "Rain", &["Velvet Harbor", "Glass Hours"]) > 0, "{file:?}");
        }
    }

    #[test]
    fn a_tail_after_the_title_is_its_own() {
        let ctx = ["Velvet Harbor", "Glass Hours"];
        for file in ["07 Glass Hours - Part 2.flac", "06 Glass Hours_ Part 2.flac", "07 Glass Hours - II.flac"] {
            assert!(!file_titles(file, &ctx).contains(&"Glass Hours".to_owned()), "{file:?}");
        }
        assert!(!file_titles("01 Love - Song.flac", &ctx).contains(&"Love".to_owned()));
        for tail in ["pt2", "intro", "ii", "2", "again", "8d"] {
            let file = format!("01-velvet_harbor-glass_hours-{tail}.flac");
            assert_eq!(file_match(&file, "Glass Hours", &["Velvet Harbor", "Sundial"]), 0, "{file:?}");
        }
        assert_eq!(song_match("Intro (Skit)", "Intro", &[], ALL_TIERS), 0);
        for tag in [" (Alternate Take)", " (Early Take)", " (Rehearsal)", " (Skit)", " (Demo)"] {
            assert_eq!(song_match(&format!("Glass Hours{tag}"), "Glass Hours", &[], ALL_TIERS), 0, "{tag:?}");
        }
    }

    #[test]
    fn a_scene_group_is_every_file_s_last_field() {
        let folder = ["01-velvet_harbor-glass_hours-grp.flac", "02-velvet_harbor-sundial-grp.flac"];
        assert_eq!(scene_group(&folder).as_deref(), Some("grp"));
        assert_eq!(without_group(folder[0], "grp"), "01-velvet_harbor-glass_hours.flac");
        assert_eq!(scene_group(&folder[..1]), None, "one file's last field is its title's");
        assert_eq!(scene_group(&["01-velvet_harbor-glass_hours-pt2.flac", "02-velvet_harbor-sundial-grp.flac"]), None);
        assert_eq!(
            scene_group(&["01-velvet_harbor-glass_hours-live.flac", "02-velvet_harbor-sundial-live.flac"]),
            None
        );
        for tail in ["pt2", "intro", "ii", "2", "again", "8d"] {
            let file = format!("01-velvet_harbor-glass_hours-{tail}.flac");
            assert_eq!(file_match(&file, "Glass Hours", &["Velvet Harbor", "Sundial"]), 0, "{file:?}");
        }
        assert_eq!(file_match("01-velvet_harbor-love-song.flac", "Love", &["Velvet Harbor", "Sundial"]), 0);
        assert_eq!(song_match("Intro (Skit)", "Intro", &[], ALL_TIERS), 0);
        for tag in [" (Alternate Take)", " (Early Take)", " (Rehearsal)", " (Skit)", " (Demo)"] {
            assert_eq!(song_match(&format!("Glass Hours{tag}"), "Glass Hours", &[], ALL_TIERS), 0, "{tag:?}");
        }
    }

    #[test]
    fn only_known_tags_drop_out() {
        for word in [
            "Reimagined",
            "Redux",
            "Medley",
            "Freestyle",
            "Commentary",
            "Interview",
            "Track by Track",
            "Chopped and Screwed",
            "En Español",
            "In Concert",
            "Unreleased",
            "Duet",
            "Snippet",
            "Monologue",
            "Stereophonic",
            "Mono Single Version",
            "Bonus Version",
            "Brameltok",
        ] {
            for title in [format!("Glass Hours ({word})"), format!("Glass Hours [{word}] [E]")] {
                assert_eq!(song_match(&title, "Glass Hours", &[], ALL_TIERS), 0, "{title:?}");
                assert_eq!(song_match("Glass Hours", &title, &[], ALL_TIERS), 0, "{title:?}");
            }
        }
        for tag in ["(Original Mix)", "(Remastered 2011 Version)", "[E]", "(Official Audio)", "(Album Version)"] {
            assert!(song_match(&format!("Glass Hours {tag}"), "Glass Hours", &[], ALL_TIERS) > 0, "{tag:?}");
        }
    }

    #[test]
    fn a_version_with_a_year_or_an_ensemble_is_another_recording() {
        for tag in [
            " (Live 1977)",
            " (Live, 2011)",
            " (Remix 2011)",
            " (Demo 1975)",
            " (Edit 2019)",
            " (Take 12)",
            " [Dub 2000]",
            " (Live [2011])",
            " (with Orchestra)",
            " (with the Harbor Symphony)",
            " (Original Version)",
            " - From Live at the Hall",
            " (From Live at the Hall)",
        ] {
            let title = format!("Glass Hours{tag}");
            assert_eq!(song_match(&title, "Glass Hours", &[], ALL_TIERS), 0, "{title:?}");
            assert_eq!(song_match("Glass Hours", &title, &[], ALL_TIERS), 0, "{title:?}");
            let file = format!("01 {title}.flac");
            assert_eq!(file_match(&file, "Glass Hours", &["Velvet Harbor", "Sundial"]), 0, "{file:?}");
        }
        for tag in [
            " (Official Music Video)",
            " (Official 4K Video)",
            " (Official HD Video)",
            " (Official Lyric Video)",
            " (LP Version)",
            " (Remastered Edition)",
            " (Remastered In 2011)",
            " (Dirty)",
            " (Remasterizado)",
            " (Remasterisé)",
            " (Remastert)",
            " (Rimasterizzato)",
            " [ABC-1234]",
            " [SRCS1234]",
        ] {
            let title = format!("Glass Hours{tag}");
            assert!(song_match(&title, "Glass Hours", &[], ALL_TIERS) > 0, "{title:?}");
            assert!(song_match("Glass Hours", &title, &[], ALL_TIERS) > 0, "{title:?}");
            let file = format!("01 {title}.flac");
            assert!(file_match(&file, "Glass Hours", &["Velvet Harbor", "Sundial"]) > 0, "{file:?}");
        }
        assert!(
            is_catalogue("ABC-1234")
                && is_catalogue("srcs1234")
                && !is_catalogue("live 1977")
                && !is_catalogue("take12")
        );
    }

    #[test]
    fn a_note_word_hides_no_version() {
        for tag in [
            " (Clean Harbor Remix)",
            " (Live - Remastered 2011)",
            " (Mono Remix)",
            " (Explicit Remix)",
            " (Re-Recorded)",
            " (Intro)",
            " (8D Audio)",
            " II",
        ] {
            let title = format!("Glass Hours{tag}");
            assert_eq!(song_match(&title, "Glass Hours", &[], ALL_TIERS), 0, "{title:?}");
            assert_eq!(song_match("Glass Hours", &title, &[], ALL_TIERS), 0, "{title:?}");
        }
        assert_eq!(song_match("Glass Hours (Remastered 2011)", "Glass Hours", &[], ALL_TIERS), 1);
        assert_eq!(song_match("Glass Hours (Album Version)", "Glass Hours", &[], ALL_TIERS), 1);
    }

    #[test]
    fn other_recordings_never_match_through_a_tag() {
        let artists = ["Velvet Harbor"];
        for recording in
            ["(MTV Unplugged)", "(Sped Up)", "(Session)", "(Orchestral)", "(Live)", "- Live", "(Slowed + Reverb)"]
        {
            let other = format!("Lanterns {recording}");
            assert_eq!(song_match("Lanterns [E]", &other, &artists, ALL_TIERS), 0, "{other}");
            assert_eq!(song_match(&other, "Lanterns [E]", &artists, ALL_TIERS), 0, "{other}");
            assert!(song_match(&other, &format!("{other} [E]"), &artists, ALL_TIERS) > 0, "{other}");
        }
        assert_eq!(song_match("Lanterns (Live)", "Live (Official Audio)", &artists, ALL_TIERS), 0);
        assert_eq!(song_match("Live Wire [E]", "Velvet Harbor - Live Wire", &artists, ALL_TIERS), 1);
        assert_eq!(recording_marks("\u{2013} Sped Up", &[]), Vec::<String>::new());
        assert_eq!(
            recording_marks("Lanterns (Bo Rix Remix) - Live [E] - 2011 Remaster", &[]),
            ["bo", "live", "remix", "rix"]
        );
        assert_eq!(recording_marks("Lanterns (Album Version) (Part II) {x", &[]), ["ii", "part"]);
        assert_eq!(recording_marks("Velvet Harbor - Live Wire", &artists), Vec::<String>::new());
        assert!(!loose_same_by("Flares", "Northern Flares", true, &[]));
        assert!(!loose_same_by("Northern Flares", "Flares", true, &[]), "a plain extra word is another song");
        assert!(loose_same_by("Velvet Harbor Flares", "Flares", true, &["Velvet Harbor"]), "the artist isn't");
        assert_eq!(
            file_match(
                "Velvet Harbor - Glass Hours - 01 - Sundial.flac",
                "Glass Hours",
                &["Velvet Harbor", "Glass Hours"]
            ),
            0
        );
    }

    #[test]
    fn the_loose_match_and_its_mistakes() {
        assert!(loose_same("Glass Hours", "Glass Hours [E]"));
        assert!(loose_same("Glass Hours {Explicit}", "Glass Hours"));
        assert!(loose_same("Don't Fold Now [E]", "Dont Fold Now"));
        assert!(!loose_same("Northern Flares", "Flares"), "a plain extra word is another song");
        for (long, short) in [
            ("Love Song", "Love"),
            ("Harbor Rain", "Rain"),
            ("Paper Moon", "Moon"),
            ("Glass Hours II", "Glass Hours"),
            ("Glass Hours Pt2", "Glass Hours"),
        ] {
            assert!(!loose_same(long, short) && !loose_same(short, long), "{long:?}");
        }
        for long in [
            "Glass Hours (Official Audio)",
            "Track01 Glass Hours",
            "D1-01 Glass Hours",
            "Glass Hours [CAT-0123]",
            "Glass Hours (Mastered for iTunes)",
            "Glass Hours ft Bo Rix",
            "Glass Hours - Single",
            "Glass Hours {Explicit}",
            "Glass Hours (Deluxe)",
        ] {
            assert!(loose_same(long, "Glass Hours"), "{long:?}");
        }
        assert!(!loose_same("Nightmare", "Night"), "inside a word");
        assert!(!loose_same("Glass Hours Again", "Glass Hours"));
        assert!(!loose_same("Glass Hours Pt 2", "Glass Hours"));
        assert!(!loose_same("Glass Hours (Bo Rix Mix)", "Glass Hours"), "main's version words");
        assert!(!loose_same("Sun [E]", "Sun"), "four letters at least");
        assert!(!loose_same("", "Sun"));
        assert!(loose_same("Glass Hours", "glass hours"));
        assert!(!loose_same("Glass Glass Hours", "Glass Hours"), "an extra word, even the title's own");
        assert!(!loose_same("Glassy Hours Glass Hoursx", "Glass Hours"));
        assert_eq!(loose_words("Don't (feat. Bo) [Live] & Colour"), ["dont", "live", "and", "color"]);
        assert_eq!(
            bare_title("Glass Hours {Explicit} (Live) [2] (II) (Official Audio) (Bo Mix"),
            "Glass Hours   (Live) [2] (II)   (Bo Mix"
        );
        assert_eq!(bare_title("A (Pt. 2) [x"), "A (Pt. 2) [x");
        assert_eq!(loose_title("Track01 Glass Hours.flac"), "Track01 Glass Hours");
        assert_eq!(loose_title("01 - Velvet Harbor - Glass Hours.flac"), "Velvet Harbor - Glass Hours");
        assert_eq!(loose_title("01-velvet_harbor-glass_hours-grp.flac"), "glass hours - grp");
        assert_eq!(loose_title("A1 Glass Hours.flac"), "Glass Hours");
        assert_eq!(loose_title("1-01 Glass Hours.flac"), "Glass Hours");
        assert_eq!(loose_title("Velvet Harbor - Glass Hours.flac"), "Glass Hours");
        assert_eq!(loose_title("cover.jpg"), "cover.jpg");
        assert_eq!(song_match("Glass Hours", "Glass Hours", &[], ALL_TIERS), 1);
        assert_eq!(song_match("Glass Hours {E}", "Glass Hours [Explicit]", &[], ALL_TIERS), 2);
        assert_eq!(song_match("Glass Hours (Official Audio)", "Glass Hours", &[], &[1]), 1, "a tag, by the allowlist");
        assert_eq!(song_match("Track01 Glass Hours", "Glass Hours", &[], ALL_TIERS), 3);
        assert_eq!(song_match("Track01 Glass Hours", "Glass Hours", &[], &[1, 2]), 0);
        assert_eq!(file_match("01 - Glass Hours [E].flac", "Glass Hours", &["Velvet Harbor", "Glass Hours"]), 1);
        assert_eq!(
            file_match("01 Glass Hours (Demo) - Velvet Harbor.flac", "Velvet Harbor - Glass Hours", &["Velvet Harbor"]),
            0
        );
        assert_eq!(song_key("И\u{306}од"), song_key("Йод"));
        assert_ne!(song_key("Йод"), song_key("Иод"));
        assert_eq!(song_key("Α\u{301}νεμος"), song_key("Άνεμος"));
    }

    #[test]
    fn tags_that_say_how_a_file_was_made() {
        for tag in [
            "24-96",
            "24bit-96kHz",
            "24bit",
            "24 Bit",
            "16-44.1",
            "24-192 FLAC",
            "FLAC",
            "MP3 320",
            "320kbps",
            "320 kbps",
            "HQ",
            "Hi-Res",
            "hi res",
            "Lossless",
            "WEB",
            "2011",
            "96kHz",
            "flac 24-96",
            "v0",
        ] {
            assert!(is_quality(tag), "{tag:?}");
        }
        for not in
            ["", "Live", "01", "2", "Pt. 2", "24", "Glass Hours", "1999 Lanterns", "4-5", "24 bit remaster", "12345"]
        {
            assert!(!is_quality(not), "{not:?}");
        }
        assert_eq!(runs("24bit-96.0khz!x"), ["24", "bit", "96.0", "khz", "x"]);
        assert_eq!(runs("44."), ["44"]);
        assert_eq!(runs("24.bit"), ["24", "bit"], "a dot then letters isn't a decimal");
        assert!(is_quality("[24.Bit]"));
        assert_eq!(runs("44.1khz"), ["44.1", "khz"]);
        assert!(is_dash_label("2011 Remaster [24-96]"));
        assert!(is_dash_label("[FLAC]"));
        assert!(is_dash_label("24 Bit Remaster"));
        assert!(is_dash_label("24-Bit Remaster"));
        assert!(is_dash_label("24bit Remastered 2011"));
        assert!(!is_dash_label("(Live)"));
        assert!(!is_dash_label("Live [FLAC]"));
        assert!(!is_dash_label("ab Remaster"));
        assert_eq!(tidy_stem("01 Velvet Harbor_Glass Hours"), "01 Velvet Harbor - Glass Hours");
        assert_eq!(tidy_stem("01_Glass_Hours"), "01_Glass_Hours");
        assert_eq!(tidy_stem("01\u{2013}Glass Hours"), "01 - Glass Hours");
        assert_eq!(tidy_stem("01 \u{2014} Glass Hours"), "01 - Glass Hours");
        assert_eq!(library_key("Velvet Harbor - Glass Hours", &["Velvet Harbor"]), "glasshours");
        assert_eq!(library_key("Velvet Harbor - 2011 Remaster", &["Velvet Harbor"]), "velvetharbor");
        assert_eq!(library_key("Velvet Harbor - Glass Hours", &["Quiet Orbit"]), "velvetharborglasshours");
        assert_eq!(song_key("Glass Hours (Remastered) [24-96]"), "glasshours");
        assert_eq!(song_key("Glass Hours (Live) [FLAC]"), "glasshourslive");
    }

    #[test]
    fn guesses_from_a_file_name() {
        let ctx = ["Velvet Harbor", "Glass Hours"];
        assert_eq!(
            file_titles("01 - Other Guy - Song Title.flac", &ctx),
            ["Other Guy - Song Title", "01 - Other Guy - Song Title", "Song Title"]
        );
        // A tail after the title is its own unless it's the artist, a featured artist or tags.
        for file in ["07 Glass Hours - Part 2.flac", "06 Glass Hours_ Part 2.flac", "07 Glass Hours - II.flac"] {
            assert!(!file_titles(file, &ctx).contains(&"Glass Hours".to_owned()), "{file:?}");
        }
        for file in
            ["07 Sundial - Velvet Harbor.flac", "07 Sundial - feat. Bo Rix.flac", "07 Sundial - Official Audio.flac"]
        {
            assert!(file_titles(file, &ctx).contains(&"Sundial".to_owned()), "{file:?}");
        }
        assert!(!file_titles("01 Love - Song.flac", &ctx).contains(&"Love".to_owned()));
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
        for note in [
            "feat. bo",
            "featuring bo",
            "ft. bo",
            "ft",
            "with bo",
            " with bo",
            "prod. bo",
            "produced by bo",
            "2011 remaster",
        ] {
            assert!(is_note(note), "{note:?}");
        }
        for words in [
            "ftw",
            "with_bo",
            "withering",
            "producer",
            "live",
            "bo rix remix",
            "",
            "featherless",
            "with the bo rix trio",
        ] {
            assert!(!is_note(words), "{words:?}");
        }
        for words in ["monologue", "stereophonic", "mono single version", "bonus version", "reimagined"] {
            assert!(!is_note(words), "{words:?}");
        }
        for tag in ["original mix", "remastered 2011 version", "mastered for itunes", "official audio", "e", "cat-0123"]
        {
            assert!(is_note(tag), "{tag:?}");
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
        // The same tags as in brackets.
        for label in
            ["Bonus", "Album", "Digital", "Remastered 2011 Version", "Remastered Edition", "Official Music Video"]
        {
            assert!(is_dash_label(label), "{label:?}");
        }
        let not = [
            "Album Mix",
            "Track Bonus",
            "Remaster Mix",
            "Mono Live",
            "Live",
            "",
            "Remaster 201",
            "Remaster 20111",
            "Remaster 20a1",
            "201 Remaster",
            "Bonus Version",
            "Album Track",
            "Version Remaster",
        ];
        for words in not {
            assert!(!is_dash_label(words), "{words:?}");
        }
        assert!(is_dash_label("2011"), "a year alone is a tag");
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
        assert_eq!(song_key("Glass Hours - Bonus"), "glasshours", "the same tags as in brackets");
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
