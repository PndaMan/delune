//! Checking the library's shape: albums split over several folders, and tracks that
//! are in an album twice. Fixes never delete: what goes away moves to the library's
//! trash (see [`crate::trash`]), and a whole fix can be undone.
//!
//! A scan only reads folder listings (not tags), so it stays quick on a network share.
//! Each finding carries an id made from the files it's about (names, sizes and change
//! times); a fix scans those folders again and refuses if the id no longer matches,
//! so it never acts on a library that changed since you looked.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::merge::{album_key, artist_key, title_key};
use crate::trash;

const AUDIO: &[&str] = &["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape"];

/// The most files one fix may move. A fix bigger than this is almost certainly a
/// mistake in what was found, not a real album.
pub const MAX_FIX_FILES: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// One album in several folders (often under different spellings of the artist).
    SplitAlbum,
    /// The same track more than once in one folder.
    DuplicateTracks,
    /// One folder whose tracks disagree on which album they're on, or hold another
    /// album's tracks, so players show it as several albums.
    MixedAlbum,
    /// One album whole in several folders: the first has every track the others have,
    /// at least as good, so the others can go.
    DuplicateAlbum,
    /// One folder whose tracks aren't all one quality (see
    /// [`crate::album_check::same_quality`]). Only flagged: nothing here fixes it.
    MixedQuality,
}

/// One copy of a duplicate album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    /// Library-relative.
    pub folder: String,
    /// Its worst track's quality.
    pub quality: Option<delune_core::Quality>,
    pub tracks: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    /// Stays the same while the same folders are involved, whatever happens to the
    /// files in them, so a finding can be ignored for good.
    pub key: String,
    pub kind: Kind,
    /// Library-relative folders involved; for a split album, the one kept comes first.
    pub folders: Vec<String>,
    /// For duplicate tracks: the copies, grouped by track.
    pub duplicates: Vec<Vec<String>>,
    /// How many audio files a fix would move, retag or put in the trash.
    pub files: usize,
    /// For a mixed album: the album its tracks are made to agree on.
    #[serde(default)]
    pub album: Option<crate::tidy::Look>,
    /// For a duplicate album: each copy, the one kept first. For mixed quality: each
    /// quality its tracks are at, the most tracks first.
    #[serde(default)]
    pub copies: Vec<Copy>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub albums: usize,
    pub tracks: usize,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixed {
    /// Files moved into the kept folder.
    pub moved: usize,
    /// Files put in the trash.
    pub trashed: usize,
    /// Files whose album tags were made to agree.
    #[serde(default)]
    pub retagged: usize,
    /// The trash batch that undoes this fix.
    pub batch: String,
}

