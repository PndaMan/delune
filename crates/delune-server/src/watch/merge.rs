//! One list of new releases from two catalogues. MusicBrainz finds what Deezer never
//! lists (indie and Bandcamp-only releases); Deezer has covers and is sometimes quicker.
//! A MusicBrainz release group and a Deezer album are the same release when the artist
//! matches, the titles match once edition notes are set aside, both are the same edition,
//! and they came out within a fortnight of each other. A remaster, deluxe or live
//! edition is never merged with the original: each is its own release.

use std::collections::BTreeSet;

use super::releases::Release;
use crate::artwork::{names_match, normalize};

/// Release dates further apart than this are different releases.
const NEAR_DAYS: u64 = 14;

/// Words that make a title a particular edition, each with the edition it names.
/// "Edition" and "version" alone say nothing about which.
const EDITION_WORDS: &[(&str, &str)] = &[
    ("deluxe", "deluxe"),
    ("expanded", "deluxe"),
    ("bonus", "deluxe"),
    ("super", "deluxe"),
    ("special", "deluxe"),
    ("collector", "deluxe"),
    ("collectors", "deluxe"),
    ("complete", "deluxe"),
    ("anniversary", "anniversary"),
    ("remaster", "remaster"),
    ("remastered", "remaster"),
    ("reissue", "remaster"),
    ("live", "live"),
    ("instrumental", "instrumental"),
    ("instrumentals", "instrumental"),
    ("acoustic", "acoustic"),
    ("remix", "remix"),
    ("remixes", "remix"),
    ("remixed", "remix"),
    ("demo", "demo"),
    ("demos", "demo"),
    ("mono", "mono"),
];

/// The editions a title names: `Untrue (Remastered)` is `{remaster}`, `Untrue` is `{}`.
pub(crate) fn editions(title: &str) -> BTreeSet<&'static str> {
    let folded = delune_core::text::fold(title);
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| EDITION_WORDS.iter().find(|(w, _)| *w == word).map(|(_, e)| *e))
        .collect()
}

/// A title without its edition notes, for comparing: `Untrue (Deluxe Edition)` is `untrue`.
fn bare(title: &str) -> String {
    let stripped = delune_resolve::query::strip_edition(title);
    let key = normalize(&stripped);
    if key.is_empty() { normalize(title) } else { key }
}

/// Days since 1970 of a `2026-12-12` date; a date with only a year or month counts from
/// its first day.
fn day(date: &str) -> Option<u64> {
    let full = match date.len() {
        4 => format!("{date}-01-01"),
        7 => format!("{date}-01"),
        _ => date.get(..10)?.to_owned(),
    };
    crate::automation::release_timestamp(&full).map(|s| s / 86_400)
}

/// Whether two dates could be one release's: within [`NEAR_DAYS`], or the less precise
/// one (`2026`, `2026-12`) holds the other.
fn near(a: &str, b: &str) -> bool {
    if a.len() < 10 || b.len() < 10 {
        let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        return !short.is_empty() && long.starts_with(short);
    }
    match (day(a), day(b)) {
        (Some(a), Some(b)) => a.abs_diff(b) <= NEAR_DAYS,
        _ => false,
    }
}

/// Whether a MusicBrainz release and a Deezer album are the same release.
#[must_use]
pub(crate) fn same_release(a: &Release, b: &Release) -> bool {
    names_match(&normalize(&a.artist), &normalize(&b.artist))
        && bare(&a.title) == bare(&b.title)
        && editions(&a.title) == editions(&b.title)
        && near(&a.date, &b.date)
}

/// MusicBrainz's releases and Deezer's, as one list, newest first. A pair that's the
/// same release becomes one carrying both ids, Deezer's cover, and the more precise
/// date (MusicBrainz's when both are whole dates: it records the first release).
#[must_use]
pub(crate) fn merge(musicbrainz: Vec<Release>, deezer: Vec<Release>) -> Vec<Release> {
    let mut deezer: Vec<Option<Release>> = deezer.into_iter().map(Some).collect();
    let mut out: Vec<Release> = Vec::new();
    for mut found in musicbrainz {
        let twin = deezer.iter_mut().find(|d| d.as_ref().is_some_and(|d| same_release(&found, d)));
        if let Some(twin) = twin.and_then(Option::take) {
            found.deezer_id = twin.deezer_id;
            found.cover = twin.cover.or(found.cover);
            if found.date.len() < twin.date.len() {
                found.date = twin.date;
            }
        }
        if !out.iter().any(|o| o.same_ids(&found)) {
            out.push(found);
        }
    }
    for found in deezer.into_iter().flatten() {
        if !out.iter().any(|o| o.same_ids(&found)) {
            out.push(found);
        }
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}
