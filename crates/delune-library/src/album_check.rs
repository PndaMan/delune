//! Whether a set of files is a whole album, with nothing missing, wrong or mixed.
//!
//! Album hunts use [`assess`] to choose between Soulseek folders before downloading
//! anything, from file names and the durations peers report. Review uses
//! [`album_faults`] on the downloaded files, from their tags. Both compare against
//! the release's tracklist (from Deezer), so "complete" means "has every track of
//! this release", not "has about as many files as the other results".
//!
//! Everything here is pure, so the rules are tested without a network or a disk.

use std::path::Path;

use delune_core::Quality;

use crate::merge::{file_title, same_song, title_key};

/// One track of the release being looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedTrack {
    /// From 1. Releases on one disc use 1 throughout.
    pub disc: u32,
    /// Position on its disc, from 1.
    pub position: u32,
    pub title: String,
    pub duration_secs: Option<u32>,
}

/// One audio file on offer: in a peer's folder, or downloaded and tagged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedTrack {
    /// The song title: from tags when there are any, otherwise from the file name.
    pub title: String,
    /// The track number, when the tags or file name give one.
    pub number: Option<u32>,
    pub disc: Option<u32>,
    pub duration_secs: Option<u32>,
    pub quality: Option<Quality>,
}

impl OfferedTrack {
    /// What a shared file's name and reported details say about it. "103 - Time.flac"
    /// on a two-disc release is disc 1, track 3; "Track04.flac" is track 4.
    #[must_use]
    pub fn from_file_name(name: &str, duration_secs: Option<u32>, quality: Option<Quality>) -> Self {
        let (number, _) = crate::import::parse_file_name(Path::new(name));
        let title = file_title(name);
        // "Track01.flac", "Track 07.flac": the number is all the name says.
        let number = number.or_else(|| {
            let lower = title.to_lowercase();
            let digits = lower.strip_prefix("track")?.trim_start_matches([' ', '_', '-']);
            (digits.len() <= 3 && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
                .then(|| digits.parse().ok())
                .flatten()
        });
        Self { title, number, disc: None, duration_secs, quality }
    }
}

/// How well some files cover a release.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Assessment {
    /// Tracks of the release found among the files.
    pub matched: usize,
    /// Tracks of the release.
    pub expected: usize,
    /// Titles of the release's tracks that no file is.
    pub missing: Vec<String>,
    /// Audio files that aren't any track of the release (bonus tracks, another edition).
    pub extras: usize,
    /// Titles of matched tracks whose length is clearly not the release's: another
    /// version, or a cut-off file.
    pub wrong_length: Vec<String>,
    /// Every audio file is the same quality ([`same_quality`]).
    pub uniform: bool,
}

impl Assessment {
    /// Every track, the right lengths, one quality. Extras are allowed.
    #[must_use]
    pub fn complete(&self) -> bool {
        self.expected > 0 && self.missing.is_empty() && self.wrong_length.is_empty() && self.uniform
    }

    /// Complete, with nothing else besides.
    #[must_use]
    pub fn exact(&self) -> bool {
        self.complete() && self.extras == 0
    }

    /// How close an incomplete copy comes, for ordering options someone picks from:
    /// more tracks, then fewer wrong lengths, then uniform quality, then fewer extras.
    #[must_use]
    pub fn closeness(&self) -> (usize, std::cmp::Reverse<usize>, bool, std::cmp::Reverse<usize>) {
        let good = self.matched.saturating_sub(self.wrong_length.len());
        (good, std::cmp::Reverse(self.wrong_length.len()), self.uniform, std::cmp::Reverse(self.extras))
    }

    /// What's wrong, in plain words, one line per kind of problem. Empty when complete.
    #[must_use]
    pub fn describe(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.missing.is_empty() {
            out.push(format!("Missing {}: {}", count(self.missing.len(), "track"), list(&self.missing)));
        }
        if !self.wrong_length.is_empty() {
            out.push(format!(
                "{} the wrong length: {}",
                if self.wrong_length.len() == 1 {
                    "1 track is".to_owned()
                } else {
                    format!("{} tracks are", self.wrong_length.len())
                },
                list(&self.wrong_length)
            ));
        }
        if !self.uniform {
            out.push("The tracks aren't all the same quality".to_owned());
        }
        out
    }
}

fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// Up to three titles, then how many more: a line, not a wall.
fn list(titles: &[String]) -> String {
    let shown: Vec<&str> = titles.iter().take(3).map(String::as_str).collect();
    let more = titles.len().saturating_sub(shown.len());
    if more > 0 { format!("{} and {more} more", shown.join(", ")) } else { shown.join(", ") }
}

/// A length counts as different when it's off by more than this many seconds, or 3%
/// of the track, whichever is more. Rips and stores disagree by a second or two.
fn tolerance(expected: u32) -> u32 {
    (expected * 3 / 100).max(4)
}

fn lengths_differ(expected: Option<u32>, offered: Option<u32>) -> bool {
    match (expected, offered) {
        (Some(e), Some(o)) if e > 0 && o > 0 => e.abs_diff(o) > tolerance(e),
        _ => false,
    }
}

/// Match files to the release's tracks and say what's missing, extra or off.
///
/// Files pair with tracks by title (exactly, then allowing extra words that don't
/// make another version), then by near titles (typos, accents,
/// "&" for "and", a leading artist), then by place and length for files whose
/// names say nothing.
#[must_use]
pub fn assess(expected: &[ExpectedTrack], offered: &[OfferedTrack]) -> Assessment {
    assess_with(expected, offered, true)
}

/// [`assess`], with or without near titles. Without is how hunts matched before
/// near titles counted, kept to measure what they add.
pub(crate) fn assess_with(expected: &[ExpectedTrack], offered: &[OfferedTrack], near: bool) -> Assessment {
    let pairs = pair_with(expected, offered, near);
    let mut used = vec![false; offered.len()];
    for j in pairs.iter().flatten() {
        used[*j] = true;
    }
    let mut out = Assessment {
        expected: expected.len(),
        uniform: same_quality(offered.iter().filter_map(|o| o.quality)),
        ..Assessment::default()
    };
    for (track, pair) in expected.iter().zip(&pairs) {
        match pair {
            Some(j) => {
                out.matched += 1;
                if lengths_differ(track.duration_secs, offered[*j].duration_secs) {
                    out.wrong_length.push(track.title.clone());
                }
            }
            None => out.missing.push(track.title.clone()),
        }
    }
    out.extras = used.iter().filter(|u| !**u).count();
    out
}

/// The files that stand in for every one of `missing`, one each, all at the `kept`
/// quality (see [`same_quality`]) and none clearly another length: indexes into
/// `offered`, in the order of `missing`. `None` when any track has no such file, so
/// an album finished this way is never part one copy, part another quality.
#[must_use]
pub fn fill_in(missing: &[ExpectedTrack], offered: &[OfferedTrack], kept: Quality) -> Option<Vec<usize>> {
    if missing.is_empty() {
        return None;
    }
    pair_with(missing, offered, true)
        .into_iter()
        .zip(missing)
        .map(|(pair, track)| {
            let j = pair?;
            let file = &offered[j];
            let fits = file.quality.is_some_and(|q| same_quality([kept, q]))
                && !lengths_differ(track.duration_secs, file.duration_secs);
            fits.then_some(j)
        })
        .collect()
}

/// Which file each track is, as [`assess`] pairs them.
#[must_use]
pub fn pair(expected: &[ExpectedTrack], offered: &[OfferedTrack]) -> Vec<Option<usize>> {
    pair_with(expected, offered, true)
}

/// [`pair`], for tracks to fetch: never a file that's clearly another length.
#[must_use]
pub fn pair_to_fetch(expected: &[ExpectedTrack], offered: &[OfferedTrack]) -> Vec<Option<usize>> {
    let fits = |track: &ExpectedTrack, j: &usize| !lengths_differ(track.duration_secs, offered[*j].duration_secs);
    pair(expected, offered).into_iter().zip(expected).map(|(j, track)| j.filter(|j| fits(track, j))).collect()
}

/// Whether a title is marked, in brackets or after a dash, as an extra an album is sold
/// with later: a bonus track, or another version of a song (live, demo, remix...).
#[must_use]
pub fn marked_as_extra(title: &str) -> bool {
    let note = |text: &str| {
        let words = delune_core::text::words(text);
        words.iter().any(|w| w == "bonus") || version_of(&words).iter().any(|w| *w != "reprise")
    };
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let inner = &rest[open + 1..];
        let close = inner.find([')', ']']).unwrap_or(inner.len());
        if note(&inner[..close]) {
            return true;
        }
        rest = &inner[close..];
    }
    title.rsplit_once(" - ").is_some_and(|(name, end)| !name.trim().is_empty() && note(end))
}

