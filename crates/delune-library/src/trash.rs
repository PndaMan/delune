//! Where files delune takes out of the library go instead of being deleted.
//!
//! `<library>/.delune-trash/<batch>/<path in the library>`: on the library's own
//! filesystem (so a move is instant and needs no space), hidden, and ignored by
//! Navidrome through an `.ndignore` file. A batch can be put back as it was.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DIR: &str = ".delune-trash";

/// In a batch: the files a fix moved within the library, one `from\tto` per line, so
/// undoing the batch can move them back.
const MOVES: &str = ".delune-moves";

/// A name for a new batch: sorts by time, unique within the process.
#[must_use]
pub fn batch_name() -> String {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{secs}-{n}")
}

fn safe(relative: &str) -> io::Result<&Path> {
    let path = Path::new(relative);
    if relative.is_empty()
        || !path.components().all(|c| matches!(c, Component::Normal(_)))
        || path.components().next().is_some_and(|c| c.as_os_str() == DIR)
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not a library path: {relative}")));
    }
    Ok(path)
}

/// Whether `relative` is a plain path inside the library, outside the trash.
#[must_use]
pub fn is_safe(relative: &str) -> bool {
    safe(relative).is_ok()
}

/// In a batch: files a fix added to the library (such as a new cover), one `path\tsize`
/// per line, which undoing the batch takes away again.
const ADDED: &str = ".delune-added";

/// Note that `batch` added `relative` (a new file in the library).
///
/// # Errors
///
/// When the note can't be written.
pub fn record_added(root: &Path, batch: &str, relative: &str) -> io::Result<()> {
    let size = fs::metadata(root.join(safe(relative)?))?.len();
    note(root, batch, ADDED, &format!("{relative}\t{size}"))
}

/// Add `line` to batch `batch`'s record `record` (a `.delune-` name).
pub(crate) fn note(root: &Path, batch: &str, record: &str, line: &str) -> io::Result<()> {
    use std::io::Write as _;
    let dir = prepare(root)?.join(batch);
    fs::create_dir_all(&dir)?;
    let mut file = fs::OpenOptions::new().create(true).append(true).open(dir.join(record))?;
    writeln!(file, "{line}")
}

/// The lines of batch `batch`'s record `record`, oldest first.
pub(crate) fn notes(root: &Path, batch: &str, record: &str) -> Vec<String> {
    let text = fs::read_to_string(root.join(DIR).join(batch).join(record)).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

/// What a batch added, with each file's size then (batches from before sizes were noted have none).
fn added(root: &Path, batch: &str) -> Vec<(String, Option<u64>)> {
    let notes = notes(root, batch, ADDED).into_iter();
    let files = notes.map(|line| match line.rsplit_once('\t').map(|(path, size)| (path.to_owned(), size.parse())) {
        Some((path, Ok(size))) => (path, Some(size)),
        _ => (line, None),
    });
    files.filter(|(path, _)| safe(path).is_ok()).collect()
}

fn prepare(root: &Path) -> io::Result<PathBuf> {
    let trash = root.join(DIR);
    fs::create_dir_all(&trash)?;
    let ignore = trash.join(".ndignore");
    if !ignore.exists() {
        // Navidrome skips a folder holding this file (and everything under it).
        fs::write(ignore, "*\n")?;
    }
    Ok(trash)
}

/// Move `relative` (a file in the library) into trash batch `batch`, with any files
/// beside it that share its name (lyrics, cue sheets). Returns what moved, as
/// library-relative paths.
///
/// # Errors
///
/// When the path isn't a plain file inside the library, or a move fails (anything
/// already moved stays in the trash batch and is reported by [`contents`]).
pub fn put(root: &Path, relative: &str, batch: &str) -> io::Result<Vec<String>> {
    let path = safe(relative)?;
    let source = root.join(path);
    let meta = fs::symlink_metadata(&source)?;
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not a file: {relative}")));
    }
    let target_dir = prepare(root)?.join(batch);
    let mut moved = Vec::new();
    let stem = source.file_stem().map(std::ffi::OsStr::to_os_string);
    let mut companions = Vec::new();
    if let (Some(parent), Some(stem)) = (source.parent(), stem) {
        let mut others_remain = false;
        for entry in fs::read_dir(parent)?.flatten() {
            let p = entry.path();
            if p == source || !p.is_file() || p.file_stem() != Some(stem.as_os_str()) {
                continue;
            }
            // Another copy of the track in another format isn't a companion, and it
            // keeps the lyrics they share.
            if crate::health::is_audio(&p) {
                others_remain = true;
            } else {
                companions.push(p);
            }
        }
        if others_remain {
            companions.clear();
        }
    }
    for file in std::iter::once(source.clone()).chain(companions) {
        let Ok(inside) = file.strip_prefix(root) else { continue };
        let destination = target_dir.join(inside);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&file, &destination)?;
        moved.push(inside.to_string_lossy().replace('\\', "/"));
    }
    Ok(moved)
}

