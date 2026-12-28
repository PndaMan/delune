//! One track in an album's folder whose album tag is misspelled: "Glass Orchrd" among
//! tracks that say "Glass Orchard". The library check's fix must retag it to the
//! folder's album and leave it where it is, so a fresh check and Split albums both
//! see one album, and Undo puts the misspelling back. A track of a really different
//! album (another volume, edition, artist or year, a clashing number, another disc set)
//! keeps today's fix: it moves out to its own album's folder, its tags as they were.
//!
//! Every name here is made up.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::{album_tags, health, splits, trash};
use tempfile::TempDir;

const ARTIST: &str = "Velvet Harbor";
const YEAR: &str = "1998";
const TRACKS: u32 = 8;
const SONGS: [&str; 8] = [
    "Paper Lanterns",
    "Salt Road",
    "Night Ferry",
    "Copper Sky",
    "Hollow Bells",
    "Quiet Engines",
    "Northbound",
    "Last Light",
];

/// The odd track, as its tags say.
#[derive(Debug, Clone)]
struct Odd {
    album: String,
    album_artist: Option<String>,
    year: Option<String>,
    /// `None`: no track number at all.
    track: Option<u32>,
    disc: Option<(u32, u32)>,
    release: Option<String>,
}

#[derive(Debug, Clone)]
struct Case {
    name: String,
    /// The album the folder's other tracks name.
    album: String,
    /// The odd track's place in the folder (1-based).
    slot: u32,
    odd: Odd,
    /// Members carry this disc number and total.
    member_disc: Option<(u32, u32)>,
    /// Members carry this release id.
    member_release: Option<String>,
    typo: bool,
    /// Not a misspelling but an edition note ("(Deluxe)", #230): Split albums asks which
    /// name the folder keeps, and nothing renames it before someone picks.
    split_asks: bool,
}

fn odd(album: &str, slot: u32) -> Odd {
    Odd {
        album: album.to_owned(),
        album_artist: Some(ARTIST.into()),
        year: Some(YEAR.into()),
        track: Some(slot),
        disc: None,
        release: None,
    }
}

fn case(name: impl Into<String>, album: &str, slot: u32, odd: Odd, typo: bool) -> Case {
    Case {
        name: name.into(),
        album: album.to_owned(),
        slot,
        odd,
        member_disc: None,
        member_release: None,
        typo,
        split_asks: false,
    }
}

fn folder(root: &Path, album: &str) -> PathBuf {
    root.join(ARTIST).join(format!("{YEAR} - {album}"))
}

fn write_track(path: &Path, title: &str, number: Option<u32>, album: &str, odd: Option<&Odd>, case: &Case) {
    let mut tags: Vec<(String, String)> = vec![("ALBUM".into(), album.to_owned())];
    let (artist, year, disc, release) = match odd {
        Some(o) => (o.album_artist.clone(), o.year.clone(), o.disc, o.release.clone()),
        None => (Some(ARTIST.into()), Some(YEAR.into()), case.member_disc, case.member_release.clone()),
    };
    if let Some(a) = artist {
        tags.push(("ALBUMARTIST".into(), a.clone()));
        tags.push(("ARTIST".into(), a));
    } else {
        tags.push(("ARTIST".into(), ARTIST.into()));
    }
    tags.push(("TITLE".into(), title.to_owned()));
    if let Some(n) = number {
        tags.push(("TRACKNUMBER".into(), n.to_string()));
    }
    tags.push(("TRACKTOTAL".into(), TRACKS.to_string()));
    if let Some(y) = year {
        tags.push(("DATE".into(), y.clone()));
        tags.push(("YEAR".into(), y));
    }
    if let Some((n, t)) = disc {
        tags.push(("DISCNUMBER".into(), n.to_string()));
        tags.push(("DISCTOTAL".into(), t.to_string()));
    }
    if let Some(r) = release {
        tags.push(("MUSICBRAINZ_ALBUMID".into(), r));
    }
    let pairs: Vec<(&str, &str)> = tags.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    crate::testing::flac(path, &pairs);
}