/// Pair each track with a file, as [`assess`] describes: `None` for a track no file is.
fn pair_with(expected: &[ExpectedTrack], offered: &[OfferedTrack], near: bool) -> Vec<Option<usize>> {
    let discs = expected.iter().map(|t| t.disc).max().unwrap_or(1);
    let keys: Vec<String> = offered.iter().map(|o| title_key(&o.title)).collect();
    let mut used = vec![false; offered.len()];
    let mut pairs: Vec<Option<usize>> = vec![None; expected.len()];

    // Exact titles first, so a loose match can't take a file another track names exactly.
    for (i, track) in expected.iter().enumerate() {
        let wanted = title_key(&track.title);
        pairs[i] = best_unused(&used, offered, |j| keys[j] == wanted && !wanted.is_empty(), track);
        if let Some(j) = pairs[i] {
            used[j] = true;
        }
    }
    for (i, track) in expected.iter().enumerate() {
        if pairs[i].is_some() {
            continue;
        }
        let wanted = title_key(&track.title);
        pairs[i] = best_unused(&used, offered, |j| same_song(&keys[j], &wanted), track);
        if let Some(j) = pairs[i] {
            used[j] = true;
        }
    }
    if near {
        for (i, track) in expected.iter().enumerate() {
            if pairs[i].is_some() {
                continue;
            }
            let fits = |j: usize| near_title(track, &offered[j]);
            pairs[i] = best_unused(&used, offered, fits, track);
            if let Some(j) = pairs[i] {
                used[j] = true;
            }
        }
    }
    // Then by position, for folders whose names say little ("Track 03.flac"), as long
    // as the length agrees.
    for (i, track) in expected.iter().enumerate() {
        if pairs[i].is_some() {
            continue;
        }
        let at = |j: usize| {
            let o = &offered[j];
            let (disc, number) = place(o, discs);
            number == Some(track.position)
                && disc.is_none_or(|d| d == track.disc)
                && track.duration_secs.is_some()
                && o.duration_secs.is_some()
                && !lengths_differ(track.duration_secs, o.duration_secs)
        };
        pairs[i] = best_unused(&used, offered, at, track);
        if let Some(j) = pairs[i] {
            used[j] = true;
        }
    }
    pairs
}

/// How alike two titles must be to pair a file with a track: lower when its place
/// or length agrees, higher when nothing else backs it up.
const NEAR_BACKED: f32 = 0.8;
const NEAR_ALONE: f32 = 0.9;

/// Whether a file is a track under a slightly different name: a typo ("Paranoid
/// Andriod"), "Pt." for "Part", accents, or the artist in front ("Pink Floyd -
/// Time"). Never when its length is clearly another, or when one name says it's
/// another version (live, remix, demo...) and the other doesn't.
fn near_title(track: &ExpectedTrack, file: &OfferedTrack) -> bool {
    if lengths_differ(track.duration_secs, file.duration_secs) {
        return false;
    }
    let words = delune_core::text::words;
    // Versions count wherever they're written, brackets too: "Time (Live)" isn't "Time".
    if version_of(&words(&track.title)) != version_of(&words(&file.title)) {
        return false;
    }
    let (want, have) = (words(&strip_notes(&track.title)), words(&strip_notes(&file.title)));
    if want.is_empty() || have.is_empty() {
        return false;
    }
    let length_agrees = track.duration_secs.is_some() && file.duration_secs.is_some();
    let at_place = file.number.is_some_and(|n| n == track.position || n % 100 == track.position);
    // The file's name ends with the track's ("Pink Floyd - Time"), backed by its length.
    if length_agrees && have.len() > want.len() && have.ends_with(&want) {
        return true;
    }
    let score = delune_core::text::similarity(&want.join(" "), &have.join(" "));
    score >= if length_agrees || at_place { NEAR_BACKED } else { NEAR_ALONE }
}

/// A title without bracketed parts: "Breathe (In the Air)" is "Breathe", which is
/// how folders often shorten it.
fn strip_notes(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth = 0usize;
    for c in title.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    // "Time - 2011 Remaster", "Money - Mono": a note after a dash, not a version.
    if let Some((name, note)) = out.rsplit_once(" - ") {
        let note = note.to_lowercase();
        if !name.trim().is_empty() && DASH_NOTES.iter().any(|w| note.contains(w)) {
            out.truncate(name.len());
        }
    }
    if out.trim().is_empty() { title.to_owned() } else { out }
}

