//! Split albums: one release that Navidrome shows as several albums because its
//! tracks disagree on album-level tags.
//!
//! [`scan`] reads every track's album tags, wherever it is in the library. Tracks are
//! one release when they share a folder, or when they name the same edition (see
//! [`crate::merge::Edition`]). A release whose tracks make more than one Navidrome album is
//! a finding. Each finding carries its fix as a dry run: per track, each tag's old and
//! new value. [`apply`] writes exactly that and nothing else. The old tags go to a
//! trash batch first, and no file is moved or deleted.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::album_tags::{self, Field, Read, Values};
use crate::merge::{Edition, artist_key, title_key};

/// The most tracks one fix may retag.
pub const MAX_FILES: usize = 400;

/// One tag on one track: what it says now and what the fix makes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagChange {
    pub field: Field,
    pub from: Vec<String>,
    pub to: Vec<String>,
}

/// One track's changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// Library-relative.
    pub file: String,
    pub changes: Vec<TagChange>,
}

/// Why a finding can't be fixed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Blocked {
    /// Its tracks name more than one album: a track of another album is in the folder.
    OtherAlbum,
    /// Two tracks claim the same place: it's more than one copy.
    Copies,
    /// More tracks than one fix may change.
    TooBig,
    /// No track names an album artist and the artists differ ("feat."), so the tags already agree: what it needs is an
    /// album artist, which Tags and covers looks up.
    NoAlbumArtist,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Changes whenever any of its tracks does; a fix needs the current one.
    pub id: String,
    /// Stays the same for the same folders.
    pub key: String,
    pub artist: String,
    pub album: String,
    /// Library-relative folders, the fullest first.
    pub folders: Vec<String>,
    /// Library-relative tracks.
    pub files: Vec<String>,
    /// How many albums Navidrome shows it as.
    pub pieces: usize,
    /// The tags the tracks disagree on.
    pub differs: Vec<Field>,
    pub blocked: Option<Blocked>,
    /// The fix, as a dry run: only tracks that change, only tags that change.
    pub changes: Vec<FileChange>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    /// Albums looked at, as Navidrome would count them.
    pub albums: usize,
    pub tracks: usize,
    pub findings: Vec<Finding>,
}