/// The folder as the library holds it, and the odd track's path.
fn set_up(root: &Path, case: &Case) -> PathBuf {
    let dir = folder(root, &case.album);
    let mut odd_path = PathBuf::new();
    for n in 1..=TRACKS {
        let title = SONGS[n as usize - 1];
        let path = dir.join(format!("{n:02} - {title}.flac"));
        if n == case.slot {
            write_track(&path, title, case.odd.track, &case.odd.album, Some(&case.odd), case);
            odd_path = path;
        } else {
            write_track(&path, title, Some(n), &case.album, None, case);
        }
    }
    odd_path
}

/// The library check's fixes, as Fix all runs them, in one batch.
fn fix(root: &Path) -> Result<String, String> {
    let batch = trash::batch_name();
    for finding in splits::scan(root).findings.iter().filter(|f| f.blocked.is_none() && !f.asks) {
        splits::apply_in(root, finding, &batch, false).map_err(|e| e.to_string())?;
    }
    let found = health::scan(root);
    for finding in
        found.findings.iter().filter(|f| matches!(f.kind, health::Kind::SplitAlbum | health::Kind::MixedAlbum))
    {
        if health::still(root, finding) {
            health::fix_in(root, finding, &batch, false).map_err(|e| e.to_string())?;
        }
    }
    Ok(batch)
}