/// Words that make a part after " - " a note about the recording.
const DASH_NOTES: &[&str] = &["remaster", "mono", "stereo", "album version", "bonus", "explicit"];

/// Whether a shared file's path names the artist (any one of several credited),
/// allowing accents and a typo. A search for an album's title alone also finds
/// covers and tributes; this keeps the artist's own.
#[must_use]
pub fn names_artist(path: &str, artist: &str) -> bool {
    let path: Vec<String> = delune_core::text::words(path);
    let skip = |w: &&str| !matches!(*w, "the" | "and");
    let lower = artist.to_lowercase();
    let mut credited: Vec<&str> = vec![artist];
    for sep in [" & ", ", ", " x ", " feat. ", " feat ", " ft. ", " with ", " vs. ", " / ", " and "] {
        if let Some(at) = lower.find(sep) {
            credited.push(&artist[..at]);
            credited.push(&artist[at + sep.len()..]);
        }
    }
    credited.iter().any(|name| {
        let words = delune_core::text::words(name);
        let wanted: Vec<&str> = words.iter().map(String::as_str).filter(skip).collect();
        // One typo at most, in longer words: "Radiodread" isn't "Radiohead".
        let close =
            |w: &str, p: &str| w == p || (w.chars().count() >= 5 && delune_core::text::edit_distance(w, p) <= 1);
        !wanted.is_empty() && wanted.iter().all(|w| path.iter().any(|p| close(w, p)))
    })
}

