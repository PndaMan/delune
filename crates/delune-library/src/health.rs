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
    /// Tracks tagged for another album that had nowhere to go, library-relative: left
    /// where they are (in the kept folder, after a merge), still for a check to find.
    #[serde(default)]
    pub stuck: Vec<String>,
}

impl Fixed {
    /// Whether the finding it fixed is gone. A mixed album with a track still stuck in
    /// it isn't; a split album is, though a track stuck in it is then a mixed album.
    #[must_use]
    pub fn settles(&self, kind: Kind) -> bool {
        kind != Kind::MixedAlbum || self.stuck.is_empty()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FixError {
    #[error("The library changed since it was checked. Check again first.")]
    Changed,
    #[error("That would move {0} files, more than one fix is allowed to.")]
    TooBig(usize),
    #[error("Nothing here changes it. Get a better copy instead.")]
    FlagOnly,
    /// Tracks tagged for another album that have nowhere to go: a fix would leave the
    /// folder showing as several albums, so it isn't made.
    #[error("{} is tagged for another album and has no folder to go to.", stuck_name(.0))]
    Stuck(Vec<String>),
    /// The folders number different songs the same: merged, two would share a track.
    #[error("Its folders number different songs the same.")]
    Crowded,
    #[error("{0}")]
    Io(#[from] io::Error),
}

fn stuck_name(stuck: &[String]) -> String {
    stuck
        .first()
        .and_then(|f| Path::new(f).file_name())
        .map_or_else(|| "A track".to_owned(), |n| n.to_string_lossy().into_owned())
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

/// Whether two different songs of two pieces of `files` (a piece: one folder's tracks of
/// one Navidrome album) share a disc and track number: made one album, they'd crowd one
/// place. The same song twice is a copy, which the merge sorts.
pub(crate) fn crowded_files(files: &[PathBuf]) -> bool {
    let mut places: HashMap<(u32, u32), ((PathBuf, String), String)> = HashMap::new();
    files.iter().any(|file| {
        let Ok(read) = crate::album_tags::read(file) else { return false };
        let Some(track) = read.track else { return false };
        let song = read.title.as_deref().map_or_else(|| track_key(file), title_key);
        let piece = (file.parent().map(Path::to_path_buf).unwrap_or_default(), crate::album_tags::navidrome_key(&read));
        let place = (read.disc.unwrap_or(1).max(1), track);
        match places.insert(place, (piece.clone(), song.clone())) {
            Some((other_piece, other)) => other_piece != piece && other != song,
            None => false,
        }
    })
}

/// Whether `finding`'s fix would put two songs at one disc and track, so it's refused.
#[must_use]
pub fn is_crowded(root: &Path, finding: &Finding) -> bool {
    let folders: Vec<PathBuf> = finding.folders.iter().map(|f| root.join(f)).collect();
    match finding.kind {
        Kind::SplitAlbum => crowded(&folders),
        Kind::MixedAlbum => folders.first().is_some_and(|dir| crowded_mixed(root, dir)),
        _ => false,
    }
}

/// [`crowded_files`] for every track in `folders`.
fn crowded(folders: &[PathBuf]) -> bool {
    crowded_files(&folders.iter().flat_map(|dir| audio_files(dir)).collect::<Vec<_>>())
}

/// Whether making one folder's tracks agree on one album (its strays, another album's,
/// aside) would crowd it.
pub(crate) fn crowded_mixed(root: &Path, dir: &Path) -> bool {
    let strays: std::collections::HashSet<PathBuf> =
        crate::tidy::look(root, dir).map(|l| l.strays.iter().map(|s| root.join(s)).collect()).unwrap_or_default();
    crowded_files(&audio_files(dir).into_iter().filter(|f| !strays.contains(f)).collect::<Vec<_>>())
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

/// Album folders read at once: enough to keep a NAS busy, few enough not to swamp it.
pub const READERS: usize = 4;

/// What one album folder holds, read once and kept while its files stay the same.
#[derive(Debug, Clone, Default)]
struct Facts {
    files: usize,
    look: Option<crate::tidy::Look>,
    duplicates: Vec<Vec<PathBuf>>,
    mixed: Option<Vec<Copy>>,
}

/// Each album folder's facts from the last scan, keyed by its path and checked against
/// every audio file's name, size and change time: a scan after a fix or an import reads
/// again only the folders that changed.
#[derive(Debug, Default)]
pub struct Cache {
    folders: std::sync::Mutex<HashMap<PathBuf, (String, Facts)>>,
}

impl Cache {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, (String, Facts)>> {
        self.folders.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Read these folders (library-relative or absolute) again next time, whatever
    /// their files say.
    pub fn forget<'a>(&self, root: &Path, folders: impl IntoIterator<Item = &'a str>) {
        let mut cached = self.lock();
        for folder in folders {
            cached.remove(&root.join(folder));
        }
    }

    /// How many folders are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether `dir`'s facts are kept and still match its files.
    #[must_use]
    pub fn holds(&self, dir: &Path) -> bool {
        let signature = signature(&audio_files(dir));
        self.lock().get(dir).is_some_and(|(s, _)| *s == signature)
    }

    fn facts(&self, root: &Path, dir: &Path) -> Facts {
        let files = audio_files(dir);
        let signature = signature(&files);
        if let Some((kept, facts)) = self.lock().get(dir)
            && *kept == signature
        {
            return facts.clone();
        }
        let facts = read_facts(root, dir, &files);
        self.lock().insert(dir.to_path_buf(), (signature, facts.clone()));
        facts
    }

    fn keep_only(&self, dirs: &[PathBuf]) {
        let keep: std::collections::HashSet<&PathBuf> = dirs.iter().collect();
        self.lock().retain(|dir, _| keep.contains(dir));
    }
}

/// Every audio file's path, size and change time, in one string.
fn signature(files: &[PathBuf]) -> String {
    let mut hash = Sha256::new();
    for file in files {
        let meta = fs::metadata(file).ok();
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        hash.update(file.to_string_lossy().as_bytes());
        hash.update(meta.map_or(0, |m| m.len()).to_le_bytes());
        hash.update(modified.to_le_bytes());
    }
    hex::encode(&hash.finalize()[..12])
}

fn read_facts(root: &Path, dir: &Path, files: &[PathBuf]) -> Facts {
    if files.is_empty() {
        return Facts::default();
    }
    let duplicates = duplicates_in(dir);
    let mixed = if duplicates.is_empty() { mixed_quality(files) } else { None };
    Facts { files: files.len(), look: crate::tidy::look(root, dir), duplicates, mixed }
}

/// Read `dirs` with [`READERS`] at once; `each` hears every folder as it's read.
fn read_many(
    root: &Path,
    cache: &Cache,
    dirs: &[&PathBuf],
    each: &(dyn Fn(&Path, &Facts) + Sync),
) -> HashMap<PathBuf, Facts> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(HashMap::new());
    std::thread::scope(|scope| {
        for _ in 0..READERS.min(dirs.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(dir) = dirs.get(i) else { break };
                    let facts = cache.facts(root, dir);
                    each(dir, &facts);
                    out.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((*dir).clone(), facts);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Look the library over.
#[must_use]
pub fn scan(root: &Path) -> Scan {
    scan_with(root, &|_, _| {})
}

/// [`scan`], telling `progress` how many album folders it has read of how many.
#[must_use]
pub fn scan_with(root: &Path, progress: &(dyn Fn(usize, usize) + Sync)) -> Scan {
    scan_cached(root, &Cache::default(), progress, &|_| {})
}

fn double_of(root: &Path, dir: &Path, duplicates: &[Vec<PathBuf>]) -> Finding {
    let folders = vec![dir.to_path_buf()];
    let relative_folders = vec![relative(root, dir)];
    Finding {
        id: fingerprint(Kind::DuplicateTracks, &folders),
        key: key_of(Kind::DuplicateTracks, &relative_folders),
        kind: Kind::DuplicateTracks,
        folders: relative_folders,
        files: duplicates.iter().map(|d| d.len() - 1).sum(),
        duplicates: duplicates.iter().map(|d| d.iter().map(|p| relative(root, p)).collect()).collect(),
        album: None,
        copies: Vec::new(),
    }
}

/// [`scan_with`], keeping each folder's facts in `cache` and telling `partial` what it
/// has found so far: albums held twice first (they need only the folders that share a
/// name), then tracks held twice as the folders are read.
#[must_use]
#[allow(clippy::too_many_lines, reason = "the quick pass, the full read, then each kind of finding")]
pub fn scan_cached(
    root: &Path,
    cache: &Cache,
    progress: &(dyn Fn(usize, usize) + Sync),
    partial: &(dyn Fn(Vec<Finding>) + Sync),
) -> Scan {
    let listed = album_dirs(root);
    let dirs: Vec<PathBuf> = listed.iter().map(|(_, _, dir)| dir.clone()).collect();
    let names: HashMap<&PathBuf, (String, String)> =
        listed.iter().map(|(artist, album, dir)| (dir, (artist_key(artist), album_key(album)))).collect();
    let total = dirs.len();
    progress(0, total);
    let read = std::sync::atomic::AtomicUsize::new(0);
    let tick = || progress(read.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1, total);

    // The quick pass: only folders that share a name with another can be one album twice.
    let mut by_name: HashMap<&(String, String), Vec<&PathBuf>> = HashMap::new();
    for dir in &dirs {
        if let Some(key) = names.get(dir).filter(|k| !k.0.is_empty() && !k.1.is_empty()) {
            by_name.entry(key).or_default().push(dir);
        }
    }
    let shared: Vec<&PathBuf> = by_name.values().filter(|g| g.len() > 1).flatten().copied().collect();
    let mut facts = read_many(root, cache, &shared, &|_, _| tick());
    let groups: Vec<Vec<PathBuf>> = by_name
        .values()
        .filter(|g| g.len() > 1)
        .map(|g| g.iter().filter(|d| facts.get(**d).is_some_and(|f| f.files > 0)).map(|d| (*d).clone()).collect())
        .filter(|g: &Vec<PathBuf>| g.len() > 1)
        .flat_map(by_edition)
        .filter(|g| g.len() > 1)
        .collect();
    let mut splits: Vec<Vec<PathBuf>> = Vec::new();
    let mut held_twice: Vec<Vec<PathBuf>> = Vec::new();
    for group in groups {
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
    let look_of = |facts: &HashMap<PathBuf, Facts>, dir: &Path| facts.get(dir).and_then(|f| f.look.clone());
    let mut first: Vec<Finding> = Vec::new();
    for group in &held_twice {
        let folders: Vec<String> = group.iter().map(|d| relative(root, d)).collect();
        let copies: Vec<Copy> = group
            .iter()
            .map(|d| {
                let copy = copy_of(d);
                Copy { folder: relative(root, d), quality: copy.quality, tracks: copy.keys.len(), bytes: copy.bytes }
            })
            .collect();
        first.push(Finding {
            id: fingerprint(Kind::DuplicateAlbum, group),
            key: key_of(Kind::DuplicateAlbum, &folders),
            kind: Kind::DuplicateAlbum,
            folders,
            duplicates: Vec::new(),
            files: group.iter().skip(1).map(|d| audio_files(d).len()).sum(),
            album: look_of(&facts, &group[0]),
            copies,
        });
    }
    for group in &splits {
        let folders: Vec<String> = group.iter().map(|d| relative(root, d)).collect();
        first.push(Finding {
            id: fingerprint(Kind::SplitAlbum, group),
            key: key_of(Kind::SplitAlbum, &folders),
            kind: Kind::SplitAlbum,
            folders,
            duplicates: Vec::new(),
            files: group.iter().skip(1).map(|d| audio_files(d).len()).sum(),
            album: look_of(&facts, &group[0]),
            copies: Vec::new(),
        });
    }
    partial(first.clone());

    // Then every other folder, telling `partial` of each track held twice as it's found.
    let doubles = std::sync::Mutex::new(Vec::<Finding>::new());
    let rest: Vec<&PathBuf> = dirs.iter().filter(|d| !facts.contains_key(*d)).collect();
    let more = read_many(root, cache, &rest, &|dir, found| {
        tick();
        if found.duplicates.is_empty() {
            return;
        }
        // Told under the lock: readers finish in any order, and what's told must only grow.
        let mut doubles = doubles.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        doubles.push(double_of(root, dir, &found.duplicates));
        partial(first.iter().cloned().chain(doubles.iter().cloned()).collect());
    });
    facts.extend(more);
    cache.keep_only(&dirs);

    let mut result = Scan { findings: first, ..Scan::default() };
    for dir in &dirs {
        if let Some(f) = facts.get(dir).filter(|f| f.files > 0) {
            result.albums += 1;
            result.tracks += f.files;
        }
    }
    // Split albums first: merging one also makes its tracks agree, so its folders
    // aren't listed again as mixed.
    let merging: Vec<&PathBuf> = splits.iter().chain(&held_twice).flatten().collect();
    for dir in &dirs {
        let Some(look) = facts.get(dir).and_then(|f| f.look.as_ref()) else { continue };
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
    for dir in &dirs {
        if let Some(f) = facts.get(dir).filter(|f| !f.duplicates.is_empty()) {
            result.findings.push(double_of(root, dir, &f.duplicates));
        }
    }
    // A merge or fix above may settle it; those come first.
    for dir in dirs.iter().filter(|dir| !merging.contains(dir)) {
        let Some(copies) = facts.get(dir).and_then(|f| f.mixed.clone()) else { continue };
        let folders = vec![dir.clone()];
        let relative_folders = vec![relative(root, dir)];
        result.findings.push(Finding {
            id: fingerprint(Kind::MixedQuality, &folders),
            key: key_of(Kind::MixedQuality, &relative_folders),
            kind: Kind::MixedQuality,
            folders: relative_folders.clone(),
            duplicates: Vec::new(),
            files: 0,
            album: look_of(&facts, dir),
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
    // The same edition only as far as one says its year or release and the other doesn't,
    // with no song in common: one album only when they fill each other in.
    let says = |e: &crate::merge::Edition| (e.year.is_some(), e.release_id.is_some());
    let songs = |dirs: &[PathBuf]| {
        let reads: Vec<(PathBuf, crate::album_tags::Read)> = dirs
            .iter()
            .flat_map(|d| crate::album_tags::audio_in(d))
            .filter_map(|p| crate::album_tags::read(&p).ok().map(|r| (p, r)))
            .collect();
        crate::merge::Songs::of(&reads)
    };
    let mut out: Vec<(crate::merge::Edition, Vec<PathBuf>)> = Vec::new();
    for (dir, edition) in folders.into_iter().zip(editions) {
        let Some(edition) = edition else { continue };
        let fits = |(e, group): &&mut (crate::merge::Edition, Vec<PathBuf>)| {
            if !e.same(&edition) {
                return false;
            }
            if says(e) == says(&edition) {
                return true;
            }
            let (have, more) = (songs(group), songs(std::slice::from_ref(&dir)));
            !have.titles.is_disjoint(&more.titles) || have.fills_in(&more) == crate::merge::Fill::Yes
        };
        match out.iter_mut().find(|g| fits(g)) {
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

pub(crate) fn rank(path: &Path) -> (u32, u64) {
    let quality = crate::inspect::inspect(path).map_or(0, |i| i.quality.rank());
    (quality, fs::metadata(path).map_or(0, |m| m.len()))
}

/// Fix finding `id`, found by an earlier [`scan`] of `root`, in a trash batch of its own.
///
/// # Errors
///
/// [`FixError::Changed`] when the files differ from what the scan saw (or the finding
/// is gone), [`FixError::TooBig`] past [`MAX_FIX_FILES`], or an I/O error part way,
/// after which the batch is undone.
pub fn fix(root: &Path, finding: &Finding) -> Result<Fixed, FixError> {
    let batch = trash::batch_name();
    let result = fix_in(root, finding, &batch, true);
    if matches!(result, Err(FixError::Io(_))) {
        let _ = crate::tidy::undo(root, &batch);
    }
    result
}

/// Whether `finding`'s files are still as the scan saw them.
#[must_use]
pub fn still(root: &Path, finding: &Finding) -> bool {
    let folders: Vec<PathBuf> = finding.folders.iter().map(|f| root.join(f)).collect();
    folders.iter().all(|f| f.is_dir()) && fingerprint(finding.kind, &folders) == finding.id
}

/// What a fix of `finding` is called in Recent changes.
#[must_use]
pub fn label(finding: &Finding) -> String {
    let name = finding.album.as_ref().map_or_else(
        || finding.folders.first().cloned().unwrap_or_default(),
        |a| match &a.album_artist {
            Some(artist) => format!("{} by {artist}", a.album),
            None => a.album.clone(),
        },
    );
    match finding.kind {
        Kind::SplitAlbum => format!("Merged {name}: {} folders into one", finding.folders.len()),
        Kind::DuplicateTracks => format!("Kept the best copy of each track in {name}"),
        Kind::MixedAlbum => format!("Made {name} one album"),
        Kind::DuplicateAlbum => format!("Kept the best copy of {name}"),
        Kind::MixedQuality => format!("Checked {name}"),
    }
}

/// [`fix`] into `batch`, which may hold other fixes too (Tidy all's one batch): it's
/// described with [`label`] when `describe`. Nothing changes before the files are
/// checked; an I/O error part way leaves what it did in `batch` for the caller to undo.
///
/// # Errors
///
/// As for [`fix`], except the batch isn't undone.
pub fn fix_in(root: &Path, finding: &Finding, batch: &str, describe: bool) -> Result<Fixed, FixError> {
    if finding.kind == Kind::MixedQuality {
        return Err(FixError::FlagOnly);
    }
    if finding.folders.is_empty() {
        return Err(FixError::Changed);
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
    // Refused only when nothing would change: every track there to move or retag has nowhere to go. Otherwise what can
    // be done is, and what's stuck is said, never called fixed.
    match finding.kind {
        Kind::MixedAlbum => {
            if crowded_mixed(root, &folders[0]) {
                return Err(FixError::Crowded);
            }
            let stuck = crate::tidy::homeless(root, &folders[0]);
            let look = crate::tidy::look(root, &folders[0]);
            if !stuck.is_empty() && look.is_some_and(|l| l.retag.is_empty() && l.strays.len() == stuck.len()) {
                return Err(FixError::Stuck(stuck));
            }
        }
        Kind::SplitAlbum => {
            if crowded(&folders) {
                return Err(FixError::Crowded);
            }
            let stuck: Vec<String> = folders[1..].iter().flat_map(|dir| crate::tidy::homeless(root, dir)).collect();
            let moving: usize = folders[1..].iter().map(|dir| audio_files(dir).len()).sum();
            if !stuck.is_empty() && stuck.len() >= moving {
                return Err(FixError::Stuck(stuck));
            }
        }
        _ => {}
    }
    if describe {
        trash::describe(root, batch, &label(finding));
    }
    let batch = batch.to_owned();
    let fixed = match finding.kind {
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
            fixed.stuck = tidied.left;
            Ok(fixed)
        }),
        Kind::DuplicateAlbum => folders[1..]
            .iter()
            .try_fold(0, |n, folder| trash_folder(root, folder, &batch).map(|trashed| n + trashed))
            .map(|trashed| Fixed { trashed, batch: batch.clone(), ..Fixed::default() }),
        Kind::MixedQuality => return Err(FixError::FlagOnly),
        Kind::MixedAlbum => crate::tidy::tidy(root, &folders[0], &batch).map(|tidied| Fixed {
            moved: tidied.moved_out,
            retagged: tidied.retagged,
            batch: batch.clone(),
            stuck: tidied.left,
            ..Fixed::default()
        }),
    };
    let fixed = fixed.map_err(FixError::from)?;
    // A merge that left it as several albums didn't work: said so, not shown as done. A track of another album with
    // nowhere to go is its own album, and stays found as a stray.
    if finding.kind == Kind::SplitAlbum {
        let stuck: Vec<PathBuf> = fixed.stuck.iter().map(|s| root.join(s)).collect();
        let albums = crate::album_tags::albums_in(&folders[0])
            .into_values()
            .filter(|files| !files.iter().all(|f| stuck.contains(f)))
            .count();
        if albums > 1 {
            let still = format!("{} would show as {albums} albums in Navidrome", relative(root, &folders[0]));
            return Err(FixError::Io(io::Error::other(format!("{still} after the fix"))));
        }
    }
    Ok(fixed)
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

    #[test]
    fn albums_held_twice_are_told_first_then_tracks_as_they_are_read() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for name in ["01 - Everything.flac", "02 - Kid A.flac"] {
            flac(&root.join("Radiohead/Kid A (2000)").join(name), 24, 96_000);
            flac(&root.join("Radiohead/Kid A").join(name), 16, 44_100);
        }
        for n in 0..12 {
            album(root, &format!("Artist {n}/Album {n}"), &[("01 - Song.flac", "a"), ("01 - Song.mp3", "b")]);
        }
        let told = std::sync::Mutex::new(Vec::<Vec<Finding>>::new());
        let scan = scan_cached(root, &Cache::default(), &|_, _| {}, &|found| told.lock().unwrap().push(found));
        let told = told.into_inner().unwrap();
        let kinds = |found: &[Finding], kind: Kind| found.iter().filter(|f| f.kind == kind).count();
        assert_eq!(kinds(&told[0], Kind::DuplicateAlbum), 1, "the album held twice comes before any folder is read");
        assert_eq!(kinds(&told[0], Kind::DuplicateTracks), 0);
        let last = told.last().unwrap();
        assert_eq!((kinds(last, Kind::DuplicateAlbum), kinds(last, Kind::DuplicateTracks)), (1, 12));
        assert!(told.windows(2).all(|w| w[0].len() <= w[1].len()), "what's told only grows");
        assert_eq!(scan.findings.len(), 13);
        assert_eq!(scan, scan_of(root), "a fresh scan finds the same");
    }

    #[test]
    fn a_cached_scan_reads_again_only_the_folders_that_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        album(root, "A/One", &[("01 - Song.flac", "a"), ("01 - Song.mp3", "b")]);
        album(root, "B/Two", &[("01 - Song.flac", "a")]);
        album(root, "C/Three", &[("01 - Song.flac", "a")]);
        let cache = Cache::default();
        let first = scan_cached(root, &cache, &|_, _| {}, &|_| {});
        assert_eq!(cache.len(), 3);
        assert!(["A/One", "B/Two", "C/Three"].iter().all(|f| cache.holds(&root.join(f))));

        // A file of a different size: only that folder is read again.
        fs::write(root.join("B/Two/01 - Song.flac"), "longer now").unwrap();
        assert!(!cache.holds(&root.join("B/Two")));
        assert!(cache.holds(&root.join("A/One")) && cache.holds(&root.join("C/Three")));

        // A fix names the folders it touched; they're read again whatever their files say.
        cache.forget(root, ["C/Three"]);
        assert_eq!(cache.len(), 2);
        assert!(!cache.holds(&root.join("C/Three")) && cache.holds(&root.join("A/One")));
        let again = scan_cached(root, &cache, &|_, _| {}, &|_| {});
        assert_eq!(again.findings, first.findings);
        assert_eq!(cache.len(), 3);

        // A folder that's gone is forgotten.
        fs::remove_dir_all(root.join("C")).unwrap();
        let _ = scan_cached(root, &cache, &|_, _| {}, &|_| {});
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn fixes_into_one_batch_undo_together() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        album(root, "A/One", &[("01 - Song.flac", "aaaa"), ("01 - Song.mp3", "b")]);
        album(root, "B/Two", &[("01 - Song.flac", "aaaa"), ("01 - Song.mp3", "b")]);
        let found = scan(root).findings;
        assert_eq!(found.len(), 2);
        let batch = trash::batch_name();
        for finding in &found {
            fix_in(root, finding, &batch, false).unwrap();
        }
        assert!(!root.join("A/One/01 - Song.mp3").exists() && !root.join("B/Two/01 - Song.mp3").exists());
        assert!(crate::tidy::undo(root, &batch).unwrap().is_empty());
        assert!(root.join("A/One/01 - Song.mp3").exists() && root.join("B/Two/01 - Song.mp3").exists());
        // Undoing it again changes nothing and doesn't fail.
        assert!(crate::tidy::undo(root, &batch).unwrap().is_empty());
        assert!(root.join("A/One/01 - Song.mp3").exists());
    }
}