fn audio(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if health::is_audio(&path) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn album_of(path: &Path) -> Option<String> {
    album_tags::read(path).ok()?.values.get(&album_tags::Field::Album)?.first().cloned()
}

fn check(case: &Case) -> Result<(), String> {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let odd_path = set_up(root, case);
    let dir = folder(root, &case.album);
    let before: Vec<PathBuf> = audio(root);
    let odd_relative = odd_path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
    let look = crate::tidy::look(root, &dir).ok_or("no look")?;
    if !case.typo && !look.strays.contains(&odd_relative) {
        return Err("the check takes it for the folder's album".into());
    }
    let findings = splits::scan(root).findings;
    let merges = findings.iter().any(|f| f.blocked.is_none() && !f.asks);
    if !case.typo && merges {
        return Err("Split albums merges it with no one asked".into());
    }
    let asks = findings.iter().any(|f| f.asks && f.spellings.len() == 2);
    if !case.typo && asks != case.split_asks {
        return Err(format!("Split albums asks which name: {asks}"));
    }
    let batch = fix(root)?;
    let after = audio(root);
    let odd_album = album_of(&odd_path);
    let members_fine = after
        .iter()
        .filter(|p| p.parent() == Some(dir.as_path()) && **p != odd_path)
        .all(|p| album_of(p).as_deref() == Some(case.album.as_str()));
    if !members_fine {
        return Err("the folder's other tracks were changed".into());
    }
    if case.typo {
        if after != before {
            return Err(format!("files moved: {:?}", after.iter().filter(|p| !before.contains(p)).collect::<Vec<_>>()));
        }
        if odd_album.as_deref() != Some(case.album.as_str()) {
            return Err(format!("odd track still says {odd_album:?}"));
        }
        let albums: BTreeSet<String> =
            after.iter().map(|p| album_tags::navidrome_key(&album_tags::read(p).unwrap())).collect();
        if albums.len() != 1 {
            return Err(format!("Navidrome shows {} albums", albums.len()));
        }
        let split = splits::scan(root).findings;
        if !split.is_empty() {
            return Err(format!("Split albums still lists {:?}", split.iter().map(|f| &f.folders).collect::<Vec<_>>()));
        }
        let left: Vec<_> = health::scan(root)
            .findings
            .into_iter()
            .filter(|f| f.kind != health::Kind::MixedQuality)
            .map(|f| (f.kind, f.folders))
            .collect();
        if !left.is_empty() {
            return Err(format!("the library check still lists {left:?}"));
        }
        crate::tidy::undo(root, &batch).map_err(|e| e.to_string())?;
        if album_of(&odd_path).as_deref() != Some(case.odd.album.as_str()) {
            return Err(format!("Undo left the odd track saying {:?}", album_of(&odd_path)));
        }
        if audio(root) != before {
            return Err("Undo moved files".into());
        }
    } else if !case.split_asks {
        if after.contains(&odd_path) && odd_album.as_deref() == Some(case.album.as_str()) {
            return Err("retagged to the folder's album".into());
        }
        let moved = after.iter().find(|p| p.file_name() == odd_path.file_name() && p.parent() != Some(dir.as_path()));
        let Some(moved) = moved else { return Err("not moved out of the folder".into()) };
        if album_of(moved).as_deref() != Some(case.odd.album.as_str()) {
            return Err(format!("moved, but now says {:?}", album_of(moved)));
        }
    }
    Ok(())
}

/// The word of `chars` holding index `i`.
fn word_at(chars: &[char], i: usize) -> String {
    let start = (0..=i).rev().take_while(|&j| chars[j].is_alphanumeric()).last().unwrap_or(i);
    chars[start..].iter().take_while(|c| c.is_alphanumeric()).collect()
}

/// Misspellings a person or tagger makes, each of `album`, and whether it's one the fix
/// believes: an edit inside a word of five letters or more, either way, that doesn't just make it a
/// plural ("Rumour" for "Rumours"), or no edit to the letters at all.
fn typos(album: &str) -> Vec<(String, String, bool)> {
    let chars: Vec<char> = album.chars().collect();
    let letters: Vec<usize> = (0..chars.len()).filter(|&i| chars[i].is_alphabetic()).collect();
    let mut out = Vec::new();
    let believed = |i: usize, edited: &[char]| {
        let word = word_at(&chars, i);
        let after = word_at(edited, i.min(edited.len() - 1));
        word.chars().count().min(after.chars().count()) >= 5
            && after != format!("{word}s")
            && word != format!("{after}s")
    };
    // Swapped neighbours, missing and doubled letters, at the start, middle and end.
    let spots = [letters[1], letters[letters.len() / 2], letters[letters.len() - 2]];
    for &i in &spots {
        if i + 1 < chars.len() && chars[i + 1].is_alphabetic() && chars[i] != chars[i + 1] {
            let mut c = chars.clone();
            c.swap(i, i + 1);
            let b = believed(i, &c);
            out.push((format!("swap@{i}"), c.into_iter().collect(), b));
        }
        let mut c = chars.clone();
        c.remove(i);
        let b = believed(i, &c);
        out.push((format!("missing@{i}"), c.into_iter().collect(), b));
        let mut c = chars.clone();
        c.insert(i, chars[i]);
        let b = believed(i, &c);
        out.push((format!("doubled@{i}"), c.into_iter().collect(), b));
    }
    let whole = |how: &str, t: String| (how.to_owned(), t, true);
    out.push(whole("lower", album.to_lowercase()));
    out.push(whole("upper", album.to_uppercase()));
    out.push(whole("hyphens", album.replace(' ', "-")));
    out.push(whole("full stop", format!("{album}.")));
    out.push(whole("curly", album.replace('\'', "\u{2019}")));
    out.push(whole("no apostrophe", album.replace('\'', "")));
    out.push(whole("accents", album.replacen('e', "é", 1).replacen('a', "á", 1)));
    let plain: String = album
        .chars()
        .map(|c| match c {
            'é' => 'e',
            'ö' => 'o',
            'å' => 'a',
            other => other,
        })
        .collect();
    out.push(whole("no accents", plain));
    out.push(whole("and", album.replace('&', "and")));
    out.push(whole("ampersand", album.replace(" and ", " & ")));
    // A missing letter and a case slip together.
    let i = letters[letters.len() / 2];
    let mut c: Vec<char> = album.to_lowercase().chars().collect();
    c.remove(i);
    let b = believed(i, &c);
    out.push(("missing+lower".into(), c.into_iter().collect(), b));
    out.retain(|(_, t, _)| t != album);
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out.dedup_by(|a, b| a.1 == b.1);
    out
}

const ALBUMS: [&str; 6] =
    ["Glass Orchard", "Rumours of Tin", "Salt & Ember", "Ember and Ash", "Café Meridian", "Harbor's Söngbook"];

fn typo_cases() -> Vec<Case> {
    let mut out = Vec::new();
    for album in ALBUMS {
        for (how, typo, _) in typos(album).into_iter().filter(|(_, _, believed)| *believed) {
            for slot in [1, 5, TRACKS] {
                out.push(case(format!("{album} as {typo:?} ({how}) at {slot}"), album, slot, odd(&typo, slot), true));
            }
        }
    }
    // Missing album artist or year on the odd track: still the folder's album.
    let mut o = odd("Glass Orchrd", 3);
    o.album_artist = None;
    out.push(case("no album artist", "Glass Orchard", 3, o, true));
    let mut o = odd("Glass Orchrd", 3);
    o.year = None;
    out.push(case("no year", "Glass Orchard", 3, o, true));
    // Same disc as the rest.
    let mut c = case("same disc", "Glass Orchard", 4, odd("Glass Orcahrd", 4), true);
    c.odd.disc = Some((1, 1));
    c.member_disc = Some((1, 1));
    out.push(c);
    out
}

/// Album names beside another album's, close but not the same album.
fn pairs() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Glass Orchard Vol. 1", "Glass Orchard Vol. 2"),
        ("Glass Orchard", "Glass Orchard Vol. 2"),
        ("Glass Orchard Volume 1", "Glass Orchard Volume 2"),
        ("Glass Orchard", "Glass Orchard (Deluxe)"),
        ("Glass Orchard", "Glass Orchard Deluxe"),
        ("Glass Orchard", "Glass Orchard (Deluxe Edition)"),
        ("Glass Orchard (Deluxe)", "Glass Orchard"),
        ("Glass Orchard", "Glass Orchard (Live)"),
        ("Glass Orchard", "Glass Orchard Live"),
        ("Glass Orchard", "Glass Orchard: Live"),
        ("Glass Orchard Part I", "Glass Orchard Part II"),
        ("Glass Orchard Part 1", "Glass Orchard Part 2"),
        ("Glass Orchard", "Glass Orchard Part II"),
        ("Glass Orchard II", "Glass Orchard III"),
        ("Glass Orchard 2", "Glass Orchard 3"),
        ("Glass Orchard", "Glass Orchard EP"),
        ("Glass Orchard", "Glass Orchard Demos"),
        ("Glass Orchard", "Glass Orchard Acoustic"),
        ("Glass Orchard", "Glass Orchard Remixes"),
        ("Glass Orchard", "Glass Arcade"),
        ("Glass Orchard", "Brass Orchard"),
        // Short titles: one letter is another word.
        ("Ivy", "Icy"),
        ("Blue", "Glue"),
        ("Halo", "Hale"),
        ("Kids", "Kiss"),
        ("Gold", "Goldy"),
        ("Moth", "Mother"),
        // A plural is another word.
        ("Hollow Man", "Hollow Men"),
        ("Hollow Men", "Hollow Man"),
        ("Love Song", "Love Songs"),
        ("Night Shift", "Night Shifts"),
        ("Iron Woman", "Iron Women"),
        ("Wild Horses", "Wild Horse"),
        ("Glass Orchard", "Glass Orchards"),
        ("Rumours of Tin", "Rumour of Tin"),
        // Numbers written as Roman numeral signs or full-width digits.
        ("Glass Orchard Ⅱ", "Glass Orchard Ⅲ"),
        ("Glass Orchard ⅱ", "Glass Orchard ⅲ"),
        ("Glass Orchard Pt. Ⅱ", "Glass Orchard Pt. Ⅲ"),
        ("Glass Orchard Ⅺ", "Glass Orchard Ⅻ"),
        ("Glass Orchard ２", "Glass Orchard ３"),
        ("Glass Orchard Vol. ２", "Glass Orchard Vol. ３"),
        ("Glass Orchard Part １", "Glass Orchard Part 2"),
        // Roman numerals past twelve, and single-letter sides.
        ("Glass Orchard XIV", "Glass Orchard XV"),
        ("Glass Orchard XX", "Glass Orchard XXX"),
        ("Glass Orchard XIX", "Glass Orchard XX"),
        ("Glass Orchard MCM", "Glass Orchard MCMX"),
        ("Glass Orchard Side A", "Glass Orchard Side C"),
        ("Glass Orchard Tape C", "Glass Orchard Tape D"),
        // A slip in a short word is another word.
        ("Night Life", "Night Lite"),
        ("Night Life Stories", "Night Lite Stories"),
        ("Copper Moon Hotel", "Copper Mood Hotel"),
        ("Crisis Garden", "Crises Garden"),
        ("Paper Thesis", "Paper Theses"),
    ]
}