/// Move the folder `relative` (an album in the library) into trash batch `batch`
/// whole, in one rename. An artist folder it leaves empty goes too. Returns what moved,
/// as library-relative paths.
///
/// # Errors
///
/// When the path isn't a plain folder inside the library, or the move fails (nothing
/// moved then).
pub fn put_folder(root: &Path, relative: &str, batch: &str) -> io::Result<Vec<String>> {
    let path = safe(relative)?;
    safe(batch)?;
    let source = root.join(path);
    if !fs::symlink_metadata(&source)?.is_dir() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not a folder: {relative}")));
    }
    let destination = prepare(root)?.join(batch).join(path);
    if destination.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("already in the trash: {relative}")));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&source, &destination)?;
    if let Some(parent) = source.parent().filter(|p| *p != root) {
        // Only succeeds when empty.
        let _ = fs::remove_dir(parent);
    }
    let prefix = format!("{}/", relative.trim_end_matches('/'));
    Ok(contents(root, batch).into_iter().filter(|p| p.starts_with(&prefix)).collect())
}

/// Note that `from` was moved to `to` (both library-relative) as part of `batch`.
///
/// # Errors
///
/// When the note can't be written.
pub fn record_move(root: &Path, batch: &str, from: &str, to: &str) -> io::Result<()> {
    use std::io::Write as _;
    safe(from)?;
    safe(to)?;
    let dir = prepare(root)?.join(batch);
    fs::create_dir_all(&dir)?;
    let mut file = fs::OpenOptions::new().create(true).append(true).open(dir.join(MOVES))?;
    writeln!(file, "{from}\t{to}")
}

fn moves(root: &Path, batch: &str) -> Vec<(String, String)> {
    let text = fs::read_to_string(root.join(DIR).join(batch).join(MOVES)).unwrap_or_default();
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(from, to)| safe(from).is_ok() && safe(to).is_ok())
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .collect()
}

/// A batch's own notes (moves, tag changes) live beside its files as hidden files.
fn is_record(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(".delune-"))
}

