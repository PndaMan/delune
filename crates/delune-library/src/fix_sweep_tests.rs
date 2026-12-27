//! Every fix the library check and Tags and covers offer, swept over many made-up
//! libraries of real tagged files. For each: a fix that says it worked leaves nothing for
//! a fresh check to find; a fix that can't be made (twice, on files changed, moved or
//! deleted since the check, read-only files, too big) changes nothing; and undo puts back
//! exactly what was there, however often it's asked.
//!
//! Every name here is made up.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::health::{self, FixError, Kind};
use crate::testing::flac_at;
use crate::{tagcheck, tidy, trash};

/// Made-up artists and albums, plain and awkward.
const NAMES: &[(&str, &str)] = &[
    ("Pale Orchard", "Lantern Weather"),
    ("Kaito Mirelle", "Söndag på Ön"),
    ("Ψ Collective", "Ωmega Δrift"),
    ("ゆめの森", "あさやけの歌"),
    ("Dot.Dot.", "Album... With Dots"),
    ("O'Neil & Sons", "Rock 'n' Roll #2"),
    ("Headphone Band 🎧", "Night 🌙 Drive"),
    ("Semi;Colon", "Percent 100% [Deluxe]"),
    ("Ünïcödé Ärtist", "Ça Fait Mal, Ñandú"),
    ("Long Name Ensemble Of The Very Long Name Society Orchestra", "An Album Whose Title Goes On And On And On"),
];

const TITLES: &[&str] = &[
    "Copper Bell",
    "Quiet Engine",
    "Señor Lighthouse",
    "Δέκα Βήματα",
    "夜の窓",
    "Hello, Goodbye?",
    "Rain & Rust",
    "Under 'Glass'",
    "Paper Moon (Interlude)",
    "Northbound",
    "Ember",
    "Saltwater",
];

fn title(n: usize) -> String {
    let base = TITLES[n % TITLES.len()];
    if n < TITLES.len() { base.to_owned() } else { format!("{base} {}", n / TITLES.len() + 1) }
}

/// A file name can't hold `/`.
fn file_safe(name: &str) -> String {
    name.replace('/', "_")
}

#[derive(Clone, Copy)]
struct Q(u64, u64);
const CD: Q = Q(16, 44_100);
const HI: Q = Q(24, 96_000);

fn track(dir: &Path, file: &str, n: usize, album: &str, album_artist: &str, date: &str, q: Q) {
    let title = title(n);
    let number = (n + 1).to_string();
    flac_at(
        &dir.join(file),
        &[
            ("ALBUM", album),
            ("ALBUMARTIST", album_artist),
            ("ARTIST", album_artist),
            ("TITLE", &title),
            ("TRACKNUMBER", &number),
            ("DATE", date),
        ],
        q.0,
        q.1,
    );
}

fn numbered(n: usize) -> String {
    format!("{:02} - {}.flac", n + 1, file_safe(&title(n)))
}

/// Everything in the library outside the trash, as something to compare: each track's
/// tags (rewriting tags back needn't give the same bytes), every other file's bytes.
fn state(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == trash::DIR || name.starts_with(".delune-") {
                continue;
            }
            let relative = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                out.insert(format!("{relative}/"), String::new());
                stack.push(path);
            } else if health::is_audio(&path) {
                let tags = crate::inspect::inspect(&path).map(|i| i.tags);
                let quality = crate::inspect::properties(&path).map(|(q, _)| q.to_string());
                out.insert(relative, format!("{:?} {:?} {:?}", tidy::identity(&path), tags, quality));
            } else {
                out.insert(relative, hex::encode(fs::read(&path).unwrap()));
            }
        }
    }
    out
}

/// Audio files anywhere under `dir`, the trash too.
fn audio_count(dir: &Path) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if health::is_audio(&path) {
                n += 1;
            }
        }
    }
    n
}