fn other_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let editions = pairs();
    for (album, other) in editions {
        for slot in [1, 5] {
            let mut c = case(format!("{album} beside {other} at {slot}"), album, slot, odd(other, slot), false);
            c.split_asks = other.contains("(Deluxe") || album.contains("(Deluxe");
            out.push(c);
        }
    }
    // Slips the generator makes in words of four letters or fewer, or that only make a plural.
    for album in ALBUMS {
        for (how, other, _) in typos(album).into_iter().filter(|(_, _, believed)| !*believed) {
            for slot in [1, 5] {
                out.push(case(
                    format!("{album} beside {other:?} ({how}) at {slot}"),
                    album,
                    slot,
                    odd(&other, slot),
                    false,
                ));
            }
        }
    }
    for slot in [1, 5] {
        let mut o = odd("Glass Orchrd", slot);
        o.album_artist = Some("Kite Union".into());
        out.push(case(format!("another album artist at {slot}"), "Glass Orchard", slot, o, false));
        let mut o = odd("Glass Orchrd", slot);
        o.year = Some("2003".into());
        out.push(case(format!("another year at {slot}"), "Glass Orchard", slot, o, false));
        let mut o = odd("Glass Orchrd", slot);
        o.track = Some(if slot == 1 { 2 } else { 6 });
        out.push(case(format!("a clashing track number at {slot}"), "Glass Orchard", slot, o, false));
        let mut o = odd("Glass Orchrd", slot);
        o.track = Some(TRACKS + 5);
        out.push(case(format!("a number past the end at {slot}"), "Glass Orchard", slot, o, false));
        let mut o = odd("Glass Orchrd", slot);
        o.track = None;
        out.push(case(format!("no track number at {slot}"), "Glass Orchard", slot, o, false));
        let mut c =
            case(format!("another disc set at {slot}"), "Glass Orchard", slot, odd("Glass Orchrd", slot), false);
        c.odd.disc = Some((2, 2));
        c.member_disc = Some((1, 1));
        out.push(c);
        let mut c = case(
            format!("disc 2 of an album on one disc at {slot}"),
            "Glass Orchard",
            slot,
            odd("Glass Orchrd", slot),
            false,
        );
        c.odd.disc = Some((2, 2));
        out.push(c);
        let mut c = case(format!("another release at {slot}"), "Glass Orchard", slot, odd("Glass Orchrd", slot), false);
        c.odd.release = Some("0e5c2a5e-0000-4000-8000-000000000002".into());
        c.member_release = Some("0e5c2a5e-0000-4000-8000-000000000001".into());
        out.push(c);
    }
    out
}