#[derive(Debug, thiserror::Error)]
pub enum FixError {
    #[error("The library changed since it was checked. Check again first.")]
    Changed,
    #[error("That would move {0} files, more than one fix is allowed to.")]
    TooBig(usize),
    #[error("Nothing here changes it. Get a better copy instead.")]
    FlagOnly,
    #[error("{0}")]
    Io(#[from] io::Error),
}

pub(crate) fn is_audio(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_audio(p))
        .filter(|p| !p.file_name().and_then(|n| n.to_str()).is_some_and(hidden))
        .collect();
    files.sort();
    files
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn track_key(path: &Path) -> String {
    title_key(&crate::import::parse_file_name(path).1)
}

/// The disc a track is on, from its tags (1 when it doesn't say).
fn disc_of(path: &Path) -> u32 {
    crate::album_tags::read(path).ok().and_then(|r| r.disc).unwrap_or(1).max(1)
}

/// A track's place in an album for telling copies apart: its disc and its title. The
/// same title on two discs (a box set's live disc) is two tracks.
fn place_key(path: &Path) -> String {
    let key = track_key(path);
    if key.len() < 2 { String::new() } else { format!("{}:{key}", disc_of(path)) }
}

/// Album folders: `<artist>/<album>` directories holding audio, skipping hidden ones.
fn album_dirs(root: &Path) -> Vec<(String, String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(artists) = fs::read_dir(root) else { return out };
    for artist in artists.flatten() {
        let artist_name = artist.file_name().to_string_lossy().into_owned();
        if hidden(&artist_name) || !artist.path().is_dir() {
            continue;
        }
        let Ok(albums) = fs::read_dir(artist.path()) else { continue };
        for album in albums.flatten() {
            let album_name = album.file_name().to_string_lossy().into_owned();
            if hidden(&album_name) || !album.path().is_dir() {
                continue;
            }
            out.push((artist_name.clone(), album_name, album.path()));
        }
    }
    out.sort_by(|a, b| a.2.cmp(&b.2));
    out
}

/// An id for a set of files: changes when any of them is added, removed or modified.
fn fingerprint(kind: Kind, folders: &[PathBuf]) -> String {
    let mut hash = Sha256::new();
    hash.update(format!("{kind:?}"));
    for dir in folders {
        hash.update(dir.to_string_lossy().as_bytes());
        for file in audio_files(dir) {
            let meta = fs::metadata(&file).ok();
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            hash.update(file.to_string_lossy().as_bytes());
            hash.update(meta.map_or(0, |m| m.len()).to_le_bytes());
            hash.update(modified.to_le_bytes());
        }
    }
    hex::encode(&hash.finalize()[..12])
}

fn key_of(kind: Kind, folders: &[String]) -> String {
    let mut sorted = folders.to_vec();
    sorted.sort();
    format!("{kind:?}:{}", sorted.join("\u{1f}"))
}

/// A track's whole title, brackets and all: in one folder, "Pigstep (Mono Mix)" and
/// "Pigstep (Stereo Mix)" are two songs, while "01 - Song.flac" and "01 - Song.mp3"
/// are one.
fn exact_key(path: &Path) -> String {
    crate::import::parse_file_name(path).1.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Groups of copies of the same track in one folder.
fn duplicates_in(dir: &Path) -> Vec<Vec<PathBuf>> {
    let mut by_key: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for file in audio_files(dir) {
        let key = exact_key(&file);
        if key.len() >= 2 {
            by_key.entry(format!("{}:{key}", disc_of(&file))).or_default().push(file);
        }
    }
    by_key.into_values().filter(|copies| copies.len() > 1).collect()
}

/// Look the library over.
#[must_use]
pub fn scan(root: &Path) -> Scan {
    scan_with(root, &|_, _| {})
}

/// [`scan`], telling `progress` how many album folders it has read of how many.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one pass over the folders, then each kind of finding")]
pub fn scan_with(root: &Path, progress: &dyn Fn(usize, usize)) -> Scan {
    let dirs = album_dirs(root);
    let mut result = Scan::default();
    progress(0, dirs.len());
    let mut groups: HashMap<(String, String), Vec<PathBuf>> = HashMap::new();
    let mut looks: Vec<(PathBuf, crate::tidy::Look)> = Vec::new();
    let mut doubles: Vec<Finding> = Vec::new();
    let mut mixed: Vec<(PathBuf, Vec<Copy>)> = Vec::new();
    for (read, (artist, album, dir)) in dirs.iter().enumerate() {
        progress(read, dirs.len());
        let files = audio_files(dir);
        if files.is_empty() {
            continue;
        }
        result.albums += 1;
        result.tracks += files.len();
        let key = (artist_key(artist), album_key(album));
        if !key.0.is_empty() && !key.1.is_empty() {
            groups.entry(key).or_default().push(dir.clone());
        }
        if let Some(look) = crate::tidy::look(root, dir) {
            looks.push((dir.clone(), look));
        }
        let duplicates = duplicates_in(dir);
        if duplicates.is_empty()
            && let Some(qualities) = mixed_quality(&files)
        {
            mixed.push((dir.clone(), qualities));
        }
        if !duplicates.is_empty() {
            let folders = vec![dir.clone()];
            let relative_folders = vec![relative(root, dir)];
            doubles.push(Finding {
                id: fingerprint(Kind::DuplicateTracks, &folders),
                key: key_of(Kind::DuplicateTracks, &relative_folders),
                kind: Kind::DuplicateTracks,
                folders: relative_folders,
                files: duplicates.iter().map(|d| d.len() - 1).sum(),
                duplicates: duplicates.iter().map(|d| d.iter().map(|p| relative(root, p)).collect()).collect(),
                album: None,
                copies: Vec::new(),
            });
        }
    }
    let look_of = |dir: &Path| looks.iter().find(|(d, _)| d == dir).map(|(_, l)| l.clone());

    // Split albums first: merging one also makes its tracks agree, so its folders
    // aren't listed again as mixed.
    let mut splits: Vec<Vec<PathBuf>> = Vec::new();
    let mut held_twice: Vec<Vec<PathBuf>> = Vec::new();
    // Folders that share a name are one album only when their tracks are the same
    // edition: a 2011 remaster and a 50th anniversary set stay apart.
    let groups: Vec<Vec<PathBuf>> = groups.into_values().filter(|g| g.len() > 1).flat_map(by_edition).collect();
    for group in groups.into_iter().filter(|g| g.len() > 1) {
        match duplicate_order(&group) {
            Some(order) => held_twice.push(order),
            None => splits.push(group),
        }
    }
    for group in &mut splits {
        order_split(group);
    }
    splits.sort();
    held_twice.sort();
    for group in &held_twice {
        let folders: Vec<String> = group.iter().map(|d| relative(root, d)).collect();
        let copies: Vec<Copy> = group
            .iter()
            .map(|d| {
                let copy = copy_of(d);
                Copy { folder: relative(root, d), quality: copy.quality, tracks: copy.keys.len(), bytes: copy.bytes }
            })
            .collect();
        result.findings.push(Finding {
            id: fingerprint(Kind::DuplicateAlbum, group),
            key: key_of(Kind::DuplicateAlbum, &folders),
            kind: Kind::DuplicateAlbum,
            folders,
            duplicates: Vec::new(),
            files: group.iter().skip(1).map(|d| audio_files(d).len()).sum(),
            album: look_of(&group[0]),
            copies,
        });
    }
    for group in &splits {
        let folders: Vec<String> = group.iter().map(|d| relative(root, d)).collect();
        result.findings.push(Finding {
            id: fingerprint(Kind::SplitAlbum, group),
            key: key_of(Kind::SplitAlbum, &folders),
            kind: Kind::SplitAlbum,
            folders,
            duplicates: Vec::new(),
            files: group.iter().skip(1).map(|d| audio_files(d).len()).sum(),
            album: look_of(&group[0]),
            copies: Vec::new(),
        });
    }
    let merging: Vec<&PathBuf> = splits.iter().chain(&held_twice).flatten().collect();
    for (dir, look) in &looks {
        if look.is_tidy() || merging.contains(&dir) {
            continue;
        }
        let folders = vec![dir.clone()];
        let relative_folders = vec![relative(root, dir)];
        result.findings.push(Finding {
            id: fingerprint(Kind::MixedAlbum, &folders),
            key: key_of(Kind::MixedAlbum, &relative_folders),
            kind: Kind::MixedAlbum,
            folders: relative_folders,
            duplicates: Vec::new(),
            files: look.retag.len() + look.strays.len(),
            album: Some(look.clone()),
            copies: Vec::new(),
        });
    }
    result.findings.extend(doubles);
    // A merge or fix above may settle it; those come first.
    for (dir, copies) in mixed.into_iter().filter(|(dir, _)| !merging.contains(&dir)) {
        let folders = vec![dir.clone()];
        let relative_folders = vec![relative(root, &dir)];
        result.findings.push(Finding {
            id: fingerprint(Kind::MixedQuality, &folders),
            key: key_of(Kind::MixedQuality, &relative_folders),
            kind: Kind::MixedQuality,
            folders: relative_folders.clone(),
            duplicates: Vec::new(),
            files: 0,
            album: look_of(&dir),
            copies: copies.into_iter().map(|c| Copy { folder: relative_folders[0].clone(), ..c }).collect(),
        });
    }
    result
}

/// The qualities a folder's tracks are at, when there's more than one: one entry
/// each, the most tracks first. Tracks that can't be read don't count.
fn mixed_quality(files: &[PathBuf]) -> Option<Vec<Copy>> {
    let mut groups: Vec<Copy> = Vec::new();
    for file in files {
        let Ok((quality, _)) = crate::inspect::properties(file) else { continue };
        let bytes = fs::metadata(file).map_or(0, |m| m.len());
        let same = |c: &&mut Copy| c.quality.is_some_and(|q| crate::album_check::same_quality([q, quality]));
        match groups.iter_mut().find(same) {
            Some(group) => {
                group.tracks += 1;
                group.bytes += bytes;
                // The group's worst track speaks for it.
                if group.quality.is_some_and(|q| quality.rank() < q.rank()) {
                    group.quality = Some(quality);
                }
            }
            None => groups.push(Copy { folder: String::new(), quality: Some(quality), tracks: 1, bytes }),
        }
    }
    if groups.len() < 2 {
        return None;
    }
    groups.sort_by(|a, b| {
        b.tracks.cmp(&a.tracks).then_with(|| b.quality.map_or(0, |q| q.rank()).cmp(&a.quality.map_or(0, |q| q.rank())))
    });
    Some(groups)
}

/// Split folders that share a name into groups of one edition each. A folder whose
/// tracks can't be read is only grouped by name when none of them can.
fn by_edition(mut folders: Vec<PathBuf>) -> Vec<Vec<PathBuf>> {
    folders.sort();
    let editions: Vec<Option<crate::merge::Edition>> =
        folders.iter().map(|d| crate::merge::Edition::of_folder(d)).collect();
    if editions.iter().all(Option::is_none) {
        return vec![folders];
    }
    let mut out: Vec<(crate::merge::Edition, Vec<PathBuf>)> = Vec::new();
    for (dir, edition) in folders.into_iter().zip(editions) {
        let Some(edition) = edition else { continue };
        match out.iter_mut().find(|(e, _)| e.same(&edition)) {
            Some((_, group)) => group.push(dir),
            None => out.push((edition, vec![dir])),
        }
    }
    out.into_iter().map(|(_, g)| g).collect()
}

/// The folder to keep first: the fullest, then the first by path.
fn order_split(group: &mut [PathBuf]) {
    group.sort_by(|a, b| audio_files(b).len().cmp(&audio_files(a).len()).then_with(|| a.cmp(b)));
}

/// What one copy of an album holds.
struct CopyFacts {
    keys: std::collections::BTreeSet<String>,
    quality: Option<delune_core::Quality>,
    bytes: u64,
}

fn copy_of(dir: &Path) -> CopyFacts {
    let files = audio_files(dir);
    let quality = files
        .iter()
        .map(|f| crate::inspect::properties(f).ok().map(|(q, _)| q))
        .collect::<Option<Vec<_>>>()
        .and_then(|all| all.into_iter().min_by_key(delune_core::Quality::rank));
    CopyFacts {
        keys: files.iter().map(|f| place_key(f)).filter(|k| !k.is_empty()).collect(),
        quality,
        bytes: files.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum(),
    }
}

/// When one folder of `group` has every track the others have, at least as good, the
/// group is one album held twice: that folder first, then the rest, best first.
/// `None` when no copy is safe to keep alone, so the folders are merged instead.
fn duplicate_order(group: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let facts: Vec<(PathBuf, CopyFacts)> = group.iter().map(|d| (d.clone(), copy_of(d))).collect();
    if facts.iter().any(|(_, f)| f.keys.is_empty() || f.quality.is_none()) {
        return None;
    }
    let rank = |f: &CopyFacts| f.quality.map_or(0, |q| q.rank());
    let score = |f: &CopyFacts| (rank(f), f.keys.len(), f.bytes);
    let best = facts
        .iter()
        .filter(|(dir, f)| {
            facts.iter().filter(|(other, _)| other != dir).all(|(_, o)| o.keys.is_subset(&f.keys) && rank(f) >= rank(o))
        })
        .max_by(|(a, fa), (b, fb)| score(fa).cmp(&score(fb)).then_with(|| b.cmp(a)))?;
    let mut rest: Vec<&(PathBuf, CopyFacts)> = facts.iter().filter(|(d, _)| *d != best.0).collect();
    rest.sort_by(|(a, fa), (b, fb)| score(fb).cmp(&score(fa)).then_with(|| a.cmp(b)));
    Some(std::iter::once(best.0.clone()).chain(rest.into_iter().map(|(d, _)| d.clone())).collect())
}

/// Put every file in `folder` (and below it) in the trash, then remove what's left of it.
fn trash_folder(root: &Path, folder: &Path, batch: &str) -> io::Result<usize> {
    let mut files = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)?.flatten() {
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut audio = 0;
    for file in files {
        // A companion moved along with an earlier file is already gone.
        if !file.exists() {
            continue;
        }
        if is_audio(&file) {
            audio += 1;
        }
        trash::put(root, &relative(root, &file), batch)?;
    }
    remove_empty(folder);
    if let Some(artist) = folder.parent()
        && artist != root
    {
        let _ = fs::remove_dir(artist);
    }
    Ok(audio)
}

/// Remove `dir` and the folders in it, if they hold no files.
fn remove_empty(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_empty(&entry.path());
            }
        }
    }
    let _ = fs::remove_dir(dir);
}