/// What a scenario made: the kind of finding it should give, and where.
struct Made {
    kind: Kind,
    /// Folders involved, library-relative.
    folders: Vec<String>,
    /// A track a fix acts on, library-relative, to change behind its back.
    victim: String,
    /// Where a track with nowhere to go ends up after the fix, library-relative: a fresh
    /// check still finds its folder a mixed album.
    stuck: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scenario {
    /// Some tracks twice in one folder, the extra copy worse.
    DuplicateTracks,
    /// One album over two folders, no track in both.
    Split,
    /// One album over two folders, a track in both at two qualities.
    SplitOverlap,
    /// The same album twice, the second worse.
    DuplicateAlbum,
    /// One folder, one track with another date.
    MixedRetag,
    /// One folder, one track of another album.
    MixedStray,
    /// One folder at two qualities: only flagged.
    MixedQuality,
    /// One folder, one track of another album that names no artist: it has nowhere to go.
    StrayNoArtist,
    /// One folder, one track of another album whose folder holds another edition.
    StrayTaken,
    /// One album over two folders, the kept one also holding a track of another album with nowhere to go.
    SplitStray,
    /// The same, the track with nowhere to go in the folder merged away.
    SplitStrayMoved,
    /// The same, the track with nowhere to go dated differently.
    SplitStrayDated,
    /// The same, the track naming the album's artist as its album artist: it has a folder to go to.
    SplitStrayHome,
    /// One folder, a track with another date and one of another album with nowhere to go.
    RetagStuck,
}

const SCENARIOS: &[Scenario] = &[
    Scenario::DuplicateTracks,
    Scenario::Split,
    Scenario::SplitOverlap,
    Scenario::DuplicateAlbum,
    Scenario::MixedRetag,
    Scenario::MixedStray,
    Scenario::MixedQuality,
];

#[allow(clippy::too_many_lines, reason = "one arm per scenario")]
fn make(root: &Path, scenario: Scenario, (artist, album): (&str, &str), size: usize) -> Made {
    let artist_dir = file_safe(artist);
    let album_dir = file_safe(album);
    let main = format!("{artist_dir}/{album_dir}");
    let dir = root.join(&main);
    let size = size.max(2);
    match scenario {
        Scenario::DuplicateTracks => {
            for n in 0..size {
                track(&dir, &numbered(n), n, album, artist, "2020", HI);
            }
            for n in 0..size.div_ceil(2) {
                track(&dir, &format!("{}.flac", file_safe(&title(n))), n, album, artist, "2020", CD);
            }
            Made {
                kind: Kind::DuplicateTracks,
                folders: vec![main],
                victim: format!("{artist_dir}/{album_dir}/{}", numbered(0)),
                stuck: None,
            }
        }
        Scenario::Split | Scenario::SplitOverlap => {
            let other = format!("{artist_dir}./{album_dir} (2020)");
            let half = size / 2;
            for n in 0..size {
                let (to, q) = if n < half { (&main, HI) } else { (&other, HI) };
                track(&root.join(to), &numbered(n), n, album, artist, "2020", q);
            }
            if scenario == Scenario::SplitOverlap {
                track(&root.join(&other), &numbered(0), 0, album, artist, "2020", CD);
            }
            // The fuller folder is kept: the second half holds at least as many.
            Made {
                kind: Kind::SplitAlbum,
                folders: vec![other.clone(), main],
                victim: format!("{other}/{}", numbered(size - 1)),
                stuck: None,
            }
        }
        Scenario::DuplicateAlbum => {
            let other = format!("{artist_dir}/{album_dir} [CD]");
            for n in 0..size {
                track(&dir, &numbered(n), n, album, artist, "2020", HI);
                track(&root.join(&other), &numbered(n), n, album, artist, "2020", CD);
            }
            Made {
                kind: Kind::DuplicateAlbum,
                folders: vec![main, other.clone()],
                victim: format!("{other}/{}", numbered(0)),
                stuck: None,
            }
        }
        Scenario::MixedRetag => {
            for n in 0..size {
                let date = if n == size - 1 { "2019" } else { "2020" };
                track(&dir, &numbered(n), n, album, artist, date, HI);
            }
            Made {
                kind: Kind::MixedAlbum,
                folders: vec![main.clone()],
                victim: format!("{main}/{}", numbered(size - 1)),
                stuck: None,
            }
        }
        Scenario::MixedStray => {
            for n in 0..size {
                let on = if n == size - 1 { "A Different Record" } else { album };
                track(&dir, &numbered(n), n, on, artist, "2020", HI);
            }
            Made {
                kind: Kind::MixedAlbum,
                folders: vec![main.clone()],
                victim: format!("{main}/{}", numbered(size - 1)),
                stuck: None,
            }
        }
        Scenario::StrayNoArtist | Scenario::StrayTaken => {
            for n in 0..size - 1 {
                track(&dir, &numbered(n), n, album, artist, "2020", HI);
            }
            let stray = numbered(size - 1);
            if scenario == Scenario::StrayNoArtist {
                flac_at(
                    &dir.join(&stray),
                    &[("ALBUM", "A Different Record"), ("TITLE", "Lost"), ("DATE", "2020")],
                    24,
                    96_000,
                );
            } else {
                track(&dir, &stray, size - 1, "A Different Record", artist, "2020", HI);
                let taken = root.join(format!("{artist_dir}/A Different Record"));
                track(&taken, &numbered(0), 0, "A Different Record", artist, "1990", HI);
            }
            Made { kind: Kind::MixedAlbum, folders: vec![main.clone()], victim: format!("{main}/{stray}"), stuck: None }
        }
        Scenario::SplitStray | Scenario::SplitStrayMoved | Scenario::SplitStrayDated | Scenario::SplitStrayHome => {
            let other = format!("{artist_dir}./{album_dir} (2020)");
            // The fuller folder is kept: `other`, either way.
            let into_main = 2;
            let size = size.max(6);
            for n in 0..size {
                let to = if n < size - into_main { &other } else { &main };
                track(&root.join(to), &numbered(n), n, album, artist, "2020", HI);
            }
            let lost = "50 - Lost.flac";
            let from = if matches!(scenario, Scenario::SplitStray | Scenario::SplitStrayHome) { &other } else { &main };
            let date = if scenario == Scenario::SplitStrayDated { "1999" } else { "2020" };
            let mut tags = vec![("ALBUM", "A Different Record"), ("TITLE", "Lost"), ("DATE", date)];
            if scenario == Scenario::SplitStrayHome {
                tags.push(("ALBUMARTIST", artist));
            }
            flac_at(&root.join(from).join(lost), &tags, 24, 96_000);
            Made {
                kind: Kind::SplitAlbum,
                folders: vec![other.clone(), main.clone()],
                victim: format!("{other}/{}", numbered(0)),
                stuck: (scenario != Scenario::SplitStrayHome).then(|| format!("{other}/{lost}")),
            }
        }
        Scenario::RetagStuck => {
            for n in 0..size {
                let date = if n == size - 1 { "2019" } else { "2020" };
                track(&dir, &numbered(n), n, album, artist, date, HI);
            }
            let lost = "50 - Lost.flac";
            let tags = [("ALBUM", "A Different Record"), ("TITLE", "Lost"), ("DATE", "2020")];
            flac_at(&dir.join(lost), &tags, 24, 96_000);
            Made {
                kind: Kind::MixedAlbum,
                folders: vec![main.clone()],
                victim: format!("{main}/{}", numbered(size - 1)),
                stuck: Some(format!("{main}/{lost}")),
            }
        }
        Scenario::MixedQuality => {
            for n in 0..size {
                let q = if n == 0 { CD } else { HI };
                track(&dir, &numbered(n), n, album, artist, "2020", q);
            }
            Made {
                kind: Kind::MixedQuality,
                folders: vec![main.clone()],
                victim: format!("{main}/{}", numbered(0)),
                stuck: None,
            }
        }
    }
}

fn found(scan: &health::Scan, made: &Made) -> Option<health::Finding> {
    let mut wanted = made.folders.clone();
    wanted.sort();
    scan.findings
        .iter()
        .find(|f| {
            let mut folders = f.folders.clone();
            folders.sort();
            f.kind == made.kind && folders == wanted
        })
        .cloned()
}

/// Findings a fresh scan still has, other than flags.
fn fixable(scan: &health::Scan) -> Vec<String> {
    scan.findings
        .iter()
        .filter(|f| f.kind != Kind::MixedQuality)
        .map(|f| format!("{:?} {:?}", f.kind, f.folders))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Once,
    Twice,
    Modified,
    Deleted,
    Renamed,
    Added,
    FolderGone,
    Undo,
    UndoTwice,
    UndoAfterChange,
}

const MODES: &[Mode] = &[
    Mode::Once,
    Mode::Twice,
    Mode::Modified,
    Mode::Deleted,
    Mode::Renamed,
    Mode::Added,
    Mode::FolderGone,
    Mode::Undo,
    Mode::UndoTwice,
    Mode::UndoAfterChange,
];

/// Run one case; `Err` says what went wrong.
#[allow(clippy::too_many_lines, clippy::similar_names, reason = "one case for each mode, side by side")]
fn case(scenario: Scenario, artist_album: (&str, &str), size: usize, mode: Mode) -> Result<(), String> {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    // A tidy neighbour the fix must never touch.
    for n in 0..3 {
        track(&root.join("Bystander/Calm Record"), &numbered(n), n, "Calm Record", "Bystander", "2001", HI);
    }
    let made = make(root, scenario, artist_album, size);
    let scan = health::scan(root);
    let Some(finding) = found(&scan, &made) else {
        return Err(format!(
            "not found; the scan has {:?}",
            scan.findings.iter().map(|f| (f.kind, &f.folders)).collect::<Vec<_>>()
        ));
    };
    let extra = fixable(&scan).len() - usize::from(made.kind != Kind::MixedQuality);
    if extra != 0 {
        return Err(format!("more found than made: {:?}", fixable(&scan)));
    }
    let neighbour = state(&root.join("Bystander"));
    let before = state(root);
    let tracks = audio_count(root);

    if matches!(scenario, Scenario::StrayNoArtist | Scenario::StrayTaken) && !stale_mode(mode) {
        // Nothing it could do would make it one album: refused, nothing changed.
        return match health::fix(root, &finding) {
            Err(FixError::Stuck(stuck)) if stuck == [made.victim.clone()] && state(root) == before => Ok(()),
            other => Err(format!("a stray with nowhere to go: {other:?}")),
        };
    }
    if made.kind == Kind::MixedQuality {
        // Only flagged, whatever else happens.
        if !matches!(health::fix(root, &finding), Err(FixError::FlagOnly)) {
            return Err("a flag was fixed".into());
        }
        if state(root) != before || !trash::batches(root).is_empty() {
            return Err("a flag changed the library".into());
        }
        return Ok(());
    }

    let victim = root.join(&made.victim);
    let stale = match mode {
        Mode::Modified => {
            let mut bytes = fs::read(&victim).unwrap();
            bytes.extend_from_slice(b"\0\0\0\0");
            fs::write(&victim, bytes).unwrap();
            true
        }
        Mode::Deleted => {
            fs::remove_file(&victim).unwrap();
            true
        }
        Mode::Renamed => {
            fs::rename(&victim, victim.with_file_name("99 - Renamed Since.flac")).unwrap();
            true
        }
        Mode::Added => {
            track(victim.parent().unwrap(), "98 - Arrived Since.flac", 40, "Something Else", "Someone", "1999", CD);
            true
        }
        Mode::FolderGone => {
            let folder = root.join(made.folders.last().unwrap());
            fs::rename(&folder, root.join(format!("moved-away-{}", folder.file_name().unwrap().to_string_lossy())))
                .unwrap();
            true
        }
        _ => false,
    };
    if stale {
        let now = state(root);
        return match health::fix(root, &finding) {
            Err(FixError::Changed) if state(root) == now && trash::batches(root).is_empty() => Ok(()),
            Err(FixError::Changed) => Err("refused, but the library changed".into()),
            other => Err(format!("a stale finding was fixed: {other:?}")),
        };
    }

    let fixed = health::fix(root, &finding).map_err(|e| format!("fix failed: {e}"))?;
    let after = health::scan(root);
    // What's stuck is still found, as a mixed album of its own folder; nothing else is.
    let leftover: Vec<String> = made
        .stuck
        .iter()
        .map(|p| format!("{:?} {:?}", Kind::MixedAlbum, [Path::new(p).parent().unwrap().to_string_lossy()]))
        .collect();
    if fixable(&after) != leftover {
        return Err(format!("fixed, but a fresh scan finds {:?}, not {leftover:?}", fixable(&after)));
    }
    // Split albums agrees: it's one album there too.
    let still: Vec<_> = crate::splits::scan(root)
        .findings
        .into_iter()
        .filter(|f| f.folders.iter().any(|d| made.folders.contains(d)))
        .map(|f| (f.folders, f.pieces, f.blocked))
        .collect();
    if !still.is_empty() {
        return Err(format!("fixed, but Split albums still lists {still:?}"));
    }
    if fixed.stuck != made.stuck.iter().cloned().collect::<Vec<_>>() {
        return Err(format!("stuck: {:?}, not {:?}", fixed.stuck, made.stuck));
    }
    if fixed.settles(made.kind) != (made.kind == Kind::SplitAlbum || made.stuck.is_none()) {
        return Err(format!("settles {}, for {:?}", fixed.settles(made.kind), made.kind));
    }
    if audio_count(root) != tracks {
        return Err(format!("{} tracks before, {} after (trash included)", tracks, audio_count(root)));
    }
    if state(&root.join("Bystander")) != neighbour {
        return Err("the fix touched another album".into());
    }
    let batches = trash::batches(root);
    if batches.len() != 1 || batches[0].id != fixed.batch || batches[0].label.is_none() {
        return Err(format!("not one labelled batch: {batches:?}"));
    }
    let fixed_state = state(root);
    match mode {
        Mode::Once => Ok(()),
        Mode::Twice => match health::fix(root, &finding) {
            Err(FixError::Changed) if state(root) == fixed_state => Ok(()),
            other => Err(format!("fixed twice: {other:?}")),
        },
        Mode::Undo | Mode::UndoTwice => {
            let left = tidy::undo(root, &fixed.batch).map_err(|e| e.to_string())?;
            if !left.is_empty() {
                return Err(format!("undo left {left:?}"));
            }
            if state(root) != before {
                return Err(format!("undo didn't put it back:\n{}", diff(&before, &state(root))));
            }
            if mode == Mode::UndoTwice {
                let again = tidy::undo(root, &fixed.batch).map_err(|e| e.to_string())?;
                if !again.is_empty() || state(root) != before {
                    return Err(format!("a second undo changed things or left {again:?}"));
                }
            }
            let rescan = health::scan(root);
            if found(&rescan, &made).is_none() {
                return Err("after undo, a fresh scan doesn't find it again".into());
            }
            if !trash::batches(root).is_empty() {
                return Err("an undone batch is still listed".into());
            }
            Ok(())
        }
        Mode::UndoAfterChange => {
            // Someone puts a file of their own where a removed or moved one was.
            let taken = batches[0]
                .changes
                .iter()
                .find(|c| (c.kind == "removed" || c.kind == "moved") && !root.join(&c.path).exists())
                .map(|c| (c.path.clone(), c.to.clone().unwrap_or_else(|| c.path.clone())));
            let Some((taken, stays)) = taken else {
                // Only tags changed: someone renames a track the fix retagged.
                return Ok(());
            };
            let path = root.join(&taken);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"someone's own file").unwrap();
            let left = tidy::undo(root, &fixed.batch).map_err(|e| e.to_string())?;
            if !left.contains(&stays) {
                return Err(format!("undo didn't say {stays} stayed: {left:?}"));
            }
            if fs::read(&path).unwrap() != b"someone's own file" {
                return Err("undo replaced someone's own file".into());
            }
            if audio_count(root) != tracks + 1 {
                return Err(format!("a track was lost: {} of {}", audio_count(root), tracks + 1));
            }
            // What couldn't go back can still be undone later.
            if trash::batches(root).iter().all(|b| b.id != fixed.batch) {
                return Err("what couldn't go back left Recent changes".into());
            }
            Ok(())
        }
        _ => unreachable!(),
    }
}