fn run(cases: &[Case]) -> Vec<String> {
    cases.iter().filter_map(|c| check(c).err().map(|e| format!("{}: {e}", c.name))).collect()
}

fn report(failures: &[String], cases: usize) {
    assert!(failures.is_empty(), "{} of {cases} cases failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn a_misspelled_album_tag_is_retagged_in_place() {
    let cases = typo_cases();
    assert!(cases.len() > 200, "{} cases", cases.len());
    report(&run(&cases), cases.len());
}

#[test]
fn a_different_album_beside_it_still_moves_out() {
    let cases = other_cases();
    report(&run(&cases), cases.len());
}

/// Two tracks of a misspelling beside six of the album: both come back, Undo puts both back.
#[test]
fn two_misspelled_tracks_are_both_retagged() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let c = case("two", "Glass Orchard", 2, odd("Glass Orchrd", 2), true);
    set_up(root, &c);
    let dir = folder(root, "Glass Orchard");
    let fifth = dir.join(format!("05 - {}.flac", SONGS[4]));
    write_track(&fifth, SONGS[4], Some(5), "Glass Orchrd", Some(&odd("Glass Orchrd", 5)), &c);
    let batch = fix(root).unwrap();
    assert!(audio(root).iter().all(|p| album_of(p).as_deref() == Some("Glass Orchard")));
    assert!(splits::scan(root).findings.is_empty());
    assert!(health::scan(root).findings.iter().all(|f| f.kind == health::Kind::MixedQuality));
    crate::tidy::undo(root, &batch).unwrap();
    assert_eq!(album_of(&fifth).as_deref(), Some("Glass Orchrd"));
}