/// The words in a title that make it another version of a song.
fn version_of(words: &[String]) -> Vec<&str> {
    const VERSIONS: &[&str] = &[
        "live",
        "remix",
        "mix",
        "edit",
        "acoustic",
        "instrumental",
        "demo",
        "rework",
        "dub",
        "extended",
        "reprise",
        "unplugged",
    ];
    let mut found: Vec<&str> = words.iter().map(String::as_str).filter(|w| VERSIONS.contains(w)).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// The unused file that satisfies `fits`, preferring one at the track's own place,
/// then one whose length agrees.
fn best_unused(
    used: &[bool],
    offered: &[OfferedTrack],
    fits: impl Fn(usize) -> bool,
    track: &ExpectedTrack,
) -> Option<usize> {
    (0..offered.len()).filter(|&j| !used[j] && fits(j)).max_by_key(|&j| {
        let o = &offered[j];
        let at_place = o.number.is_some_and(|n| n == track.position || n % 100 == track.position);
        let length_ok = !lengths_differ(track.duration_secs, o.duration_secs);
        (length_ok, at_place, std::cmp::Reverse(j))
    })
}

/// Disc and track number of a file. Numbers past 100 on a release with several discs
/// carry the disc in front ("203" is disc 2, track 3).
fn place(offered: &OfferedTrack, discs: u32) -> (Option<u32>, Option<u32>) {
    match (offered.disc, offered.number) {
        (Some(disc), number) => (Some(disc), number),
        (None, Some(n)) if discs > 1 && n > 100 => (Some(n / 100), Some(n % 100)),
        (None, number) => (None, number),
    }
}

/// Whether these are all the same quality. Lossless files must share codec, bit
/// depth and sample rate; lossy ones codec and bitrate band (all 320, all V0 and so
/// on), since variable-bitrate files never report exactly the same rate.
pub fn same_quality(qualities: impl IntoIterator<Item = Quality>) -> bool {
    let mut qualities = qualities.into_iter();
    let Some(first) = qualities.next() else { return true };
    qualities.all(|q| {
        q.codec == first.codec
            && if q.codec.is_lossless() {
                q.bit_depth == first.bit_depth && q.sample_rate == first.sample_rate
            } else {
                band(q) == band(first)
            }
    })
}

/// A lossy file's bitrate band: 320, V0/256, V2/192, then 64 kbps steps.
fn band(q: Quality) -> u32 {
    match q.bitrate_kbps.unwrap_or(0) {
        300.. => 320,
        220..300 => 256,
        170..220 => 192,
        n => n / 64 * 64,
    }
}

/// The qualities present, worst first, as people read them ("FLAC 16/44.1 and FLAC 24/96").
#[must_use]
pub fn quality_mix(qualities: impl IntoIterator<Item = Quality>) -> String {
    let mut seen: Vec<Quality> = Vec::new();
    for q in qualities {
        if !seen.iter().any(|s| same_quality([*s, q])) {
            seen.push(q);
        }
    }
    seen.sort_by_key(Quality::rank);
    let labels: Vec<String> = seen.iter().map(ToString::to_string).collect();
    labels.join(" and ")
}

/// Problems with a downloaded album, as review lists them, given the release's
/// tracklist and what each downloaded file turned out to be. `damaged` counts files
/// that won't play or skip.
///
/// A download of a few chosen songs isn't an album: when fewer than half the
/// release's tracks are there, missing tracks aren't a fault. Unless it's `whole`:
/// an album hunt promises every track, so there any missing track is a fault, and
/// so is not knowing the tracklist at all.
#[must_use]
pub fn album_faults(expected: &[ExpectedTrack], tracks: &[OfferedTrack], damaged: usize, whole: bool) -> Vec<String> {
    let mut faults = Vec::new();
    if !expected.is_empty() {
        let mut found = assess(expected, tracks);
        if !whole && found.matched * 2 < found.expected {
            found.missing.clear();
        }
        faults.extend(found.describe().into_iter().filter(|f| !f.starts_with("The tracks aren't")));
    } else if whole {
        faults.push("The album's tracklist wasn't found, so it can't be checked whole".to_owned());
    }
    if !same_quality(tracks.iter().filter_map(|t| t.quality)) {
        faults.push(format!(
            "The tracks aren't all the same quality ({})",
            quality_mix(tracks.iter().filter_map(|t| t.quality))
        ));
    }
    if damaged > 0 {
        faults.push(format!("{} won't play properly", count(damaged, "file")));
    }
    faults
}

/// Copies with more tracks than this aren't taken for the album by [`consensus`]:
/// they're a discography or a playlist folder, not a release.
const MOST_TRACKS: usize = 60;

/// A tracklist for albums no catalogue knows, from the copies on offer. It's never
/// just the songs most folders share: those are often the album's popular songs,
/// which everyone has, while only a few people have the whole album. So: find the
/// most songs any two folders share, then take the biggest folder holding all of
/// them (at most 60), numbered as it numbers them. Empty when no two
/// folders share a song. It's a guess; callers should say so.
#[must_use]
pub fn consensus(folders: &[Vec<OfferedTrack>]) -> Vec<ExpectedTrack> {
    let sets: Vec<Vec<String>> = folders
        .iter()
        .map(|tracks| {
            let mut keys: Vec<String> = tracks.iter().map(|t| title_key(&t.title)).filter(|k| !k.is_empty()).collect();
            keys.sort();
            keys.dedup();
            keys
        })
        .collect();
    // Folders whose every file is a different song.
    let usable: Vec<usize> =
        (0..folders.len()).filter(|&i| !sets[i].is_empty() && sets[i].len() == folders[i].len()).collect();
    let mut shared: Vec<&String> = Vec::new();
    for (n, &i) in usable.iter().enumerate() {
        for &j in &usable[n + 1..] {
            let common: Vec<&String> = sets[i].iter().filter(|k| sets[j].binary_search(k).is_ok()).collect();
            if common.len() > shared.len() {
                shared = common;
            }
        }
    }
    if shared.is_empty() {
        return Vec::new();
    }
    let holds = |i: usize| shared.iter().all(|k| sets[i].binary_search(k).is_ok());
    let fits = |i: usize| sets[i].len() <= MOST_TRACKS.max(shared.len());
    let Some(i) =
        usable.iter().copied().filter(|&i| holds(i) && fits(i)).max_by_key(|&i| (sets[i].len(), std::cmp::Reverse(i)))
    else {
        return Vec::new();
    };
    let mut tracks: Vec<ExpectedTrack> = folders[i]
        .iter()
        .enumerate()
        .map(|(n, t)| {
            let (disc, number) = place(t, 2);
            ExpectedTrack {
                disc: disc.unwrap_or(1),
                position: number.unwrap_or_else(|| u32::try_from(n + 1).unwrap_or(1)),
                title: t.title.clone(),
                duration_secs: t.duration_secs,
            }
        })
        .collect();
    tracks.sort_by_key(|t| (t.disc, t.position));
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;
    use delune_core::Codec;

    fn release(titles: &[(&str, u32)]) -> Vec<ExpectedTrack> {
        titles
            .iter()
            .enumerate()
            .map(|(i, (title, secs))| ExpectedTrack {
                disc: 1,
                position: u32::try_from(i + 1).unwrap(),
                title: (*title).to_owned(),
                duration_secs: Some(*secs),
            })
            .collect()
    }

    fn file(name: &str, secs: Option<u32>, quality: Quality) -> OfferedTrack {
        OfferedTrack::from_file_name(name, secs, Some(quality))
    }

    const CD: Quality = Quality::lossless(Codec::Flac, 16, 44_100);
    const HIRES: Quality = Quality::lossless(Codec::Flac, 24, 96_000);

    fn dark_side() -> Vec<ExpectedTrack> {
        release(&[("Speak to Me", 67), ("Breathe (In the Air)", 169), ("On the Run", 225), ("Time", 413)])
    }

    #[test]
    fn only_the_missing_tracks_are_fetched_and_only_at_the_kept_quality() {
        // Breathe and Time failed; another copy has the whole album.
        let missing = vec![
            ExpectedTrack { disc: 1, position: 2, title: "Breathe (In the Air)".into(), duration_secs: None },
            ExpectedTrack { disc: 1, position: 4, title: "Time".into(), duration_secs: None },
        ];
        let at = |q| {
            vec![
                file("01 - Speak to Me.flac", Some(67), q),
                file("02 - Breathe (In the Air).flac", Some(169), q),
                file("03 - On the Run.flac", Some(225), q),
                file("04 - Time.flac", Some(413), q),
            ]
        };
        assert_eq!(fill_in(&missing, &at(CD), CD), Some(vec![1, 3]));
        // Never hi-res tracks into a CD-quality album, nor a copy without one of them.
        assert_eq!(fill_in(&missing, &at(HIRES), CD), None);
        assert_eq!(fill_in(&missing, &at(CD)[..2], CD), None);
        // A file whose quality the peer doesn't say isn't known to match.
        let unknown = vec![OfferedTrack::from_file_name("04 - Time.flac", None, None)];
        assert_eq!(fill_in(&missing[1..], &unknown, CD), None);
        assert_eq!(fill_in(&[], &at(CD), CD), None);
    }

    #[test]
    fn a_whole_album_at_one_quality_is_complete_and_exact() {
        let files = [
            file("01 - Speak to Me.flac", Some(68), CD),
            file("02 - Breathe.flac", Some(169), CD),
            file("03 - On the Run.flac", Some(226), CD),
            file("04 - Time.flac", Some(412), CD),
        ];
        let found = assess(&dark_side(), &files);
        assert!(found.complete(), "{found:?}");
        assert!(found.exact());
        assert!(found.describe().is_empty());
    }

    #[test]
    fn a_missing_track_is_named() {
        let files = [
            file("01 - Speak to Me.flac", Some(68), CD),
            file("02 - Breathe.flac", Some(169), CD),
            file("04 - Time.flac", Some(412), CD),
        ];
        let found = assess(&dark_side(), &files);
        assert!(!found.complete());
        assert_eq!(found.missing, vec!["On the Run".to_owned()]);
        assert_eq!(found.describe(), vec!["Missing 1 track: On the Run".to_owned()]);
    }

    #[test]
    fn mixed_quality_is_never_complete() {
        let files = [
            file("01 - Speak to Me.flac", Some(68), HIRES),
            file("02 - Breathe.flac", Some(169), CD),
            file("03 - On the Run.flac", Some(226), CD),
            file("04 - Time.flac", Some(412), CD),
        ];
        let found = assess(&dark_side(), &files);
        assert_eq!(found.matched, 4);
        assert!(!found.uniform);
        assert!(!found.complete());
    }

    #[test]
    fn bonus_tracks_are_complete_but_not_exact() {
        let files = [
            file("01 - Speak to Me.flac", Some(68), CD),
            file("02 - Breathe.flac", Some(169), CD),
            file("03 - On the Run.flac", Some(226), CD),
            file("04 - Time.flac", Some(412), CD),
            file("05 - Time (Live at Wembley).flac", Some(500), CD),
        ];
        let found = assess(&dark_side(), &files);
        assert!(found.complete());
        assert!(!found.exact());
        assert_eq!(found.extras, 1);
    }

    #[test]
    fn a_live_take_does_not_stand_in_for_the_studio_track() {
        let files = [
            file("01 - Speak to Me.flac", Some(68), CD),
            file("02 - Breathe.flac", Some(169), CD),
            file("03 - On the Run.flac", Some(226), CD),
            file("04 - Time (Live).flac", Some(500), CD),
        ];
        let found = assess(&dark_side(), &files);
        assert_eq!(found.missing, vec!["Time".to_owned()]);
    }

    #[test]
    fn a_cut_off_file_is_the_wrong_length() {
        let files = [
            file("01 - Speak to Me.flac", Some(68), CD),
            file("02 - Breathe.flac", Some(169), CD),
            file("03 - On the Run.flac", Some(226), CD),
            file("04 - Time.flac", Some(200), CD),
        ];
        let found = assess(&dark_side(), &files);
        assert_eq!(found.wrong_length, vec!["Time".to_owned()]);
        assert!(!found.complete());
    }

    #[test]
    fn near_titles_count_but_other_versions_do_not() {
        let files = [
            file("01 - Speak to Me.flac", None, CD),
            file("02 - Breath.flac", None, CD),
            file("03 - On teh Run.flac", None, CD),
            file("Pink Floyd - Time.flac", Some(413), CD),
        ];
        assert!(assess(&dark_side(), &files).complete(), "{:?}", assess(&dark_side(), &files));
        assert!(!assess_with(&dark_side(), &files, false).complete(), "exact titles alone miss these");

        let live = [
            file("01 - Speak to Me (Live).flac", None, CD),
            file("02 - Breathe (Live).flac", None, CD),
            file("03 - On the Run (Live).flac", None, CD),
            file("04 - Time (Live).flac", None, CD),
        ];
        assert_eq!(assess(&dark_side(), &live).matched, 0, "a live take is another recording");
        let numbered = [file("01 - Speak to Me.flac", None, CD), file("02 - Part 2.flac", None, CD)];
        let parts = release(&[("Speak to Me", 67), ("Part 1", 100)]);
        assert_eq!(assess(&parts, &numbered).missing, ["Part 1"], "numbers in titles must agree");
    }

    #[test]
    fn the_artist_must_be_in_the_path() {
        assert!(names_artist("Music\\Bjork - Homogenic\\01 Hunter.flac", "Björk"));
        assert!(names_artist("Rap\\Jay-Z - Watch The Throne\\01.flac", "JAY-Z & Kanye West"));
        assert!(names_artist("National - High Violet\\01.flac", "The National"));
        assert!(names_artist("Radiohaed - Kid A\\01.flac", "Radiohead"), "one typo");
        assert!(!names_artist("Easy Star All-Stars - Radiodread\\01 Airbag.flac", "Radiohead"));
        assert!(!names_artist("Various - Hits 97\\01.flac", "Radiohead"));
    }

    #[test]
    fn track_numbers_match_when_names_say_nothing() {
        let files = [
            file("Track01.flac", Some(67), CD),
            file("Track02.flac", Some(170), CD),
            file("Track03.flac", Some(225), CD),
            file("Track04.flac", Some(413), CD),
        ];
        assert!(assess(&dark_side(), &files).complete(), "\"Track01\" is track 1");
        let wrong_lengths = [
            file("Track01.flac", Some(67), CD),
            file("Track02.flac", Some(170), CD),
            file("Track03.flac", Some(300), CD),
            file("Track04.flac", Some(413), CD),
        ];
        assert!(!assess(&dark_side(), &wrong_lengths).complete(), "a number alone needs the length to agree");
        let files = [
            file("01.flac", Some(67), CD),
            file("02.flac", Some(170), CD),
            file("03.flac", Some(225), CD),
            file("04.flac", Some(413), CD),
        ];
        assert!(assess(&dark_side(), &files).complete());
    }

    #[test]
    fn two_discs_number_from_one_each() {
        let mut expected = release(&[("Intro", 60), ("Song", 200)]);
        expected.extend(release(&[("Intro", 61), ("Other", 180)]).into_iter().map(|t| ExpectedTrack { disc: 2, ..t }));
        let files = [
            file("101 - Intro.flac", Some(60), CD),
            file("102 - Song.flac", Some(200), CD),
            file("201 - Intro.flac", Some(61), CD),
            file("202 - Other.flac", Some(180), CD),
        ];
        let found = assess(&expected, &files);
        assert!(found.exact(), "{found:?}");
    }

    #[test]
    fn lossy_files_in_one_band_are_the_same_quality() {
        let v0 = |kbps| Quality { vbr: true, ..Quality::lossy(Codec::Mp3, kbps) };
        assert!(same_quality([v0(245), v0(262), v0(231)]));
        assert!(!same_quality([v0(245), Quality::lossy(Codec::Mp3, 320)]));
        assert!(!same_quality([Quality::lossy(Codec::Mp3, 320), Quality::lossy(Codec::Aac, 320)]));
        assert!(same_quality([CD, CD]));
        assert!(!same_quality([CD, HIRES]));
    }

    #[test]
    fn review_names_each_kind_of_fault() {
        let tagged = |title: &str, n: u32, secs: u32, q: Quality| OfferedTrack {
            title: title.into(),
            number: Some(n),
            disc: Some(1),
            duration_secs: Some(secs),
            quality: Some(q),
        };
        let tracks = [
            tagged("Speak to Me", 1, 67, CD),
            tagged("Breathe (In the Air)", 2, 169, HIRES),
            tagged("Time", 4, 413, CD),
        ];
        let faults = album_faults(&dark_side(), &tracks, 1, false);
        assert_eq!(
            faults,
            vec![
                "Missing 1 track: On the Run".to_owned(),
                "The tracks aren't all the same quality (FLAC 16/44.1 and FLAC 24/96)".to_owned(),
                "1 file won't play properly".to_owned(),
            ]
        );
    }

    #[test]
    fn a_few_chosen_songs_are_not_missing_the_rest() {
        let tracks = [OfferedTrack {
            title: "Time".into(),
            number: Some(4),
            disc: None,
            duration_secs: Some(413),
            quality: Some(CD),
        }];
        assert!(album_faults(&dark_side(), &tracks, 0, false).is_empty());
    }

    fn twelve() -> Vec<ExpectedTrack> {
        let names = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
        release(&names.iter().map(|n| (*n, 200)).collect::<Vec<_>>())
    }

    fn tagged(title: &str, n: u32) -> OfferedTrack {
        OfferedTrack {
            title: title.into(),
            number: Some(n),
            disc: Some(1),
            duration_secs: Some(200),
            quality: Some(CD),
        }
    }

    #[test]
    fn a_whole_album_is_missing_whatever_did_not_come() {
        let three = [tagged("A", 1), tagged("B", 2), tagged("C", 3)];
        assert!(album_faults(&twelve(), &three, 0, false).is_empty(), "a few songs, for a manual download");
        let faults = album_faults(&twelve(), &three, 0, true);
        assert_eq!(faults, vec!["Missing 9 tracks: D, E, F and 6 more".to_owned()]);
        assert_eq!(album_faults(&[], &three, 0, true).len(), 1, "an unknown tracklist can't pass as whole");
        assert!(album_faults(&[], &three, 0, false).is_empty());
    }

    #[test]
    fn the_biggest_copy_holding_what_others_share_wins() {
        // Before, the set most folders agreed on won: [A, B]. But the bonus track
        // may be a real track only one person has, and preferring the shorter set is
        // how a hunt ended up with a playlist's two songs instead of the album.
        let folder = |names: &[&str]| names.iter().map(|n| file(n, Some(100), CD)).collect::<Vec<_>>();
        let agreed = consensus(&[
            folder(&["01 - A.flac", "02 - B.flac"]),
            folder(&["01 - A.flac", "02 - B.flac", "03 - Bonus.flac"]),
            folder(&["1. A.flac", "2. B.flac"]),
        ]);
        let titles: Vec<_> = agreed.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["A", "B", "Bonus"]);
        assert!(consensus(&[folder(&["01 - A.flac"]), folder(&["01 - C.flac"])]).is_empty());
    }

    #[test]
    fn the_popular_songs_everyone_has_are_not_the_album() {
        let folder = |names: &[&str]| names.iter().map(|n| file(n, Some(100), CD)).collect::<Vec<_>>();
        let names = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
        let whole: Vec<String> = names.iter().enumerate().map(|(i, n)| format!("{:02} - {n}.flac", i + 1)).collect();
        let whole: Vec<&str> = whole.iter().map(String::as_str).collect();
        let pair = ["01 - A.flac", "02 - B.flac"];
        let agreed = consensus(&[folder(&pair), folder(&pair), folder(&whole)]);
        assert_eq!(agreed.len(), 12, "{agreed:?}");
        // A folder of everything the artist ever made isn't the album either.
        let more: Vec<String> = (13..=92).map(|n| format!("{n:02} - Song {n}.flac")).collect();
        let everything: Vec<&str> = whole.iter().copied().chain(more.iter().map(String::as_str)).collect();
        let agreed = consensus(&[folder(&pair), folder(&whole), folder(&everything)]);
        assert_eq!(agreed.len(), 12);
    }
}