fn stale_mode(mode: Mode) -> bool {
    matches!(mode, Mode::Modified | Mode::Deleted | Mode::Renamed | Mode::Added | Mode::FolderGone)
}

fn diff(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> String {
    let mut out = Vec::new();
    for (k, v) in a {
        match b.get(k) {
            None => out.push(format!("- {k}")),
            Some(w) if w != v => out.push(format!("~ {k}\n    {v}\n    {w}")),
            _ => {}
        }
    }
    for k in b.keys().filter(|k| !a.contains_key(*k)) {
        out.push(format!("+ {k}"));
    }
    out.join("\n")
}

fn sweep(scenarios: &[Scenario], sizes: &[usize], modes: &[Mode]) {
    let mut failures = Vec::new();
    let mut ran = 0;
    for &scenario in scenarios {
        for (i, &names) in NAMES.iter().enumerate() {
            for &size in sizes {
                for &mode in modes {
                    // Every name with the whole set of modes would be slow; each name gets most of them.
                    if (i + size) % 3 == 0 && matches!(mode, Mode::Renamed | Mode::Added) {
                        continue;
                    }
                    ran += 1;
                    if let Err(why) = case(scenario, names, size, mode) {
                        failures.push(format!("{scenario:?} {names:?} {size} tracks, {mode:?}: {why}"));
                    }
                }
            }
        }
    }
    assert!(ran > 0);
    assert!(failures.is_empty(), "{} of {ran} cases failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn tracks_held_twice() {
    sweep(&[Scenario::DuplicateTracks], &[2, 5], MODES);
}

#[test]
fn albums_in_two_folders() {
    sweep(&[Scenario::Split, Scenario::SplitOverlap], &[2, 5], MODES);
}

#[test]
fn albums_held_twice() {
    sweep(&[Scenario::DuplicateAlbum], &[2, 4], MODES);
}

#[test]
fn albums_whose_tracks_disagree() {
    sweep(&[Scenario::MixedRetag, Scenario::MixedStray], &[3, 5], MODES);
}

#[test]
fn a_track_of_another_album_with_nowhere_to_go_is_never_called_fixed() {
    sweep(&[Scenario::StrayNoArtist, Scenario::StrayTaken], &[3, 5], MODES);
}

/// An album over two folders with a track of another album that can't move: the rest is merged, and the stuck one
/// stays found as a mixed album of its own.
#[test]
fn a_split_album_with_a_track_that_cant_move_is_merged_around_it() {
    sweep(
        &[
            Scenario::SplitStray,
            Scenario::SplitStrayMoved,
            Scenario::SplitStrayDated,
            Scenario::SplitStrayHome,
            Scenario::RetagStuck,
        ],
        &[6, 7],
        MODES,
    );
}

#[test]
fn albums_at_two_qualities_are_only_ever_flagged() {
    sweep(&[Scenario::MixedQuality], &[2, 4], &[Mode::Once]);
}

#[test]
fn very_large_albums_fix_whole_and_too_large_ones_are_refused() {
    for (scenario, size) in [(Scenario::Split, 160), (Scenario::DuplicateTracks, 120), (Scenario::MixedRetag, 150)] {
        for mode in [Mode::Once, Mode::Undo] {
            case(scenario, NAMES[1], size, mode).unwrap_or_else(|why| panic!("{scenario:?} {size} {mode:?}: {why}"));
        }
    }
    // Past the limit: refused, nothing changed.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let made = make(root, Scenario::DuplicateAlbum, NAMES[0], health::MAX_FIX_FILES + 1);
    let finding = found(&health::scan(root), &made).expect("found");
    let before = state(root);
    assert!(matches!(health::fix(root, &finding), Err(FixError::TooBig(_))));
    assert_eq!(state(root), before);
    assert!(trash::batches(root).is_empty());
}

/// Tidy all: every kind of finding in one library, fixed into one batch in the order the
/// scan gives them, as the server does.
#[test]
fn tidy_all_over_mixed_findings_clears_them_and_one_undo_puts_them_back() {
    let mut failures = Vec::new();
    for shift in 0..NAMES.len() {
        for size in [2, 4] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let mut leftover = Vec::new();
            let all = SCENARIOS.iter().chain(&[
                Scenario::SplitStray,
                Scenario::SplitStrayMoved,
                Scenario::SplitStrayDated,
                Scenario::SplitStrayHome,
                Scenario::RetagStuck,
            ]);
            for (n, &scenario) in all.enumerate() {
                let (artist, album) = NAMES[(shift + n) % NAMES.len()];
                // Each scenario its own artist, so their folders never meet.
                let artist = format!("{artist} {n}");
                let made = make(root, scenario, (&artist, album), size);
                leftover.extend(made.stuck.map(|p| {
                    format!("{:?} {:?}", Kind::MixedAlbum, [Path::new(&p).parent().unwrap().to_string_lossy()])
                }));
            }
            leftover.sort();
            let before = state(root);
            let scan = health::scan(root);
            let batch = trash::batch_name();
            let mut fixed = 0;
            for finding in scan.findings.iter().filter(|f| f.kind != Kind::MixedQuality) {
                match health::fix_in(root, finding, &batch, false) {
                    Ok(_) => fixed += 1,
                    Err(e) => failures.push(format!("{shift}/{size}: {:?} {:?}: {e}", finding.kind, finding.folders)),
                }
            }
            let after = health::scan(root);
            let mut still = fixable(&after);
            still.sort();
            if still != leftover {
                failures.push(format!("{shift}/{size}: {fixed} fixed, still found {still:?}, not {leftover:?}"));
            }
            if after.findings.iter().filter(|f| f.kind == Kind::MixedQuality).count() != 1 {
                failures.push(format!("{shift}/{size}: the flag went"));
            }
            let left = tidy::undo(root, &batch).unwrap();
            if !left.is_empty() || state(root) != before {
                failures.push(format!("{shift}/{size}: one undo left {left:?}:\n{}", diff(&before, &state(root))));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Whether this process can write where it was told it can't (root can): read-only
/// cases mean nothing then.
fn ignores_permissions(root: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    let probe = root.join("probe");
    fs::create_dir_all(&probe).unwrap();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o555)).unwrap();
    let wrote = fs::write(probe.join("x"), b"x").is_ok();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&probe).unwrap();
    wrote
}

fn read_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if path.is_dir() { 0o555 } else { 0o444 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn writable_again(root: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            if entry.path().is_dir() {
                stack.push(entry.path());
            } else {
                let _ = fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o644));
            }
        }
    }
}