/// Half and half in a folder named for neither: nothing shows which is the
/// misspelling, so today's fix stands.
#[test]
fn an_even_split_is_not_guessed() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let c = case("even", "Glass Orchard", 1, odd("Glass Orchrd", 1), false);
    let dir = root.join(ARTIST).join("Unsorted");
    for n in 1..=4u32 {
        let title = SONGS[n as usize - 1];
        let album = if n % 2 == 0 { "Glass Orchard" } else { "Glass Orchrd" };
        let o = odd(album, n);
        write_track(&dir.join(format!("{n:02} - {title}.flac")), title, Some(n), album, Some(&o), &c);
    }
    fix(root).unwrap();
    let albums: BTreeSet<Option<String>> = audio(root).iter().map(|p| album_of(p.as_path())).collect();
    assert_eq!(albums.len(), 2, "{albums:?}");
}

/// A track as the library holds it: album, date, and any extra comments.
fn raw(path: &Path, n: u32, album: &str, date: &str, extra: &[(&str, &str)]) {
    let title = SONGS[n as usize - 1];
    let number = n.to_string();
    let mut tags = vec![
        ("ALBUM", album),
        ("ALBUMARTIST", ARTIST),
        ("ARTIST", ARTIST),
        ("TITLE", title),
        ("TRACKNUMBER", number.as_str()),
        ("YEAR", YEAR),
        ("DATE", date),
    ];
    tags.extend_from_slice(extra);
    crate::testing::flac(&path.join(format!("{n:02} - {title}.flac")), &tags);
}

/// The folder ends as one album spelled `want`, nothing moved, nothing left listed, and
/// Undo puts every track's album back.
fn ends_as(root: &Path, want: &str) -> Result<(), String> {
    let before: Vec<(PathBuf, Option<String>)> = audio(root).into_iter().map(|p| (p.clone(), album_of(&p))).collect();
    let batch = fix(root)?;
    let after = audio(root);
    if after != before.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>() {
        return Err("files moved".into());
    }
    let names: BTreeSet<Option<String>> = after.iter().map(|p| album_of(p.as_path())).collect();
    if names != BTreeSet::from([Some(want.to_owned())]) {
        return Err(format!("ends as {names:?}"));
    }
    if !splits::scan(root).findings.is_empty()
        || health::scan(root).findings.iter().any(|f| f.kind != health::Kind::MixedQuality)
    {
        return Err("still listed".into());
    }
    crate::tidy::undo(root, &batch).map_err(|e| e.to_string())?;
    let undone: Vec<(PathBuf, Option<String>)> = audio(root).into_iter().map(|p| (p.clone(), album_of(&p))).collect();
    if undone != before {
        return Err("Undo didn't put every album back".into());
    }
    Ok(())
}