fn hidden(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

/// Every audio file under `root`, outside hidden folders (the trash included).
fn every_track(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            if hidden(&entry.file_name()) {
                continue;
            }
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(path),
                Ok(t) if t.is_file() && crate::health::is_audio(&path) => out.push(path),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn first(values: &Values, field: Field) -> Option<&str> {
    values.get(&field).and_then(|v| v.first()).map(String::as_str)
}

fn artist_of(read: &Read) -> String {
    first(&read.values, Field::AlbumArtist).map(str::to_owned).or_else(|| read.artist.clone()).unwrap_or_default()
}

/// An id for these tracks as they are now.
fn fingerprint(files: &[PathBuf]) -> String {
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

/// Union-find over track indexes.
struct Groups(Vec<usize>);

impl Groups {
    fn find(&mut self, i: usize) -> usize {
        let mut root = i;
        while self.0[root] != root {
            root = self.0[root];
        }
        let mut i = i;
        while self.0[i] != root {
            let next = self.0[i];
            self.0[i] = root;
            i = next;
        }
        root
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[b] = a;
        }
    }
}

/// Work out one finding for these tracks, or `None` when they make one album.
fn find_split(root: &Path, tracks: &[(PathBuf, Read)]) -> Option<Finding> {
    let keys: BTreeSet<String> = tracks.iter().map(|(_, r)| album_tags::navidrome_key(r)).collect();
    if keys.len() < 2 {
        return None;
    }
    let reads: Vec<Read> = tracks.iter().map(|(_, r)| r.clone()).collect();
    let target = album_tags::normalise(album_tags::reference(&reads));
    let mut differs = BTreeSet::new();
    let mut changes = Vec::new();
    for (path, read) in tracks {
        let now = album_tags::for_tag(&read.values, read.tag_type);
        let wanted = album_tags::for_tag(&target, read.tag_type);
        let differing: Vec<TagChange> = Field::ALL
            .iter()
            .filter(|f| now.get(f) != wanted.get(f))
            .map(|f| TagChange {
                field: *f,
                from: now.get(f).cloned().unwrap_or_default(),
                to: wanted.get(f).cloned().unwrap_or_default(),
            })
            .collect();
        differs.extend(differing.iter().map(|c| c.field));
        if !differing.is_empty() {
            changes.push(FileChange { file: relative(root, path), changes: differing });
        }
    }
    let names: BTreeSet<String> =
        tracks.iter().filter_map(|(_, r)| first(&r.values, Field::Album)).map(title_key).collect();
    let mut places = BTreeSet::new();
    let copies = tracks.iter().any(|(_, r)| {
        let (Some(track), Some(title)) = (r.track, r.title.as_deref()) else { return false };
        !places.insert((r.disc.unwrap_or(1).max(1), track, title_key(title))) && !title_key(title).is_empty()
    });
    let blocked = if names.len() > 1 {
        Some(Blocked::OtherAlbum)
    } else if copies {
        Some(Blocked::Copies)
    } else if changes.len() > MAX_FILES {
        Some(Blocked::TooBig)
    } else if changes.is_empty() {
        Some(Blocked::NoAlbumArtist)
    } else {
        None
    };
    let mut by_folder: BTreeMap<String, usize> = BTreeMap::new();
    for (path, _) in tracks {
        *by_folder.entry(path.parent().map(|p| relative(root, p)).unwrap_or_default()).or_default() += 1;
    }
    let mut folders: Vec<(String, usize)> = by_folder.into_iter().collect();
    folders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let folders: Vec<String> = folders.into_iter().map(|(f, _)| f).collect();
    let paths: Vec<PathBuf> = tracks.iter().map(|(p, _)| p.clone()).collect();
    let mut sorted = folders.clone();
    sorted.sort();
    Some(Finding {
        id: fingerprint(&paths),
        key: format!("split:{}", sorted.join("\u{1f}")),
        artist: first(&target, Field::AlbumArtist)
            .map(str::to_owned)
            .or_else(|| tracks.iter().find_map(|(_, r)| r.artist.clone()))
            .unwrap_or_default(),
        album: first(&target, Field::Album).unwrap_or_default().to_owned(),
        folders,
        files: tracks.iter().map(|(p, _)| relative(root, p)).collect(),
        pieces: keys.len(),
        differs: differs.into_iter().collect(),
        blocked,
        changes,
    })
}

/// Group tracks into releases: those in one folder, and those naming one edition.
fn releases(tracks: &[(PathBuf, Read)]) -> Vec<Vec<usize>> {
    let mut groups = Groups((0..tracks.len()).collect());
    let mut by_folder: BTreeMap<&Path, usize> = BTreeMap::new();
    let mut by_name: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, (path, read)) in tracks.iter().enumerate() {
        if let Some(folder) = path.parent() {
            match by_folder.get(folder) {
                Some(&j) => groups.join(j, i),
                None => {
                    by_folder.insert(folder, i);
                }
            }
        }
        if let Some(album) = first(&read.values, Field::Album) {
            by_name.entry((artist_key(&artist_of(read)), title_key(album))).or_default().push(i);
        }
    }
    // Across folders, only the same edition: two editions of one album stay two.
    for members in by_name.values() {
        let editions: Vec<Option<Edition>> =
            members.iter().map(|&i| Edition::of(&tracks[i].1.values, tracks[i].1.artist.as_deref())).collect();
        for (a, ea) in members.iter().zip(&editions) {
            for (b, eb) in members.iter().zip(&editions) {
                if a < b
                    && let (Some(ea), Some(eb)) = (ea, eb)
                    && ea.same(eb)
                {
                    groups.join(*a, *b);
                }
            }
        }
    }
    // Pieces of one album that name other editions still make one release when they
    // fill each other in: songs added later from another copy ("Dizzy Up the Girl", 1 to
    // 6 from one release, 7 to 13 from another). Two whole editions share songs, so
    // they stay two.
    for members in by_name.values() {
        let mut pieces: Vec<(usize, Option<Piece>)> = Vec::new();
        for &i in members {
            let root = groups.find(i);
            if !pieces.iter().any(|(r, _)| *r == root) {
                let piece = Piece::of(tracks, (0..tracks.len()).filter(|&j| groups.find(j) == root));
                pieces.push((root, piece));
            }
        }
        for a in 0..pieces.len() {
            for b in a + 1..pieces.len() {
                let fills = match (&pieces[a].1, &pieces[b].1) {
                    (Some(x), Some(y)) => x.fills_in(y),
                    _ => false,
                };
                if fills && groups.find(pieces[a].0) != groups.find(pieces[b].0) {
                    groups.join(pieces[a].0, pieces[b].0);
                    let joined = pieces[b].1.take().zip(pieces[a].1.take()).map(|(y, x)| x.with(y));
                    pieces[a].1 = joined;
                }
            }
        }
    }
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..tracks.len() {
        out.entry(groups.find(i)).or_default().push(i);
    }
    out.into_values().collect()
}

/// What songs a piece of an album holds: their titles and places. `None` when a track
/// has no title or number, so it can't be told whether two pieces overlap.
struct Piece {
    titles: BTreeSet<String>,
    places: BTreeSet<(u32, u32)>,
}

impl Piece {
    fn of(tracks: &[(PathBuf, Read)], members: impl Iterator<Item = usize>) -> Option<Self> {
        let mut piece = Self { titles: BTreeSet::new(), places: BTreeSet::new() };
        for i in members {
            let read = &tracks[i].1;
            let title = read.title.as_deref().map(title_key).filter(|t| !t.is_empty())?;
            let place = (read.disc.unwrap_or(1).max(1), read.track?);
            if !piece.titles.insert(title) || !piece.places.insert(place) {
                return None;
            }
        }
        Some(piece)
    }

    /// Whether the two hold no song in common, by title or by place.
    fn fills_in(&self, other: &Self) -> bool {
        self.titles.is_disjoint(&other.titles) && self.places.is_disjoint(&other.places)
    }

    fn with(mut self, other: Self) -> Self {
        self.titles.extend(other.titles);
        self.places.extend(other.places);
        self
    }
}

/// Look the whole library over. Only reads.
#[must_use]
pub fn scan(root: &Path) -> Scan {
    scan_with(root, &|_, _| {})
}

/// [`scan`], telling `progress` how many tracks it has read of how many.
#[must_use]
pub fn scan_with(root: &Path, progress: &(dyn Fn(usize, usize) + Sync)) -> Scan {
    let paths = every_track(root);
    let total = paths.len();
    progress(0, total);
    let tracks: Vec<(PathBuf, Read)> = paths
        .into_iter()
        .enumerate()
        .filter_map(|(i, p)| {
            if i % 50 == 0 {
                progress(i, total);
            }
            album_tags::read(&p).ok().map(|r| (p, r))
        })
        .collect();
    let mut result = Scan {
        albums: tracks.iter().map(|(_, r)| album_tags::navidrome_key(r)).collect::<BTreeSet<_>>().len(),
        tracks: tracks.len(),
        findings: Vec::new(),
    };
    for members in releases(&tracks) {
        let group: Vec<(PathBuf, Read)> = members.iter().map(|&i| tracks[i].clone()).collect();
        if let Some(found) = find_split(root, &group) {
            result.findings.push(found);
        }
    }
    result.findings.sort_by(|a, b| (&a.artist, &a.album, &a.key).cmp(&(&b.artist, &b.album, &b.key)));
    result
}

/// Check one album from an earlier scan again by itself: `None` when it's one album
/// now (fixed, or its tracks are gone), else the finding as it is now.
#[must_use]
pub fn recheck(root: &Path, finding: &Finding) -> Option<Finding> {
    let tracks: Vec<(PathBuf, Read)> = finding
        .files
        .iter()
        .filter(|f| crate::trash::is_safe(f))
        .map(|f| root.join(f))
        .filter_map(|p| album_tags::read(&p).ok().map(|r| (p, r)))
        .collect();
    find_split(root, &tracks)
}

/// What [`apply`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub retagged: usize,
    /// The trash batch holding every changed track's old tags: restoring it undoes the fix.
    pub batch: String,
    /// The backup file, library-relative.
    pub backup: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("The album changed since it was checked. Check again first.")]
    Changed,
    #[error("This one can't be fixed here.")]
    Blocked,
    #[error("{0}")]
    Failed(String),
}