/// A fix that can't write part way says so and leaves the library as it was.
#[test]
fn a_fix_that_fails_part_way_changes_nothing() {
    let probe = tempfile::tempdir().unwrap();
    if ignores_permissions(probe.path()) {
        return;
    }
    let mut failures = Vec::new();
    let mut ran = 0;
    for &names in NAMES {
        for size in [3, 6] {
            // (scenario, what's made read-only)
            for (scenario, lock_folder) in [
                (Scenario::DuplicateTracks, true),
                (Scenario::Split, true),
                (Scenario::DuplicateAlbum, true),
                (Scenario::MixedStray, true),
                (Scenario::MixedRetag, false),
            ] {
                ran += 1;
                let tmp = tempfile::tempdir().unwrap();
                let root = tmp.path();
                let made = make(root, scenario, names, size);
                let finding = found(&health::scan(root), &made).expect("found");
                let before = state(root);
                let victim = root.join(&made.victim);
                // The last folder (the one a fix empties) or the track a retag rewrites.
                let locked = if lock_folder { root.join(made.folders.last().unwrap()) } else { victim };
                read_only(&locked);
                let result = health::fix(root, &finding);
                writable_again(root);
                let now = state(root);
                match result {
                    Err(FixError::Io(_)) if now == before => {}
                    Err(FixError::Io(e)) => {
                        failures.push(format!(
                            "{scenario:?} {names:?} {size}: failed ({e}) but changed:\n{}",
                            diff(&before, &now)
                        ));
                    }
                    other => failures.push(format!("{scenario:?} {names:?} {size}: {other:?}")),
                }
                if !trash::batches(root).is_empty() {
                    failures.push(format!("{scenario:?} {names:?} {size}: a failed fix is in Recent changes"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of {ran}:\n{}", failures.len(), failures.join("\n"));
}

// MARK: Tags and covers

fn png(side: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend_from_slice(&side.to_be_bytes());
    bytes.extend_from_slice(&side.to_be_bytes());
    bytes.extend_from_slice(b"made-up image body");
    bytes
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TagCase {
    /// No year on any track.
    NoYear,
    /// Tracks called "Track 3".
    Placeholders,
    /// No album artist and the tracks' artists differ.
    NoAlbumArtist,
    /// No cover at all.
    NoCover,
    /// A cover too small.
    SmallCover,
    /// All of it at once.
    Everything,
}

const TAG_CASES: &[TagCase] = &[
    TagCase::NoYear,
    TagCase::Placeholders,
    TagCase::NoAlbumArtist,
    TagCase::NoCover,
    TagCase::SmallCover,
    TagCase::Everything,
];

/// An album with the `case`'s problem, and the fix Deezer would offer for it.
fn untagged(
    root: &Path,
    case: TagCase,
    (artist, album): (&str, &str),
    size: usize,
) -> (PathBuf, Vec<tagcheck::Change>, Option<Vec<u8>>) {
    let folder = format!("{}/{}", file_safe(artist), file_safe(album));
    let dir = root.join(&folder);
    let all = case == TagCase::Everything;
    let mut changes = Vec::new();
    for n in 0..size {
        let placeholder = (all || case == TagCase::Placeholders) && n % 2 == 1;
        let name = if placeholder { format!("{:02} - Track {:02}.flac", n + 1, n + 1) } else { numbered(n) };
        let shown_title = if placeholder { format!("Track {:02}", n + 1) } else { title(n) };
        let number = (n + 1).to_string();
        let guest = format!("{artist} feat. Guest {n}");
        let mut tags = vec![("ALBUM", album), ("TITLE", shown_title.as_str()), ("TRACKNUMBER", number.as_str())];
        if all || case == TagCase::NoAlbumArtist {
            tags.push(("ARTIST", if n == 0 { artist } else { guest.as_str() }));
        } else {
            tags.extend([("ARTIST", artist), ("ALBUMARTIST", artist)]);
        }
        if !(all || case == TagCase::NoYear) {
            tags.push(("DATE", "2011"));
        }
        flac_at(&dir.join(&name), &tags, 16, 44_100);
        if placeholder {
            changes.push(tagcheck::Change::Title(format!("{folder}/{name}"), title(n)));
        }
    }
    if all || case == TagCase::NoYear {
        changes.push(tagcheck::Change::Year("2011".into()));
    }
    if all || case == TagCase::NoAlbumArtist {
        changes.push(tagcheck::Change::AlbumArtist(artist.to_owned()));
    }
    let cover = match case {
        TagCase::NoCover | TagCase::Everything => Some(png(1000)),
        TagCase::SmallCover => {
            fs::write(dir.join("folder.png"), png(120)).unwrap();
            Some(png(1200))
        }
        _ => None,
    };
    if cover.is_none() {
        fs::write(dir.join("cover.png"), png(800)).unwrap();
    }
    (dir, changes, cover)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TagMode {
    Once,
    Twice,
    Modified,
    Deleted,
    Renamed,
    CoverChanged,
    Undo,
    UndoTwice,
    UndoAfterRetag,
    ReadOnlyTrack,
}

const TAG_MODES: &[TagMode] = &[
    TagMode::Once,
    TagMode::Twice,
    TagMode::Modified,
    TagMode::Deleted,
    TagMode::Renamed,
    TagMode::CoverChanged,
    TagMode::Undo,
    TagMode::UndoTwice,
    TagMode::UndoAfterRetag,
    TagMode::ReadOnlyTrack,
];

/// Apply as the server does: a fix that fails is undone whole.
fn apply(
    root: &Path,
    album: &tagcheck::Album,
    changes: &[tagcheck::Change],
    cover: Option<&[u8]>,
    batch: &str,
) -> Result<tagcheck::Applied, tagcheck::ApplyError> {
    let result = tagcheck::apply(root, album, changes, cover.map(|c| (c, "png")), batch);
    if result.is_err() {
        let _ = tidy::undo(root, batch);
    }
    result
}

#[allow(clippy::too_many_lines, reason = "one case for each mode, side by side")]
fn tag_case(case: TagCase, names: (&str, &str), size: usize, mode: TagMode) -> Result<(), String> {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, changes, cover) = untagged(root, case, names, size);
    let (_, found) = tagcheck::survey(root);
    let [album] = found.as_slice() else { return Err(format!("found {found:?}")) };
    if !album.needs_anything() {
        return Err("nothing to fix".into());
    }
    let first_track = root.join(&album.tracks[0].file);
    let stale = match mode {
        TagMode::Modified => {
            let mut bytes = fs::read(&first_track).unwrap();
            bytes.extend_from_slice(b"\0\0");
            fs::write(&first_track, bytes).unwrap();
            true
        }
        TagMode::Deleted => {
            fs::remove_file(&first_track).unwrap();
            true
        }
        TagMode::Renamed => {
            fs::rename(&first_track, dir.join("77 - Renamed Since.flac")).unwrap();
            true
        }
        TagMode::CoverChanged => {
            fs::write(dir.join("cover.jpg"), b"\xff\xd8 someone's own cover").unwrap();
            true
        }
        _ => false,
    };
    let before = state(root);
    let batch = trash::batch_name();
    if stale {
        return match apply(root, album, &changes, cover.as_deref(), &batch) {
            Err(tagcheck::ApplyError::Changed) if state(root) == before => Ok(()),
            other => Err(format!("a stale album was changed: {other:?}")),
        };
    }
    if mode == TagMode::ReadOnlyTrack {
        if ignores_permissions(root) {
            return Ok(());
        }
        // A track a fix must retag can't be written.
        let target = changes
            .iter()
            .find_map(|c| match c {
                tagcheck::Change::Title(file, _) => Some(root.join(file)),
                _ => None,
            })
            .unwrap_or_else(|| first_track.clone());
        if changes.is_empty() {
            // Only a cover: the folder can't take a new file.
            read_only(&dir);
        } else {
            read_only(&target);
        }
        let result = apply(root, album, &changes, cover.as_deref(), &batch);
        writable_again(root);
        return match result {
            Err(tagcheck::ApplyError::Io(_)) if state(root) == before => Ok(()),
            Err(tagcheck::ApplyError::Io(e)) => {
                Err(format!("failed ({e}), but changed:\n{}", diff(&before, &state(root))))
            }
            other => Err(format!("a fix that couldn't write said {other:?}")),
        };
    }
    let applied = apply(root, album, &changes, cover.as_deref(), &batch).map_err(|e| e.to_string())?;
    if applied.cover != cover.is_some() {
        return Err(format!("cover {applied:?}"));
    }
    // A fresh look finds nothing left to fix.
    let again = tagcheck::look(root, &dir).ok_or("the album went")?;
    if again.needs_anything() {
        return Err(format!("fixed, but a fresh look still needs {again:?}"));
    }
    let fixed_state = state(root);
    match mode {
        TagMode::Once => Ok(()),
        TagMode::Twice => match apply(root, album, &changes, cover.as_deref(), &trash::batch_name()) {
            Err(tagcheck::ApplyError::Changed) if state(root) == fixed_state => Ok(()),
            other => Err(format!("fixed twice: {other:?}")),
        },
        TagMode::Undo | TagMode::UndoTwice => {
            let left = tidy::undo(root, &batch).map_err(|e| e.to_string())?;
            if !left.is_empty() || state(root) != before {
                return Err(format!("undo left {left:?}:\n{}", diff(&before, &state(root))));
            }
            if mode == TagMode::UndoTwice {
                let left = tidy::undo(root, &batch).map_err(|e| e.to_string())?;
                if !left.is_empty() || state(root) != before {
                    return Err(format!("a second undo left {left:?}:\n{}", diff(&before, &state(root))));
                }
            }
            let back = tagcheck::look(root, &dir).ok_or("gone after undo")?;
            if !back.needs_anything() {
                return Err("after undo the album doesn't need its fix again".into());
            }
            Ok(())
        }
        TagMode::UndoAfterRetag => {
            // Someone moves a retagged track after the fix, then undoes it: nothing is lost.
            let moved = changes.iter().find_map(|c| match c {
                tagcheck::Change::Title(file, _) => Some(root.join(file)),
                _ => None,
            });
            if let Some(moved) = moved {
                fs::rename(&moved, dir.join("66 - Moved After.flac")).unwrap();
            }
            let tracks = audio_count(root);
            tidy::undo(root, &batch).map_err(|e| e.to_string())?;
            if audio_count(root) != tracks {
                return Err("undo after a move lost a track".into());
            }
            Ok(())
        }
        _ => unreachable!(),
    }
}

#[test]
fn tags_and_covers_fixes() {
    let mut failures = Vec::new();
    let mut ran = 0;
    for &case in TAG_CASES {
        for &names in NAMES {
            for size in [2, 5] {
                for &mode in TAG_MODES {
                    ran += 1;
                    if let Err(why) = tag_case(case, names, size, mode) {
                        failures.push(format!("{case:?} {names:?} {size}, {mode:?}: {why}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of {ran} cases failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn a_large_album_gets_its_tags_fixed_whole() {
    tag_case(TagCase::Everything, NAMES[3], 120, TagMode::Undo).unwrap();
}