/// Library-relative paths of everything in a batch.
#[must_use]
pub fn contents(root: &Path, batch: &str) -> Vec<String> {
    let base = root.join(DIR).join(batch);
    let mut out = Vec::new();
    let mut stack = vec![base.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if !(p.parent() == Some(base.as_path()) && is_record(&p))
                && let Ok(inside) = p.strip_prefix(&base)
            {
                out.push(inside.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// Put a batch back where it came from, and undo the moves it recorded. Files whose
/// place is taken again stay where they are; their paths are returned.
///
/// # Errors
///
/// When the batch name isn't a plain name.
pub fn restore(root: &Path, batch: &str) -> io::Result<Vec<String>> {
    safe(batch)?;
    let base = root.join(DIR).join(batch);
    let mut left = Vec::new();
    // What the batch added goes first, so what it replaced can take its place again.
    // Someone's own file that took its name since stays.
    for (relative, size) in added(root, batch) {
        let path = root.join(&relative);
        if fs::metadata(&path).is_ok_and(|m| m.is_file() && size.is_none_or(|size| m.len() == size)) {
            let _ = fs::remove_file(path);
        }
    }
    // Files moved within the library go back where they were, newest move first.
    for (from, to) in moves(root, batch).into_iter().rev() {
        let (was, now) = (root.join(&from), root.join(&to));
        if !now.exists() || was.exists() {
            left.push(to);
            continue;
        }
        if let Some(parent) = was.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(&now, &was).is_err() {
            left.push(to);
        } else if let Some(parent) = now.parent() {
            // A folder the fix filled and that's now empty again.
            let _ = fs::remove_dir(parent);
        }
    }
    for relative in contents(root, batch) {
        let from = base.join(&relative);
        let to = root.join(&relative);
        if to.exists() {
            left.push(relative);
            continue;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(&from, &to).is_err() {
            left.push(relative);
        }
    }
    if left.is_empty() {
        let _ = fs::remove_dir_all(&base);
    }
    Ok(left)
}

/// In a batch: what someone must be allowed to do to undo it, one line per fix it
/// holds (`delete` or `admin`).
const NEED: &str = ".delune-need";

/// Note that undoing batch `batch` needs `need` (`delete` or `admin`). Nothing is noted
/// for a batch that isn't there.
///
/// # Errors
///
/// When the note can't be written.
pub fn record_need(root: &Path, batch: &str, need: &str) -> io::Result<()> {
    safe(batch)?;
    if !root.join(DIR).join(batch).is_dir() {
        return Ok(());
    }
    note(root, batch, NEED, need)
}

/// What undoing batch `batch` needs: `admin` when any fix in it did, `delete` when all
/// said so, `None` when nothing was noted (a batch from before this was kept).
#[must_use]
pub fn need(root: &Path, batch: &str) -> Option<&'static str> {
    if safe(batch).is_err() {
        return None;
    }
    let lines = notes(root, batch, NEED);
    if lines.iter().any(|l| l.trim() == "admin") {
        Some("admin")
    } else if !lines.is_empty() && lines.iter().all(|l| l.trim() == "delete") {
        Some("delete")
    } else {
        None
    }
}

/// What a batch did, in a sentence.
const ABOUT: &str = ".delune-about";

/// Say what batch `batch` is for, so the trash can show it.
pub fn describe(root: &Path, batch: &str, label: &str) {
    let Ok(dir) = prepare(root).map(|t| t.join(batch)) else { return };
    let _ = fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join(ABOUT), label));
}

/// One thing a batch changed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    /// `removed` (in the trash), `moved` or `retagged`.
    pub kind: String,
    /// Library-relative.
    pub path: String,
    /// Where a moved file went.
    pub to: Option<String>,
}

/// A batch in the trash.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Batch {
    pub id: String,
    /// Unix seconds.
    pub created_at: u64,
    pub label: Option<String>,
    pub changes: Vec<Change>,
}

fn changes(root: &Path, batch: &str) -> Vec<Change> {
    let base = root.join(DIR).join(batch);
    let mut out: Vec<Change> =
        contents(root, batch).into_iter().map(|path| Change { kind: "removed".into(), path, to: None }).collect();
    out.extend(moves(root, batch).into_iter().map(|(from, to)| Change {
        kind: "moved".into(),
        path: from,
        to: Some(to),
    }));
    let tags = fs::read_to_string(base.join(".delune-tags")).unwrap_or_default();
    let mut retagged: Vec<String> = tags
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v.get("file").and_then(|f| f.as_str()).map(str::to_owned))
        .collect();
    retagged.extend(crate::tidy::retitled(root, batch));
    retagged.extend(crate::album_tags::backed_up(root, batch));
    retagged.sort();
    retagged.dedup();
    out.extend(retagged.into_iter().map(|path| Change { kind: "retagged".into(), path, to: None }));
    out.extend(added(root, batch).into_iter().map(|(path, _)| Change { kind: "added".into(), path, to: None }));
    out
}

/// The batches in the trash that changed anything, newest first.
#[must_use]
pub fn batches(root: &Path) -> Vec<Batch> {
    newest(root, usize::MAX)
}

/// The newest `most` batches that changed anything, reading no more of the trash than that takes.
#[must_use]
pub fn newest(root: &Path, most: usize) -> Vec<Batch> {
    let Ok(entries) = fs::read_dir(root.join(DIR)) else { return Vec::new() };
    let mut found: Vec<(u64, String)> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            Some((id.split('-').next()?.parse::<u64>().ok()?, id))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found
        .into_iter()
        .filter_map(|(created_at, id)| {
            let changes = changes(root, &id);
            let label = fs::read_to_string(root.join(DIR).join(&id).join(ABOUT)).ok().map(|l| l.trim().to_owned());
            (!changes.is_empty()).then_some(Batch { id, created_at, label, changes })
        })
        .take(most)
        .collect()
}