/// Tracks that differ from the rest only in the album's case, whatever else differs:
/// the spelling most tracks have wins, never the first track's or the fullest one's.
#[test]
fn the_spelling_most_tracks_have_wins_a_case_slip() {
    let mut failures = Vec::new();
    let mut cases = 0;
    for slip in ["glass orchard", "GLASS ORCHARD", "Glass orchard"] {
        for (right, wrong) in [(3u32, 2u32), (4, 3), (5, 2), (3, 1)] {
            for slips_first in [true, false] {
                for slip_fuller in [false, true] {
                    cases += 1;
                    let tmp = TempDir::new().unwrap();
                    let dir = folder(tmp.path(), "Glass Orchard");
                    for n in 1..=right + wrong {
                        let slipped = if slips_first { n <= wrong } else { n > right };
                        if slipped {
                            let extra: &[(&str, &str)] = if slip_fuller { &[("LABEL", "Tin Crown")] } else { &[] };
                            raw(&dir, n, slip, YEAR, extra);
                        } else {
                            // Each right track's date differs, so none matches another whole.
                            raw(&dir, n, "Glass Orchard", &format!("{YEAR}-0{n}-1{n}"), &[]);
                        }
                    }
                    if let Err(e) = ends_as(tmp.path(), "Glass Orchard") {
                        failures.push(format!(
                            "{right} right, {wrong} {slip:?} first {slips_first} fuller {slip_fuller}: {e}"
                        ));
                    }
                }
            }
        }
    }
    report(&failures, cases);
}

/// Most tracks misspell the album the folder is named for: the folder's spelling wins.
/// With nothing in the folder's name to go by, the spelling most tracks have does.
#[test]
fn the_folder_name_settles_which_spelling_is_the_slip() {
    let mut failures = Vec::new();
    let mut cases = 0;
    for (right, slip) in [
        ("Rumours of Tin", "Rumors of Tin"),
        ("Glass Orchard", "Glass Orhcard"),
        ("Harbor's Söngbook", "Harbor's Söngbok"),
    ] {
        for (rights, slips) in [(3u32, 5u32), (2, 6), (4, 4), (5, 3)] {
            for named in [true, false] {
                cases += 1;
                let tmp = TempDir::new().unwrap();
                let dir = if named { folder(tmp.path(), right) } else { tmp.path().join(ARTIST).join("Unsorted") };
                let total = rights + slips;
                let order: Vec<u32> =
                    (1..=total).filter(|n| n % 2 == 1).chain((1..=total).filter(|n| n % 2 == 0)).collect();
                for n in 1..=total {
                    raw(&dir, n, if order[..rights as usize].contains(&n) { right } else { slip }, YEAR, &[]);
                }
                let result = if named {
                    ends_as(tmp.path(), right)
                } else if rights == slips {
                    // Nothing to tell them by: left as two, as before.
                    Ok(())
                } else {
                    ends_as(tmp.path(), if rights > slips { right } else { slip })
                };
                if let Err(e) = result {
                    failures.push(format!("{rights} {right:?}, {slips} {slip:?}, named {named}: {e}"));
                }
            }
        }
    }
    report(&failures, cases);
}