fn rank(path: &Path) -> (u32, u64) {
    let quality = crate::inspect::inspect(path).map_or(0, |i| i.quality.rank());
    (quality, fs::metadata(path).map_or(0, |m| m.len()))
}

/// Fix finding `id`, found by an earlier [`scan`] of `root`.
///
/// # Errors
///
/// [`FixError::Changed`] when the files differ from what the scan saw (or the finding
/// is gone), [`FixError::TooBig`] past [`MAX_FIX_FILES`], or an I/O error part way,
/// after which the batch is undone.
pub fn fix(root: &Path, finding: &Finding) -> Result<Fixed, FixError> {
    if finding.kind == Kind::MixedQuality {
        return Err(FixError::FlagOnly);
    }
    let folders: Vec<PathBuf> = finding.folders.iter().map(|f| root.join(f)).collect();
    if folders.iter().any(|f| !f.starts_with(root) || f.components().any(|c| c.as_os_str() == "..")) {
        return Err(FixError::Changed);
    }
    let mut ordered = folders.clone();
    if finding.kind == Kind::SplitAlbum {
        order_split(&mut ordered);
    }
    if finding.kind == Kind::DuplicateAlbum {
        ordered = duplicate_order(&folders).ok_or(FixError::Changed)?;
    }
    if ordered != folders || fingerprint(finding.kind, &folders) != finding.id {
        return Err(FixError::Changed);
    }
    if finding.files > MAX_FIX_FILES {
        return Err(FixError::TooBig(finding.files));
    }
    let batch = trash::batch_name();
    let name = finding.album.as_ref().map_or_else(
        || finding.folders[0].clone(),
        |a| match &a.album_artist {
            Some(artist) => format!("{} by {artist}", a.album),
            None => a.album.clone(),
        },
    );
    let label = match finding.kind {
        Kind::SplitAlbum => format!("Merged {name}: {} folders into one", folders.len()),
        Kind::DuplicateTracks => format!("Kept the best copy of each track in {name}"),
        Kind::MixedAlbum => format!("Made {name} one album"),
        Kind::DuplicateAlbum => format!("Kept the best copy of {name}"),
        Kind::MixedQuality => return Err(FixError::FlagOnly),
    };
    trash::describe(root, &batch, &label);
    let result = match finding.kind {
        Kind::DuplicateTracks => keep_best(root, &folders[0], &batch).map(|trashed| Fixed {
            trashed,
            batch: batch.clone(),
            ..Fixed::default()
        }),
        // After a merge the folder holds tracks from several sources: make them one album.
        Kind::SplitAlbum => merge_into(root, &folders, &batch).and_then(|mut fixed| {
            let tidied = crate::tidy::tidy(root, &folders[0], &batch)?;
            fixed.retagged = tidied.retagged;
            fixed.moved += tidied.moved_out;
            Ok(fixed)
        }),
        Kind::DuplicateAlbum => folders[1..]
            .iter()
            .try_fold(0, |n, folder| trash_folder(root, folder, &batch).map(|trashed| n + trashed))
            .map(|trashed| Fixed { trashed, batch: batch.clone(), ..Fixed::default() }),
        Kind::MixedQuality => Err(io::Error::other("flagged only")),
        Kind::MixedAlbum => crate::tidy::tidy(root, &folders[0], &batch).map(|tidied| Fixed {
            moved: tidied.moved_out,
            retagged: tidied.retagged,
            batch: batch.clone(),
            ..Fixed::default()
        }),
    };
    if result.is_err() {
        let _ = crate::tidy::undo(root, &batch);
    }
    result.map_err(FixError::from)
}