/// Make batch `from` part of `into`, so undoing `into` undoes both.
///
/// # Errors
///
/// When something couldn't be moved over: what's left in `from` still undoes by itself.
pub fn absorb(root: &Path, from: &str, into: &str) -> io::Result<()> {
    use std::io::Write as _;
    safe(from)?;
    safe(into)?;
    let trash = prepare(root)?;
    let (source, target) = (trash.join(from), trash.join(into));
    if !source.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(&target)?;
    for entry in fs::read_dir(&source)?.flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        if !path.is_file() || !is_record(&path) || name == ABOUT {
            continue;
        }
        // One line per change, oldest first, so this fix's go after what's there.
        let mut notes = fs::OpenOptions::new().create(true).append(true).open(target.join(&name))?;
        notes.write_all(&fs::read(&path)?)?;
        notes.sync_all()?;
        fs::remove_file(&path)?;
    }
    for relative in contents(root, from) {
        let to = target.join(&relative);
        if to.exists() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("already in the trash: {relative}")));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(source.join(&relative), to)?;
    }
    fs::remove_dir_all(source)
}

/// Remove batches older than `age`. Only ever touches the trash folder.
pub fn purge(root: &Path, age: Duration) {
    let Ok(entries) = fs::read_dir(root.join(DIR)) else { return };
    let cutoff = SystemTime::now().checked_sub(age).and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let Some(cutoff) = cutoff else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(secs) = name.split('-').next().and_then(|s| s.parse::<u64>().ok()) else { continue };
        if secs < cutoff.as_secs() && entry.path().is_dir() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_says_the_strictest_need_of_its_fixes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let batch = batch_name();
        assert_eq!(need(root, &batch), None, "no batch");
        record_need(root, &batch, "delete").unwrap();
        assert_eq!(need(root, &batch), None, "nothing noted for a batch that isn't there");
        fs::create_dir_all(root.join(DIR).join(&batch)).unwrap();
        assert_eq!(need(root, &batch), None, "an older batch says nothing");
        record_need(root, &batch, "delete").unwrap();
        assert_eq!(need(root, &batch), Some("delete"));
        record_need(root, &batch, "admin").unwrap();
        assert_eq!(need(root, &batch), Some("admin"));
        let other = batch_name();
        fs::create_dir_all(root.join(DIR).join(&other)).unwrap();
        record_need(root, &other, "something else").unwrap();
        assert_eq!(need(root, &other), None, "anything unknown is nobody's but an admin's");
        assert_eq!(need(root, "../x"), None);
    }

    #[test]
    fn puts_files_and_their_companions_away_and_back() {
        let root = tempfile::tempdir().unwrap();
        let album = root.path().join("Artist/Album");
        fs::create_dir_all(&album).unwrap();
        fs::write(album.join("01 - Song.mp3"), "old").unwrap();
        fs::write(album.join("01 - Song.lrc"), "lyrics").unwrap();
        fs::write(album.join("02 - Other.flac"), "keep").unwrap();

        let batch = batch_name();
        let mut moved = put(root.path(), "Artist/Album/01 - Song.mp3", &batch).unwrap();
        moved.sort();
        assert_eq!(moved, ["Artist/Album/01 - Song.lrc", "Artist/Album/01 - Song.mp3"]);
        assert!(!album.join("01 - Song.mp3").exists() && album.join("02 - Other.flac").exists());
        assert!(root.path().join(DIR).join(".ndignore").exists());
        assert_eq!(contents(root.path(), &batch).len(), 2);

        assert!(put(root.path(), "../outside.mp3", &batch).is_err());
        assert!(put(root.path(), ".delune-trash/x", &batch).is_err());
        assert!(put(root.path(), "Artist/Album", &batch).is_err(), "folders aren't trashed");

        assert!(restore(root.path(), &batch).unwrap().is_empty());
        assert_eq!(fs::read_to_string(album.join("01 - Song.mp3")).unwrap(), "old");
        assert!(!root.path().join(DIR).join(&batch).exists());
    }

    #[test]
    fn whole_albums_go_to_the_trash_and_come_back() {
        let root = tempfile::tempdir().unwrap();
        let album = root.path().join("Artist/Album");
        fs::create_dir_all(album.join("CD2")).unwrap();
        fs::write(album.join("01.flac"), "one").unwrap();
        fs::write(album.join("CD2/01.flac"), "two").unwrap();
        fs::write(album.join("cover.jpg"), "art").unwrap();

        let batch = batch_name();
        let moved = put_folder(root.path(), "Artist/Album", &batch).unwrap();
        assert_eq!(moved, ["Artist/Album/01.flac", "Artist/Album/CD2/01.flac", "Artist/Album/cover.jpg"]);
        assert!(!root.path().join("Artist").exists(), "the empty artist folder went too");
        assert!(put_folder(root.path(), "Artist/Album", &batch).is_err(), "nothing left to move");
        assert!(put_folder(root.path(), "../Album", &batch).is_err());
        assert!(put_folder(root.path(), ".delune-trash", &batch).is_err());

        assert!(restore(root.path(), &batch).unwrap().is_empty());
        assert_eq!(fs::read_to_string(album.join("CD2/01.flac")).unwrap(), "two");
        assert_eq!(fs::read_to_string(album.join("cover.jpg")).unwrap(), "art");
        assert!(!root.path().join(DIR).join(&batch).exists());
    }

    #[test]
    fn two_batches_made_one_go_back_together() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        for album in ["A/One", "B/Two"] {
            fs::create_dir_all(root.join(album)).unwrap();
            fs::write(root.join(album).join("01.flac"), album).unwrap();
            fs::write(root.join(album).join("02.flac"), album).unwrap();
        }
        let (all, one, two) = ("100-0", "100-0-1", "100-0-2");
        for (batch, album) in [(one, "A/One"), (two, "B/Two")] {
            put(root, &format!("{album}/01.flac"), batch).unwrap();
            fs::rename(root.join(album).join("02.flac"), root.join(album).join("03.flac")).unwrap();
            record_move(root, batch, &format!("{album}/02.flac"), &format!("{album}/03.flac")).unwrap();
            fs::write(root.join(album).join("cover.jpg"), "art").unwrap();
            record_added(root, batch, &format!("{album}/cover.jpg")).unwrap();
            describe(root, batch, album);
            absorb(root, batch, all).unwrap();
        }
        describe(root, all, "Fixed 2 albums");
        let kept = batches(root);
        assert_eq!(kept.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), [all], "one row in Recent changes");
        assert_eq!((kept[0].label.as_deref(), kept[0].changes.len()), (Some("Fixed 2 albums"), 6));

        assert!(restore(root, all).unwrap().is_empty());
        for album in ["A/One", "B/Two"] {
            assert_eq!(fs::read_to_string(root.join(album).join("01.flac")).unwrap(), album);
            assert!(root.join(album).join("02.flac").exists() && !root.join(album).join("03.flac").exists());
            assert!(!root.join(album).join("cover.jpg").exists());
        }
    }

    #[test]
    fn a_file_someone_put_in_an_added_ones_place_stays() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        for (name, now, stays) in [("cover.jpg", "their own", true), ("cover.png", "art", false)] {
            fs::write(root.join(name), "art").unwrap();
            record_added(root, "100-0", name).unwrap();
            fs::write(root.join(name), now).unwrap();
            assert!(restore(root, "100-0").unwrap().is_empty());
            assert_eq!(root.join(name).exists(), stays, "{name}");
        }
        // Noted before sizes were.
        fs::write(root.join("cover.png"), "art").unwrap();
        note(root, "100-1", ADDED, "cover.png").unwrap();
        restore(root, "100-1").unwrap();
        assert!(!root.join("cover.png").exists());
    }

    #[test]
    fn the_newest_batches_come_first_and_empty_ones_dont_count() {
        let root = tempfile::tempdir().unwrap();
        let trash = root.path().join(DIR);
        for (id, files) in [("100-0", 1), ("300-0", 0), ("200-0", 1), ("200-1", 1)] {
            fs::create_dir_all(trash.join(id)).unwrap();
            for n in 0..files {
                fs::write(trash.join(id).join(format!("{n}.flac")), "x").unwrap();
            }
        }
        let ids = |batches: Vec<Batch>| batches.into_iter().map(|b| b.id).collect::<Vec<_>>();
        assert_eq!(ids(newest(root.path(), 2)), ["200-1", "200-0"]);
        assert_eq!(ids(batches(root.path())), ["200-1", "200-0", "100-0"]);
    }

    #[test]
    fn purging_only_removes_old_batches() {
        let root = tempfile::tempdir().unwrap();
        let trash = root.path().join(DIR);
        fs::create_dir_all(trash.join("100-0")).unwrap();
        fs::create_dir_all(trash.join(batch_name())).unwrap();
        purge(root.path(), Duration::from_secs(3600));
        let left: Vec<_> = fs::read_dir(&trash).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1);
    }
}