/// Apply `finding`'s fix exactly as its dry run says: the album-level tags that differ,
/// on the tracks that differ. Old tags go to a trash batch first; nothing moves.
///
/// # Errors
///
/// [`ApplyError::Changed`] when any of its tracks changed since the scan,
/// [`ApplyError::Blocked`] for a finding with a reason it can't be fixed, or
/// [`ApplyError::Failed`] when writing failed, after which every track is as it was.
pub fn apply(root: &Path, finding: &Finding) -> Result<Applied, ApplyError> {
    let batch = crate::trash::batch_name();
    apply_in(root, finding, &batch, true)
}

/// What a fix of `finding` is called in Recent changes.
#[must_use]
pub fn label(finding: &Finding) -> String {
    format!("Made {} by {} one album", finding.album, finding.artist)
}

/// [`apply`] into `batch`, which may hold other fixes too (Tidy all's one batch): it's
/// described with [`label`] when `describe`. A failed write still puts this album's
/// tracks back as they were.
///
/// # Errors
///
/// As for [`apply`].
pub fn apply_in(root: &Path, finding: &Finding, batch: &str, describe: bool) -> Result<Applied, ApplyError> {
    if finding.blocked.is_some() {
        return Err(ApplyError::Blocked);
    }
    if !finding.files.iter().all(|f| crate::trash::is_safe(f)) {
        return Err(ApplyError::Changed);
    }
    let paths: Vec<PathBuf> = finding.files.iter().map(|f| root.join(f)).collect();
    if fingerprint(&paths) != finding.id {
        return Err(ApplyError::Changed);
    }
    let tracks: Vec<(PathBuf, Read)> = paths
        .iter()
        .map(|p| album_tags::read(p).map(|r| (p.clone(), r)).map_err(|_| ApplyError::Changed))
        .collect::<Result<_, _>>()?;
    // The same reads give the same fix: the one that was shown.
    let again = find_split(root, &tracks).ok_or(ApplyError::Changed)?;
    if again.changes != finding.changes {
        return Err(ApplyError::Changed);
    }
    let reads: Vec<Read> = tracks.iter().map(|(_, r)| r.clone()).collect();
    let target = album_tags::reference(&reads);
    if describe {
        crate::trash::describe(root, batch, &label(finding));
    }
    let done = album_tags::harmonise(root, &paths, &target, batch).map_err(|e| ApplyError::Failed(e.to_string()))?;
    Ok(Applied {
        retagged: done.retagged,
        backup: format!("{}/{batch}/{}", crate::trash::DIR, album_tags::BACKUP),
        batch: batch.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::album_tags::tests::flac;

    const WYWH: &str = "Wish You Were Here 50 [Explicit]";

    /// The Wish You Were Here pattern: one release, its tracks split by year and a
    /// stray MusicBrainz id, in one folder.
    fn wywh(root: &Path) -> PathBuf {
        let dir = root.join("Pink Floyd/Wish You Were Here 50 [Explicit]");
        let tags = |n: &str, title: &str, date: &str, extra: &[(&'static str, &'static str)]| {
            let mut all = vec![
                ("ALBUM", WYWH),
                ("ALBUMARTIST", "Pink Floyd"),
                ("TRACKNUMBER", n),
                ("TITLE", title),
                ("DATE", date),
                ("YEAR", &date[..4]),
            ];
            all.extend_from_slice(extra);
            all.into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect::<Vec<_>>()
        };
        for (n, title, date, extra) in [
            ("1", "Shine On You Crazy Diamond", "2025-12-12", &[][..]),
            ("2", "Welcome to the Machine", "2025-12-12", &[][..]),
            ("3", "Have a Cigar", "2025-12-12", &[][..]),
            ("4", "Wish You Were Here", "2011-09-26", &[][..]),
            ("5", "Shine On (Parts VI-IX)", "2025-12-12", &[("MUSICBRAINZ_ALBUMID", "x")][..]),
        ] {
            let pairs = tags(n, title, date, extra);
            let pairs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            flac(&dir.join(format!("0{n} - {title}.flac")), &pairs);
        }
        dir
    }

    #[test]
    fn finds_the_wish_you_were_here_pattern() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        wywh(root);
        // An album that's fine, and two editions that are rightly two albums.
        flac(&root.join("Burial/Untrue/01.flac"), &[("ALBUM", "Untrue"), ("ALBUMARTIST", "Burial"), ("DATE", "2007")]);
        flac(
            &root.join("Pink Floyd/WYWH (2011)/01.flac"),
            &[
                ("ALBUM", "Wish You Were Here"),
                ("ALBUMARTIST", "Pink Floyd"),
                ("DATE", "2011"),
                ("MUSICBRAINZ_ALBUMID", "a"),
            ],
        );
        flac(
            &root.join("Pink Floyd/WYWH (1975)/01.flac"),
            &[
                ("ALBUM", "Wish You Were Here"),
                ("ALBUMARTIST", "Pink Floyd"),
                ("DATE", "1975"),
                ("MUSICBRAINZ_ALBUMID", "b"),
            ],
        );

        let scan = scan(root);
        assert_eq!(scan.findings.len(), 1, "{:?}", scan.findings);
        let found = &scan.findings[0];
        assert_eq!((found.artist.as_str(), found.album.as_str()), ("Pink Floyd", WYWH));
        assert_eq!(found.pieces, 3);
        assert_eq!(found.blocked, None);
        assert_eq!(found.differs, [Field::Date, Field::Year, Field::ReleaseId]);
        let files: Vec<&str> = found.changes.iter().map(|c| c.file.as_str()).collect();
        assert_eq!(
            files,
            [
                "Pink Floyd/Wish You Were Here 50 [Explicit]/04 - Wish You Were Here.flac",
                "Pink Floyd/Wish You Were Here 50 [Explicit]/05 - Shine On (Parts VI-IX).flac"
            ]
        );
        let year = found.changes[0].changes.iter().find(|c| c.field == Field::Year).unwrap();
        assert_eq!((year.from.as_slice(), year.to.as_slice()), (&["2011".to_owned()][..], &["2025".to_owned()][..]));
        let id = found.changes[1].changes.iter().find(|c| c.field == Field::ReleaseId).unwrap();
        assert_eq!((id.from.len(), id.to.len()), (1, 0), "the stray id goes");
    }

    #[test]
    fn the_dry_run_writes_nothing_and_the_fix_writes_exactly_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = wywh(root);
        let before: Vec<Vec<u8>> = album_tags::audio_in(&dir).iter().map(|f| fs::read(f).unwrap()).collect();
        let found = scan(root).findings.remove(0);
        let after: Vec<Vec<u8>> = album_tags::audio_in(&dir).iter().map(|f| fs::read(f).unwrap()).collect();
        assert_eq!(before, after, "checking changes nothing");

        let applied = apply(root, &found).unwrap();
        assert_eq!(applied.retagged, 2);
        assert!(root.join(&applied.backup).is_file(), "the old tags were kept first");
        assert_eq!(album_tags::albums_in(&dir).len(), 1);
        assert!(scan(root).findings.is_empty());
        assert_eq!(album_tags::audio_in(&dir).len(), 5, "nothing moved or went");
        assert!(matches!(apply(root, &found), Err(ApplyError::Changed)), "a fix can't be applied twice");

        crate::tidy::undo_tags(root, &applied.batch);
        assert_eq!(scan(root).findings.len(), 1, "undoing puts it back as it was");
    }

    #[test]
    fn a_folder_holding_another_albums_tracks_is_shown_but_not_fixed_here() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Radiohead/In Rainbows");
        flac(&dir.join("01.flac"), &[("ALBUM", "In Rainbows"), ("ALBUMARTIST", "Radiohead")]);
        flac(&dir.join("02.flac"), &[("ALBUM", "Kid A"), ("ALBUMARTIST", "Radiohead")]);
        let found = scan(root).findings.remove(0);
        assert_eq!(found.blocked, Some(Blocked::OtherAlbum));
        assert!(matches!(apply(root, &found), Err(ApplyError::Blocked)));
    }

    /// Guests in the artist and no album artist: no tag here would make it one album, so no fix is offered that fails.
    #[test]
    fn an_album_split_by_its_guests_has_no_fix_here() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Burial/Untrue");
        flac(&dir.join("01.flac"), &[("ALBUM", "Untrue"), ("ARTIST", "Burial"), ("TRACKNUMBER", "1")]);
        flac(&dir.join("02.flac"), &[("ALBUM", "Untrue"), ("ARTIST", "Burial feat. Four Tet"), ("TRACKNUMBER", "2")]);
        let found = scan(root).findings.remove(0);
        assert_eq!((found.blocked, found.changes.len()), (Some(Blocked::NoAlbumArtist), 0));
        assert!(matches!(apply(root, &found), Err(ApplyError::Blocked)));
    }

    /// One track of an album, as its own copy tags it.
    fn song(dir: &Path, n: u32, title: &str, album_artist: &str, date: &str, release: Option<&str>) {
        let n = n.to_string();
        let mut pairs = vec![
            ("ALBUM", "Dizzy Up the Girl"),
            ("ALBUMARTIST", album_artist),
            ("ARTIST", album_artist),
            ("TITLE", title),
            ("TRACKNUMBER", n.as_str()),
            ("DATE", date),
        ];
        if let Some(release) = release {
            pairs.push(("MUSICBRAINZ_ALBUMID", release));
        }
        flac(&dir.join(format!("{n:0>2} - {title}.flac")), &pairs);
    }

    /// Songs added later from another copy, in a folder of their own: "The" in the
    /// artist, another year and another release id. They fill the album in, so it's a
    /// split, and the fix makes them one album.
    #[test]
    fn songs_added_from_another_copy_are_found_as_a_split() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let first = root.join("Goo Goo Dolls/Dizzy Up the Girl");
        for (n, title) in [(1, "Dizzy"), (2, "Slide"), (3, "Broadway"), (4, "January Friend")] {
            song(&first, n, title, "Goo Goo Dolls", "1998", Some("aaaa"));
        }
        let added = root.join("The Goo Goo Dolls/Dizzy Up the Girl");
        for (n, title) in [(7, "Amigone"), (11, "Iris")] {
            song(&added, n, title, "The Goo Goo Dolls", "2008", Some("bbbb"));
        }
        let scan = scan(root);
        assert_eq!(scan.findings.len(), 1, "{:?}", scan.findings);
        let found = &scan.findings[0];
        assert_eq!(found.pieces, 2);
        assert_eq!(found.folders.len(), 2);
        assert_eq!(found.blocked, None);
        assert_eq!(found.files.len(), 6);
        assert_eq!(found.changes.len(), 2, "the fewer tracks take the album's tags");
        assert!(found.changes.iter().all(|c| c.file.starts_with("The Goo Goo Dolls/")));

        apply(root, found).unwrap();
        let mut keys: BTreeSet<String> = BTreeSet::new();
        for dir in [&first, &added] {
            keys.extend(album_tags::albums_in(dir).into_keys());
        }
        assert_eq!(keys.len(), 1, "one album in Navidrome");
        assert!(super::scan(root).findings.is_empty());
    }

    /// Two whole editions of one album share their songs: they stay two albums.
    #[test]
    fn two_whole_editions_are_no_split() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (folder, date, release) in [("Dizzy Up the Girl (1998)", "1998", "aaaa"), ("Dizzy (2018)", "2018", "cccc")]
        {
            let dir = root.join("Goo Goo Dolls").join(folder);
            for (n, title) in [(1, "Dizzy"), (2, "Slide"), (11, "Iris")] {
                song(&dir, n, title, "Goo Goo Dolls", date, Some(release));
            }
        }
        assert!(scan(root).findings.is_empty());
    }
}