/// In `dir`, keep the best copy of each track and trash the rest.
fn keep_best(root: &Path, dir: &Path, batch: &str) -> io::Result<usize> {
    let mut trashed = 0;
    for mut copies in duplicates_in(dir) {
        copies.sort_by_key(|p| std::cmp::Reverse(rank(p)));
        for extra in &copies[1..] {
            trash::put(root, &relative(root, extra), batch)?;
            trashed += 1;
        }
    }
    Ok(trashed)
}

/// Move everything from `folders[1..]` into `folders[0]`: a track the kept folder
/// already has stays in whichever copy is better, the other goes to the trash.
fn merge_into(root: &Path, folders: &[PathBuf], batch: &str) -> io::Result<Fixed> {
    let target = &folders[0];
    let mut fixed = Fixed { batch: batch.to_owned(), ..Fixed::default() };
    for source in &folders[1..] {
        for file in audio_files(source) {
            let key = place_key(&file);
            let existing = audio_files(target).into_iter().find(|t| !key.is_empty() && place_key(t) == key);
            if let Some(existing) = existing {
                let (worse, better) =
                    if rank(&file) > rank(&existing) { (existing, file.clone()) } else { (file.clone(), existing) };
                trash::put(root, &relative(root, &worse), batch)?;
                fixed.trashed += 1;
                if better == file {
                    move_in(root, &file, target, batch)?;
                    fixed.moved += 1;
                }
            } else {
                move_in(root, &file, target, batch)?;
                fixed.moved += 1;
            }
        }
        // What's left beside the music (covers, playlists, cue sheets) goes to the
        // trash too, so the emptied folder can go.
        if let Ok(entries) = fs::read_dir(source) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    trash::put(root, &relative(root, &path), batch)?;
                }
            }
        }
        let _ = fs::remove_dir(source);
        if let Some(artist) = source.parent() {
            let _ = fs::remove_dir(artist);
        }
    }
    Ok(fixed)
}