/// A folder named for the album, most of its tracks misspelling it, one of those from
/// another year: the tracks that spell the folder's name keep it, the misspellings
/// that fit are respelt to it, and the other year's track moves out as it was.
#[test]
fn the_folders_spelling_is_never_respelt_to_a_misspelling() {
    let mut failures = Vec::new();
    // How many tracks spell it right (the first ones), and which track is from another year.
    let variants = [(2u32, 8u32), (3, 8), (2, 3)];
    for (rights, other_year) in variants {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let dir = folder(root, "Glass Orchard");
        for n in 1..=TRACKS {
            let album = if n <= rights { "Glass Orchard" } else { "Glass Orchrd" };
            let year = if n == other_year { "2011" } else { YEAR };
            let title = SONGS[n as usize - 1];
            let number = n.to_string();
            let tags = [
                ("ALBUM", album),
                ("ALBUMARTIST", ARTIST),
                ("ARTIST", ARTIST),
                ("TITLE", title),
                ("TRACKNUMBER", number.as_str()),
                ("TRACKTOTAL", "8"),
                ("YEAR", year),
                ("DATE", year),
            ];
            crate::testing::flac(&dir.join(format!("{n:02} - {title}.flac")), &tags);
        }
        let before: Vec<(PathBuf, Option<String>)> =
            audio(root).into_iter().map(|p| (p.clone(), album_of(&p))).collect();
        let result = (|| -> Result<(), String> {
            let batch = fix(root)?;
            let odd_name = format!("{other_year:02} - {}.flac", SONGS[other_year as usize - 1]);
            for (path, _) in &before {
                let moved = path.file_name().is_some_and(|n| n.to_string_lossy() == odd_name);
                if moved {
                    let now = audio(root).into_iter().find(|p| p.file_name() == path.file_name()).ok_or("gone")?;
                    if now.parent() == Some(dir.as_path()) {
                        return Err("the other year's track stayed".into());
                    }
                    if album_of(&now).as_deref() != Some("Glass Orchrd") {
                        return Err(format!("the other year's track now says {:?}", album_of(&now)));
                    }
                } else if album_of(path).as_deref() != Some("Glass Orchard") {
                    return Err(format!("{} says {:?}", path.display(), album_of(path)));
                }
            }
            let left: Vec<_> = health::scan(root)
                .findings
                .into_iter()
                .filter(|f| f.kind != health::Kind::MixedQuality)
                .map(|f| (f.kind, f.folders))
                .collect();
            if !left.is_empty() {
                return Err(format!("the library check still lists {left:?}"));
            }
            crate::tidy::undo(root, &batch).map_err(|e| e.to_string())?;
            let undone: Vec<(PathBuf, Option<String>)> =
                audio(root).into_iter().map(|p| (p.clone(), album_of(&p))).collect();
            if undone != before {
                return Err("Undo didn't put it back".into());
            }
            Ok(())
        })();
        if let Err(e) = result {
            failures.push(format!("{rights} right, track {other_year} from 2011: {e}"));
        }
    }
    report(&failures, variants.len());
}

/// Album names that differ only in case. In a folder named for the album, the track
/// spelling the folder's name exactly gives the spelling, and no such track changes.
/// With nothing in the folder's name to go by, the most tracks win; on a tie, mixed or
/// title case over all lower or all upper.
#[test]
fn case_only_differences_follow_the_folder_then_the_most_tracks() {
    // (folder named for it, the spellings in track order, what it ends as)
    let cases: [(bool, &[&str], &str); 9] = [
        (true, &["glass orchard", "glass orchard", "Glass Orchard", "Glass Orchard"], "Glass Orchard"),
        (
            true,
            &["glass orchard", "glass orchard", "glass orchard", "glass orchard", "glass orchard", "Glass Orchard"],
            "Glass Orchard",
        ),
        (
            true,
            &["Glass Orchard", "glass orchard", "glass orchard", "glass orchard", "glass orchard", "glass orchard"],
            "Glass Orchard",
        ),
        (true, &["GLASS ORCHARD", "GLASS ORCHARD", "GLASS ORCHARD", "Glass Orchard", "Glass Orchard"], "Glass Orchard"),
        (true, &["Glass orchard", "Glass orchard", "Glass orchard", "Glass Orchard"], "Glass Orchard"),
        (false, &["glass orchard", "glass orchard", "Glass Orchard", "Glass Orchard"], "Glass Orchard"),
        (false, &["GLASS ORCHARD", "Glass Orchard"], "Glass Orchard"),
        (
            false,
            &["glass orchard", "glass orchard", "glass orchard", "Glass Orchard", "Glass Orchard"],
            "glass orchard",
        ),
        (
            false,
            &["Glass Orchard", "Glass Orchard", "GLASS ORCHARD", "GLASS ORCHARD", "GLASS ORCHARD"],
            "GLASS ORCHARD",
        ),
    ];
    let mut failures = Vec::new();
    for (named, spellings, want) in cases {
        let tmp = TempDir::new().unwrap();
        let dir = if named { folder(tmp.path(), "Glass Orchard") } else { tmp.path().join(ARTIST).join("Unsorted") };
        for (n, album) in (1..).zip(spellings) {
            raw(&dir, n, album, YEAR, &[]);
        }
        if let Err(e) = ends_as(tmp.path(), want) {
            failures.push(format!("named {named}, {spellings:?}: {e}"));
        }
    }
    report(&failures, cases.len());
}