/// Move `file` (and files sharing its name, like lyrics) into `target` without
/// replacing anything. Its album tags are left to [`crate::tidy::tidy`], which writes the
/// kept album's whole set to every track.
pub(crate) fn move_in(root: &Path, file: &Path, target: &Path, batch: &str) -> io::Result<()> {
    let stem = file.file_stem().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    let parent = file.parent().unwrap_or(root);
    let mut companions: Vec<PathBuf> = fs::read_dir(parent)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_stem() == Some(stem.as_os_str()) && (p.as_path() == file || !is_audio(p)))
        .collect();
    companions.sort();
    for path in companions {
        let name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
        let mut destination = target.join(&name);
        let mut n = 2;
        while destination.exists() {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
            destination = target.join(format!("{stem} ({n}).{ext}"));
            n += 1;
        }
        fs::rename(&path, &destination)?;
        trash::record_move(root, batch, &relative(root, &path), &relative(root, &destination))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(root: &Path, dir: &str, files: &[(&str, &str)]) {
        let dir = root.join(dir);
        fs::create_dir_all(&dir).unwrap();
        for (name, body) in files {
            fs::write(dir.join(name), body).unwrap();
        }
    }

    #[test]
    fn an_album_at_two_qualities_is_flagged_and_never_changed() {
        use crate::testing::flac_at;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mixed = root.join("Burial/Untrue (2007)");
        flac_at(&mixed.join("01 - Untitled.flac"), &[("ALBUM", "Untrue")], 16, 44_100);
        flac_at(&mixed.join("02 - Archangel.flac"), &[("ALBUM", "Untrue")], 16, 44_100);
        flac_at(&mixed.join("03 - Near Dark.flac"), &[("ALBUM", "Untrue")], 24, 96_000);
        let even = root.join("Burial/Rival Dealer (2013)");
        flac_at(&even.join("01 - Rival Dealer.flac"), &[("ALBUM", "Rival Dealer")], 24, 96_000);
        flac_at(&even.join("02 - Hiders.flac"), &[("ALBUM", "Rival Dealer")], 24, 96_000);

        let scan = scan(root);
        let found: Vec<&Finding> = scan.findings.iter().filter(|f| f.kind == Kind::MixedQuality).collect();
        assert_eq!(found.len(), 1, "{:?}", scan.findings);
        let finding = found[0];
        assert_eq!(finding.folders, ["Burial/Untrue (2007)"]);
        assert_eq!(finding.files, 0);
        let qualities: Vec<(String, usize)> =
            finding.copies.iter().map(|c| (c.quality.map(|q| q.to_string()).unwrap_or_default(), c.tracks)).collect();
        assert_eq!(qualities, [("FLAC 16/44.1".to_owned(), 2), ("FLAC 24/96".to_owned(), 1)]);

        let before: Vec<Vec<u8>> = audio_files(&mixed).iter().map(|f| fs::read(f).unwrap()).collect();
        assert!(matches!(fix(root, finding), Err(FixError::FlagOnly)));
        let after: Vec<Vec<u8>> = audio_files(&mixed).iter().map(|f| fs::read(f).unwrap()).collect();
        assert_eq!(before, after, "flagging never touches the files");
        assert!(crate::trash::batches(root).is_empty());
    }

    #[test]
    fn finds_and_merges_a_split_album_and_can_undo_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        album(
            root,
            "Fred again._/USB (2025)",
            &[("01 - Kyle.flac", "k"), ("02 - scared.flac", "s-small"), ("03 - Jungle.flac", "j"), ("cover.jpg", "c")],
        );
        album(
            root,
            "Fred again/USB (2026)",
            &[("02 - scared.flac", "s-bigger"), ("05 - ICEY.flac", "i"), ("05 - ICEY.lrc", "l")],
        );
        album(root, "Fred again._/USB002 REMIXES", &[("01 - solo.flac", "x")]);
        album(root, ".delune-trash/1-0/Old/Album", &[("01 - x.flac", "x")]);

        let scan = scan(root);
        assert_eq!((scan.albums, scan.tracks), (3, 6));
        assert_eq!(scan.findings.len(), 1, "{:?}", scan.findings);
        let finding = &scan.findings[0];
        assert_eq!(finding.kind, Kind::SplitAlbum);
        assert_eq!(finding.folders, ["Fred again._/USB (2025)", "Fred again/USB (2026)"]);
        assert_eq!(finding.files, 2);

        let fixed = fix(root, finding).unwrap();
        // "scared": the two copies can't be read as audio here, so the bigger one wins.
        assert_eq!((fixed.moved, fixed.trashed), (2, 1));
        let kept = root.join("Fred again._/USB (2025)");
        assert_eq!(fs::read_to_string(kept.join("02 - scared.flac")).unwrap(), "s-bigger");
        assert!(kept.join("05 - ICEY.flac").exists() && kept.join("05 - ICEY.lrc").exists());
        assert!(!root.join("Fred again").exists(), "emptied folders go");
        assert!(scan_of(root).findings.is_empty());

        // The same finding can't be applied twice.
        assert!(matches!(fix(root, finding), Err(FixError::Changed)));

        assert!(trash::restore(root, &fixed.batch).unwrap().is_empty());
        assert_eq!(fs::read_to_string(root.join("Fred again/USB (2026)/02 - scared.flac")).unwrap(), "s-bigger");
        assert_eq!(fs::read_to_string(kept.join("02 - scared.flac")).unwrap(), "s-small");
        assert!(root.join("Fred again/USB (2026)/05 - ICEY.lrc").exists());
        assert!(!kept.join("05 - ICEY.flac").exists());
    }

    fn scan_of(root: &Path) -> Scan {
        scan(root)
    }

    #[test]
    fn keeps_one_copy_of_a_held_twice_track() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        album(root, "A/B", &[("01 - Song.mp3", "small"), ("01 - Song.flac", "much bigger"), ("02 - Other.flac", "o")]);
        let scan = scan(root);
        assert_eq!(scan.findings.len(), 1);
        let finding = &scan.findings[0];
        assert_eq!(finding.kind, Kind::DuplicateTracks);
        assert_eq!(finding.duplicates, [["A/B/01 - Song.flac", "A/B/01 - Song.mp3"]]);

        // Something changed since the scan: refused.
        fs::write(root.join("A/B/03 - New.flac"), "n").unwrap();
        assert!(matches!(fix(root, finding), Err(FixError::Changed)));
        let finding = scan_of(root).findings.remove(0);
        let fixed = fix(root, &finding).unwrap();
        assert_eq!(fixed.trashed, 1);
        assert!(root.join("A/B/01 - Song.flac").exists() && !root.join("A/B/01 - Song.mp3").exists());
    }

    #[test]
    fn refuses_findings_that_point_outside() {
        let tmp = tempfile::tempdir().unwrap();
        let finding = Finding {
            id: String::new(),
            key: String::new(),
            kind: Kind::DuplicateTracks,
            folders: vec!["../elsewhere".into()],
            duplicates: Vec::new(),
            files: 1,
            album: None,
            copies: Vec::new(),
        };
        assert!(matches!(fix(tmp.path(), &finding), Err(FixError::Changed)));
    }

    /// A FLAC file with no audio, of the given depth and rate.
    fn flac(path: &Path, bits: u64, rate: u64) {
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x80, 0, 0, 34]);
        bytes.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
        let packed: u64 = (rate << 44) | (1 << 41) | ((bits - 1) << 36);
        bytes.extend_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&[0; 16]);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn an_album_held_twice_keeps_the_better_copy_whole_and_can_undo_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for name in ["01 - Everything.flac", "02 - Kid A.flac"] {
            flac(&root.join("Radiohead/Kid A (2000)").join(name), 24, 96_000);
            flac(&root.join("Radiohead/Kid A").join(name), 16, 44_100);
        }
        fs::write(root.join("Radiohead/Kid A/cover.jpg"), "c").unwrap();

        let scan = scan(root);
        assert_eq!(scan.findings.len(), 1, "{:?}", scan.findings);
        let finding = &scan.findings[0];
        assert_eq!(finding.kind, Kind::DuplicateAlbum);
        assert_eq!(finding.folders, ["Radiohead/Kid A (2000)", "Radiohead/Kid A"]);
        assert_eq!(finding.copies[0].quality.and_then(|q| q.bit_depth), Some(24));
        assert_eq!((finding.copies[1].tracks, finding.files), (2, 2));

        let fixed = fix(root, finding).unwrap();
        assert_eq!(fixed.trashed, 2);
        assert!(!root.join("Radiohead/Kid A").exists(), "the worse copy goes, cover and all");
        assert!(root.join("Radiohead/Kid A (2000)/02 - Kid A.flac").exists());
        assert!(root.join(".delune-trash").join(&fixed.batch).join("Radiohead/Kid A/cover.jpg").exists());
        assert!(matches!(fix(root, finding), Err(FixError::Changed)));

        assert!(trash::restore(root, &fixed.batch).unwrap().is_empty());
        assert!(root.join("Radiohead/Kid A/01 - Everything.flac").exists());
        assert!(root.join("Radiohead/Kid A/cover.jpg").exists());
    }

    #[test]
    fn a_better_copy_missing_tracks_is_merged_not_kept_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        flac(&root.join("Burial/Untrue (2007)/01 - Untitled.flac"), 24, 44_100);
        flac(&root.join("Burial/Untrue/01 - Untitled.flac"), 16, 44_100);
        flac(&root.join("Burial/Untrue/02 - Archangel.flac"), 16, 44_100);
        let scan = scan(root);
        assert_eq!(scan.findings.len(), 1);
        assert_eq!(scan.findings[0].kind, Kind::SplitAlbum);
    }
}
