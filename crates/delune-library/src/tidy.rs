//! Making one folder one album.
//!
//! Players group tracks into albums by their tags, not their folder: album title,
//! album artist, release date and MusicBrainz release id. Tracks that arrived from
//! different places (a download, beets, another rip) disagree on those, so one folder
//! shows up as several albums, and a track tagged for another album can sit in it.
//!
//! [`look`] says what's inconsistent; [`tidy`] makes every track agree on the album
//! most of them already name, and moves tracks of other albums to those albums'
//! folders. Every tag it changes is recorded, so [`undo`] can put them back.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lofty::config::{ParseOptions, WriteOptions};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};
use serde::{Deserialize, Serialize};

use crate::album_tags::Field;
use crate::merge::{album_folders, album_key};
use crate::trash;

/// What a track says about the album it's on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub album: Option<String>,
    /// Every album artist value, as stored (some taggers store the same name twice).
    pub album_artists: Vec<String>,
    pub artist: Option<String>,
    pub date: Option<String>,
    pub release_date: Option<String>,
    /// The separate year tag; players read it as a date too.
    #[serde(default)]
    pub year: Option<String>,
    /// Every original-date value, in order: players read the first, so the order counts.
    #[serde(default)]
    pub original_dates: Vec<String>,
    pub release_id: Option<String>,
    pub release_group_id: Option<String>,
    pub release_artist_id: Option<String>,
}

fn primary(file: &mut lofty::file::TaggedFile) -> &mut Tag {
    if file.primary_tag().is_none() {
        let tag_type = file.primary_tag_type();
        file.insert_tag(Tag::new(tag_type));
    }
    file.primary_tag_mut().expect("a primary tag was just inserted")
}

fn clean(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
}

/// Read a track's album identity, without decoding audio properties.
///
/// # Errors
///
/// When the file can't be read as tagged audio.
pub fn identity(path: &Path) -> Result<Identity, String> {
    let file = Probe::open(path)
        .map_err(|e| e.to_string())?
        .options(ParseOptions::new().read_properties(false))
        .read()
        .map_err(|e| e.to_string())?;
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else { return Ok(Identity::default()) };
    Ok(Identity {
        album: clean(tag.album().as_deref()),
        album_artists: tag
            .get_strings(ItemKey::AlbumArtist)
            .flat_map(|v| v.split(';'))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect(),
        artist: clean(tag.artist().as_deref()),
        date: clean(tag.get_string(ItemKey::RecordingDate)),
        release_date: clean(tag.get_string(ItemKey::ReleaseDate)),
        year: clean(tag.get_string(ItemKey::Year)),
        original_dates: tag
            .get_strings(ItemKey::OriginalReleaseDate)
            .flat_map(|v| v.split(';'))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect(),
        release_id: clean(tag.get_string(ItemKey::MusicBrainzReleaseId)),
        release_group_id: clean(tag.get_string(ItemKey::MusicBrainzReleaseGroupId)),
        release_artist_id: clean(tag.get_string(ItemKey::MusicBrainzReleaseArtistId)),
    })
}

/// The album artist a track really has: its values without repeats, or its artist.
fn album_artist(id: &Identity) -> Option<String> {
    let mut seen: Vec<&str> = Vec::new();
    for value in &id.album_artists {
        if !seen.iter().any(|s| s.eq_ignore_ascii_case(value)) {
            seen.push(value);
        }
    }
    if seen.is_empty() { id.artist.clone() } else { Some(seen.join("; ")) }
}

fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for value in values {
        match counts.iter_mut().find(|(v, _)| *v == value) {
            Some((_, n)) => *n += 1,
            None => counts.push((value, 1)),
        }
    }
    // Most common; the first seen wins a tie, so the answer doesn't wobble.
    counts.iter().enumerate().max_by_key(|(i, (_, n))| (*n, std::cmp::Reverse(*i))).map(|(_, (v, _))| (*v).to_owned())
}

/// The album a folder should be, and how its tracks fall short of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub album: String,
    pub album_artist: Option<String>,
    pub date: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub original_dates: Vec<String>,
    /// Kept only when every track that has one agrees.
    pub release_id: Option<String>,
    /// Likewise; players use it to tell album artists apart.
    pub release_artist_id: Option<String>,
    /// Library-relative tracks whose album tags differ from the above.
    pub retag: Vec<String>,
    /// Library-relative tracks tagged for another album.
    pub strays: Vec<String>,
    /// Every album-level tag the album's tracks are made to carry.
    #[serde(default)]
    pub tags: crate::album_tags::Values,
}

impl Look {
    #[must_use]
    pub fn is_tidy(&self) -> bool {
        self.retag.is_empty() && self.strays.is_empty()
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn audio(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().map(|e| e.path()).filter(|p| p.is_file() && crate::health::is_audio(p)).collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Work out the album `dir` holds and which tracks disagree with it. `None` when the
/// folder has no readable tagged audio.
#[must_use]
pub fn look(root: &Path, dir: &Path) -> Option<Look> {
    let tracks: Vec<(PathBuf, Identity)> =
        audio(dir).into_iter().filter_map(|p| identity(&p).ok().map(|id| (p, id))).collect();
    if tracks.is_empty() {
        return None;
    }
    // The album most tracks name; the folder's own name settles a tie.
    let folder_key = dir.file_name().and_then(|n| n.to_str()).map(album_key).unwrap_or_default();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for (_, id) in &tracks {
        if let Some(album) = &id.album {
            *by_key.entry(album_key(album)).or_default() += 1;
        }
    }
    let majority = by_key
        .iter()
        .max_by_key(|(k, n)| (**n, **k == folder_key, std::cmp::Reverse((*k).clone())))
        .map_or_else(|| folder_key.clone(), |(k, _)| k.clone());
    // Most tracks misspelling the album the folder is named for: the folder's spelling
    // wins, and of the misspelt tracks those that fit it join it. A track that spells the
    // folder's name is never respelt.
    let spelling = |key: &str| tracks.iter().find_map(|(_, id)| id.album.as_deref().filter(|a| album_key(a) == key));
    let backed = by_key.contains_key(&folder_key)
        && matches!((spelling(&folder_key), spelling(&majority)), (Some(f), Some(m)) if f == m || crate::typo::misspelt(f, m));
    let main_key = if backed { &folder_key } else { &majority };
    let (mut members, others): (Vec<&(PathBuf, Identity)>, Vec<_>) =
        tracks.iter().partition(|(_, id)| id.album.as_deref().is_none_or(|a| album_key(a) == *main_key));
    let mut reads: Vec<(PathBuf, crate::album_tags::Read)> =
        members.iter().filter_map(|(p, _)| crate::album_tags::read(p).ok().map(|r| (p.clone(), r))).collect();
    // A track whose album is a misspelling of this one is this album's, retagged in place.
    let candidates: Vec<&(PathBuf, Identity)> = others
        .iter()
        .copied()
        .filter(|(_, id)| id.album.as_deref().is_none_or(|a| album_key(a) != folder_key))
        .collect();
    let misspelled = crate::typo::misspellings(&reads, &candidates, backed);
    // The album's tags come whole from one of its tracks: the one whose Navidrome album
    // most of them are in. Every track that says anything else gets that set.
    let only_reads: Vec<crate::album_tags::Read> = reads.iter().map(|(_, r)| r.clone()).collect();
    // The folder's own spelling, case and all, when it names this album.
    let named =
        dir.file_name().and_then(|n| n.to_str()).map(crate::merge::album_name).filter(|n| album_key(n) == *main_key);
    let mut tags = crate::album_tags::reference_named(&only_reads, named);
    let album = most_common(members.iter().filter_map(|(_, id)| id.album.as_deref()))
        .or_else(|| dir.file_name().and_then(|n| n.to_str()).map(str::to_owned))
        .unwrap_or_default();
    let (taken, others): (Vec<_>, Vec<_>) = others.into_iter().partition(|(p, _)| misspelled.contains(p));
    for track in taken {
        if let Ok(read) = crate::album_tags::read(&track.0) {
            reads.push((track.0.clone(), read));
        }
        members.push(track);
    }
    reads.sort_by(|a, b| a.0.cmp(&b.0));
    tags.entry(Field::Album).or_insert_with(|| vec![album.clone()]);
    if let std::collections::btree_map::Entry::Vacant(slot) = tags.entry(Field::AlbumArtist) {
        let artists: Vec<String> = members.iter().filter_map(|(_, id)| album_artist(id)).collect();
        if let Some(artist) = most_common(artists.iter().map(String::as_str)) {
            slot.insert(vec![artist]);
        }
    }
    let first = |f: Field| tags.get(&f).and_then(|v| v.first()).cloned();
    let retag = reads
        .iter()
        .filter(|(_, read)| {
            crate::album_tags::for_tag(&read.values, read.tag_type) != crate::album_tags::for_tag(&tags, read.tag_type)
        })
        .map(|(p, _)| relative(root, p))
        .collect();
    let strays = others.iter().map(|(p, _)| relative(root, p)).collect();
    Some(Look {
        album: first(Field::Album).unwrap_or(album),
        album_artist: tags
            .get(&Field::AlbumArtist)
            .and_then(|v| album_artist(&Identity { album_artists: v.clone(), ..Identity::default() })),
        date: first(Field::Date),
        release_date: first(Field::ReleaseDate),
        year: first(Field::Year),
        original_dates: tags.get(&Field::OriginalDate).cloned().unwrap_or_default(),
        release_id: first(Field::ReleaseId),
        release_artist_id: first(Field::ReleaseArtistId),
        retag,
        strays,
        tags,
    })
}

/// A safe folder name for an album.
fn folder_name(album: &str) -> String {
    let name: String =
        album
            .chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
    let name = name.trim().trim_end_matches(['.', ' ']).to_owned();
    if name.is_empty() || name.starts_with('.') { format!("_{name}") } else { name }
}

/// A track's album tags before [`tidy`] changed them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Before {
    file: String,
    identity: Identity,
    /// Older records didn't keep the year, so undoing them leaves it alone.
    #[serde(default)]
    with_year: bool,
}

const TAGS: &str = ".delune-tags";

fn set(tag: &mut Tag, key: ItemKey, value: Option<&str>) {
    tag.remove_key(key);
    if let Some(value) = value {
        tag.insert_text(key, value.to_owned());
    }
}

fn write(path: &Path, id: &Identity, with_year: bool) -> Result<(), String> {
    let mut file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tag = primary(&mut file);
    set(tag, ItemKey::AlbumTitle, id.album.as_deref());
    tag.remove_key(ItemKey::AlbumArtist);
    for artist in &id.album_artists {
        tag.push(lofty::tag::TagItem::new(ItemKey::AlbumArtist, lofty::tag::ItemValue::Text(artist.clone())));
    }
    set(tag, ItemKey::RecordingDate, id.date.as_deref());
    set(tag, ItemKey::ReleaseDate, id.release_date.as_deref());
    if with_year {
        set(tag, ItemKey::Year, id.year.as_deref());
    }
    tag.remove_key(ItemKey::OriginalReleaseDate);
    for date in &id.original_dates {
        tag.push(lofty::tag::TagItem::new(ItemKey::OriginalReleaseDate, lofty::tag::ItemValue::Text(date.clone())));
    }
    set(tag, ItemKey::MusicBrainzReleaseId, id.release_id.as_deref());
    set(tag, ItemKey::MusicBrainzReleaseGroupId, id.release_group_id.as_deref());
    set(tag, ItemKey::MusicBrainzReleaseArtistId, id.release_artist_id.as_deref());
    file.save_to_path(path, WriteOptions::default()).map_err(|e| e.to_string())
}

/// Set the year and/or album artist of the album `files` (library-relative) make up.
/// Every track gets the album's whole set of album tags, with these changed, so they
/// keep agreeing; their old tags are kept in trash batch `batch` so [`undo`] can put
/// them back. Returns how many tracks changed.
///
/// # Errors
///
/// When a track can't be read or written, after which every track is as it was.
pub fn set_album_fields(
    root: &Path,
    files: &[String],
    year: Option<&str>,
    album_artist: Option<&str>,
    batch: &str,
) -> io::Result<usize> {
    let paths: Vec<PathBuf> = files.iter().filter(|f| trash::is_safe(f)).map(|f| root.join(f)).collect();
    let reads: Vec<crate::album_tags::Read> =
        paths.iter().map(|p| crate::album_tags::read(p).map_err(io::Error::other)).collect::<io::Result<_>>()?;
    let mut tags = crate::album_tags::reference(&reads);
    if let Some(year) = year {
        tags.insert(Field::Year, vec![year.to_owned()]);
        // Players read the date first: it says the same year.
        let keeps = tags.get(&Field::Date).and_then(|d| d.first()).is_some_and(|d| d.starts_with(year));
        if !keeps {
            tags.insert(Field::Date, vec![year.to_owned()]);
        }
    }
    if let Some(artist) = album_artist {
        tags.insert(Field::AlbumArtist, vec![artist.to_owned()]);
    }
    let done = crate::album_tags::harmonise(root, &paths, &tags, batch).map_err(io::Error::other)?;
    Ok(done.retagged)
}

/// A track's title before a fix changed it.
#[derive(Serialize, Deserialize)]
struct TitleBefore {
    file: String,
    title: Option<String>,
}

const TITLES: &str = ".delune-titles";

fn write_title(path: &Path, title: Option<&str>) -> Result<(), String> {
    let mut file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    set(primary(&mut file), ItemKey::TrackTitle, title);
    file.save_to_path(path, WriteOptions::default()).map_err(|e| e.to_string())
}

/// Set one track's title (library-relative), keeping the old one in trash batch
/// `batch` so [`undo`] can put it back.
///
/// # Errors
///
/// When the track can't be read or written, or the record can't be kept.
pub fn set_title(root: &Path, relative: &str, title: &str, batch: &str) -> io::Result<bool> {
    use std::io::Write as _;
    let path = root.join(relative);
    let file = Probe::open(&path)
        .and_then(|p| p.options(ParseOptions::new().read_properties(false)).read())
        .map_err(io::Error::other)?;
    let before = file.primary_tag().or_else(|| file.first_tag()).and_then(|t| clean(t.title().as_deref()));
    if before.as_deref() == Some(title) {
        return Ok(false);
    }
    let dir = root.join(trash::DIR).join(batch);
    fs::create_dir_all(&dir)?;
    let mut log = fs::OpenOptions::new().create(true).append(true).open(dir.join(TITLES))?;
    let line =
        serde_json::to_string(&TitleBefore { file: relative.to_owned(), title: before }).map_err(io::Error::other)?;
    writeln!(log, "{line}")?;
    write_title(&path, Some(title)).map_err(io::Error::other)?;
    Ok(true)
}

/// The tracks whose titles batch `batch` changed, library-relative.
#[must_use]
pub fn retitled(root: &Path, batch: &str) -> Vec<String> {
    let text = fs::read_to_string(root.join(trash::DIR).join(batch).join(TITLES)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str::<TitleBefore>(l).ok()).map(|b| b.file).collect()
}

/// What [`tidy`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidied {
    pub retagged: usize,
    /// Tracks moved to the folder of the album they're tagged for.
    pub moved_out: usize,
    /// Tracks of another album with no folder to go to; left where they are.
    pub left: Vec<String>,
}

/// Where stray track `path` in `dir` goes: a folder holding that very edition, or a
/// new one named for its album. `None` when it can't say which album it's on, or a
/// folder by that name holds another edition.
fn home_for(root: &Path, dir: &Path, path: &Path) -> Option<PathBuf> {
    let id = identity(path).ok()?;
    let (album, artist) = (id.album.clone()?, album_artist(&id)?);
    // Only to a folder holding that very edition; never to one that merely shares
    // its name.
    let edition = crate::album_tags::read(path)
        .ok()
        .and_then(|r| crate::merge::Edition::of(&r.values, r.artist.as_deref()))
        .unwrap_or_else(|| crate::merge::Edition::new(&artist, &album, id.year.as_deref(), None));
    let same = |d: &PathBuf| crate::merge::Edition::of_folder(d).is_some_and(|e| e.same(&edition));
    let home = album_folders(root, &artist, &album).into_iter().find(|d| d != dir && same(d)).or_else(|| {
        let new = dir.parent().map(|artist_dir| artist_dir.join(folder_name(&album)))?;
        // A folder by that name holding something else stays as it is.
        (!new.exists() || crate::album_tags::audio_in(&new).is_empty() || same(&new)).then_some(new)
    })?;
    (home != dir).then_some(home)
}

/// The tracks in `dir` (library-relative) tagged for another album that [`tidy`] has
/// nowhere to put, so it would leave them where they are.
#[must_use]
pub fn homeless(root: &Path, dir: &Path) -> Vec<String> {
    let Some(look) = look(root, dir) else { return Vec::new() };
    look.strays.into_iter().filter(|stray| home_for(root, dir, &root.join(stray)).is_none()).collect()
}

/// Make `dir` one album: retag what disagrees, move strays to their own album's
/// folder. Changes are recorded in trash batch `batch`.
///
/// # Errors
///
/// When a tag can't be written or a file can't be moved; what was done so far stays
/// recorded in the batch, so [`undo`] can reverse it.
pub fn tidy(root: &Path, dir: &Path, batch: &str) -> io::Result<Tidied> {
    let mut done = Tidied::default();
    let Some(look) = look(root, dir) else { return Ok(done) };

    let mut homes = std::collections::BTreeSet::new();
    for stray in &look.strays {
        let path = root.join(stray);
        match home_for(root, dir, &path) {
            Some(home) => {
                let made = !home.exists();
                fs::create_dir_all(&home)?;
                if let Err(error) = crate::health::move_in(root, &path, &home, batch) {
                    // A folder made for it and left empty goes again.
                    if made {
                        let _ = fs::remove_dir(&home);
                    }
                    return Err(error);
                }
                done.moved_out += 1;
                homes.insert(home);
            }
            None => done.left.push(stray.clone()),
        }
    }

    // A track that joined another folder takes that album's whole set too.
    for home in &homes {
        let files: Vec<PathBuf> =
            crate::album_tags::audio_in(home).into_iter().filter(|p| crate::album_tags::read(p).is_ok()).collect();
        let reads: Vec<crate::album_tags::Read> =
            files.iter().filter_map(|p| crate::album_tags::read(p).ok()).collect();
        let mut tags = crate::album_tags::reference(&reads);
        // The track that joined may be the only one naming its release: it keeps it.
        crate::album_tags::keep_release(&mut tags, &reads);
        crate::album_tags::harmonise(root, &files, &tags, batch).map_err(io::Error::other)?;
    }
    if !look.retag.is_empty() {
        let members: Vec<PathBuf> = audio(dir)
            .into_iter()
            .filter(|p| !look.strays.contains(&relative(root, p)))
            .filter(|p| crate::album_tags::read(p).is_ok())
            .collect();
        let harmonised = crate::album_tags::harmonise(root, &members, &look.tags, batch).map_err(io::Error::other)?;
        done.retagged = harmonised.retagged;
    }
    if done.retagged + done.moved_out > 0 {
        nudge(dir);
    }
    Ok(done)
}

/// Mark a folder as changed. Navidrome only rescans folders whose own modified time
/// moved, and rewriting tags inside files doesn't move it.
pub fn nudge(dir: &Path) {
    let marker = dir.join(".delune-rescan");
    if fs::write(&marker, b"").is_ok() {
        let _ = fs::remove_file(&marker);
    }
}

/// Put back the tags a batch changed (before its files move back).
pub fn undo_tags(root: &Path, batch: &str) {
    crate::album_tags::undo(root, batch);
    // Batches from before album tags were kept as a set.
    let text = fs::read_to_string(root.join(trash::DIR).join(batch).join(TAGS)).unwrap_or_default();
    // Newest first, so a file changed twice ends up as it began.
    let mut touched = std::collections::BTreeSet::new();
    for line in text.lines().rev() {
        let Ok(before) = serde_json::from_str::<Before>(line) else { continue };
        let path = root.join(&before.file);
        if path.starts_with(root)
            && path.is_file()
            && let Err(error) = write(&path, &before.identity, before.with_year)
        {
            tracing::warn!(%error, path = %path.display(), "couldn't put tags back");
        }
        if let Some(parent) = path.parent() {
            touched.insert(parent.to_path_buf());
        }
    }
    let titles = fs::read_to_string(root.join(trash::DIR).join(batch).join(TITLES)).unwrap_or_default();
    for line in titles.lines().rev() {
        let Ok(before) = serde_json::from_str::<TitleBefore>(line) else { continue };
        if !trash::is_safe(&before.file) {
            continue;
        }
        let path = root.join(&before.file);
        if path.is_file()
            && let Err(error) = write_title(&path, before.title.as_deref())
        {
            tracing::warn!(%error, path = %path.display(), "couldn't put a title back");
        }
        if let Some(parent) = path.parent() {
            touched.insert(parent.to_path_buf());
        }
    }
    for dir in touched {
        nudge(&dir);
    }
}

/// Undo a batch: covers and tags first, then the files it moved or put away.
///
/// # Errors
///
/// As for [`trash::restore`].
pub fn undo(root: &Path, batch: &str) -> io::Result<Vec<String>> {
    crate::extras::undo_covers(root, batch);
    undo_tags(root, batch);
    trash::restore(root, batch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_album_artists_count_once() {
        let id = Identity { album_artists: vec!["Fred again..".into(), "fred again..".into()], ..Identity::default() };
        assert_eq!(album_artist(&id).as_deref(), Some("Fred again.."));
        let solo = Identity { artist: Some("Kyle".into()), ..Identity::default() };
        assert_eq!(album_artist(&solo).as_deref(), Some("Kyle"));
    }

    #[test]
    fn the_most_common_value_wins_and_ties_keep_the_first() {
        assert_eq!(most_common(["b", "a", "a"].into_iter()).as_deref(), Some("a"));
        assert_eq!(most_common(["b", "a"].into_iter()).as_deref(), Some("b"));
        assert_eq!(most_common(std::iter::empty()), None);
    }

    /// A FLAC file with no audio, tagged as given.
    fn flac(path: &Path, album: &str, album_artists: &[&str], date: &str, release_id: Option<&str>) {
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x80, 0, 0, 34]);
        bytes.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
        let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36);
        bytes.extend_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&[0; 16]);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        let id = Identity {
            album: Some(album.into()),
            album_artists: album_artists.iter().map(|a| (*a).to_owned()).collect(),
            artist: Some("Fred again..".into()),
            date: Some(date.into()),
            release_id: release_id.map(str::to_owned),
            ..Identity::default()
        };
        write(path, &id, true).unwrap();
    }

    #[test]
    fn one_folder_becomes_one_album_and_can_go_back() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let usb = root.join("Fred again._/USB (2025)");
        let beets = ["Fred again..", "Fred again.."];
        flac(&usb.join("03 - I Luv U.flac"), "USB", &beets, "2025-12-12", Some("be7a"));
        flac(&usb.join("04 - solo.flac"), "USB", &beets, "2025-12-12", Some("be7a"));
        flac(&usb.join("06 - FEISTY.flac"), "USB", &beets, "2025-12-12", Some("be7a"));
        flac(&usb.join("01 - Lights Burn Dimmer.flac"), "USB", &["Fred again.."], "2026-03-13", None);
        flac(&usb.join("17 - Back 2 Back.flac"), "USB", &["Fred again.."], "2025-12-12", Some("5891"));
        let al3 = "Actual Life 3 (January 1 - September 9 2022)";
        flac(&usb.join("11 - Clara.flac"), al3, &["Fred again.."], "2022-10-28", Some("b29d"));
        let home = root.join("Fred again._").join(format!("{al3} (2022)"));
        flac(&home.join("01 - January 1st 2022.flac"), al3, &["Fred again.."], "2022-10-28", Some("b29d"));

        let look = look(root, &usb).unwrap();
        assert_eq!(look.album, "USB");
        assert_eq!(look.album_artist.as_deref(), Some("Fred again.."));
        assert_eq!(look.date.as_deref(), Some("2025-12-12"));
        assert_eq!(look.release_id.as_deref(), Some("be7a"), "from the track most of the others agree with");
        assert_eq!(look.strays, ["Fred again._/USB (2025)/11 - Clara.flac"]);
        assert_eq!(
            look.retag,
            ["Fred again._/USB (2025)/01 - Lights Burn Dimmer.flac", "Fred again._/USB (2025)/17 - Back 2 Back.flac"]
        );
        let before_clara = identity(&usb.join("11 - Clara.flac")).unwrap();

        let batch = trash::batch_name();
        let done = tidy(root, &usb, &batch).unwrap();
        assert_eq!((done.retagged, done.moved_out), (2, 1));
        assert!(done.left.is_empty());
        assert!(home.join("11 - Clara.flac").exists(), "the stray joined its own album");
        let after = look_of(root, &usb);
        assert!(after.is_tidy(), "{after:?}");
        let dimmer = identity(&usb.join("01 - Lights Burn Dimmer.flac")).unwrap();
        assert_eq!(dimmer.album_artists, ["Fred again..", "Fred again.."]);
        assert_eq!((dimmer.date.as_deref(), dimmer.release_id.as_deref()), (Some("2025-12-12"), Some("be7a")));
        assert_eq!(identity(&home.join("11 - Clara.flac")).unwrap(), before_clara, "strays keep their tags");

        assert_eq!(trash::contents(root, &batch), Vec::<String>::new(), "notes aren't files to put back");
        let listed = &trash::batches(root)[0];
        assert_eq!(listed.changes.iter().filter(|c| c.kind == "retagged").count(), 2);
        assert_eq!(listed.changes.iter().filter(|c| c.kind == "moved").count(), 1);
        undo(root, &batch).unwrap();
        assert!(!root.join(".delune-tags").exists());
        assert!(usb.join("11 - Clara.flac").exists() && !home.join("11 - Clara.flac").exists());
        let solo = identity(&usb.join("04 - solo.flac")).unwrap();
        assert_eq!((solo.album_artists.len(), solo.release_id.as_deref()), (2, Some("be7a")));
        let dimmer = identity(&usb.join("01 - Lights Burn Dimmer.flac")).unwrap();
        assert_eq!(dimmer.date.as_deref(), Some("2026-03-13"));
    }

    #[test]
    fn repeated_album_artist_tags_are_not_a_problem() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Radiohead/In Rainbows (2007)");
        let names = ["Radiohead", "Radiohead", "Radiohead"];
        flac(&dir.join("01 - 15 Step.flac"), "In Rainbows", &names, "2007", None);
        flac(&dir.join("02 - Bodysnatchers.flac"), "In Rainbows", &names, "2007", None);
        let look = look_of(root, &dir);
        assert!(look.is_tidy(), "{look:?}");

        // Another album's tracks in the folder still show.
        flac(&dir.join("01 - Everything In Its Right Place.flac"), "Kid A", &["Radiohead"], "2000", None);
        flac(&dir.join("02 - Kid A.flac"), "Kid A", &["Radiohead"], "2000", None);
        flac(&dir.join("03 - Nude.flac"), "In Rainbows", &names, "2007", None);
        let look = look_of(root, &dir);
        assert_eq!(look.album, "In Rainbows");
        assert_eq!(look.strays.len(), 2);
        assert!(look.retag.is_empty());

        // With no Kid A folder yet, they move into a new one beside In Rainbows.
        let batch = trash::batch_name();
        let done = tidy(root, &dir, &batch).unwrap();
        assert_eq!(done.moved_out, 2);
        assert!(root.join("Radiohead/Kid A/02 - Kid A.flac").exists());
        undo(root, &batch).unwrap();
        assert!(dir.join("02 - Kid A.flac").exists());
        assert!(!root.join("Radiohead/Kid A").exists(), "the folder made for them goes again");
    }

    #[test]
    fn original_dates_must_match_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Fred again../USB");
        for name in ["01 - A.flac", "02 - B.flac", "03 - C.flac"] {
            flac(&dir.join(name), "USB", &["Fred again.."], "2025-12-12", None);
        }
        let dated = |name: &str, dates: &[&str]| {
            let path = dir.join(name);
            let id = Identity {
                original_dates: dates.iter().map(|d| (*d).to_owned()).collect(),
                ..identity(&path).unwrap()
            };
            write(&path, &id, true).unwrap();
        };
        dated("01 - A.flac", &["2022", "2022-01-18"]);
        dated("02 - B.flac", &["2022", "2022-01-18"]);
        dated("03 - C.flac", &["2022-01-18", "2022"]);
        let look = look_of(root, &dir);
        assert_eq!(look.original_dates, ["2022", "2022-01-18"]);
        assert_eq!(look.retag, ["Fred again../USB/03 - C.flac"]);
        let before = fs::metadata(&dir).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        tidy(root, &dir, &trash::batch_name()).unwrap();
        assert!(look_of(root, &dir).is_tidy());
        assert!(fs::metadata(&dir).unwrap().modified().unwrap() > before, "the folder shows it changed");
    }

    #[test]
    fn the_year_tag_must_match_and_old_undos_leave_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Fred again../USB");
        let yeared = |name: &str, year: Option<&str>| {
            let path = dir.join(name);
            flac(&path, "USB", &["Fred again.."], "2025-12-12", None);
            let id = Identity { year: year.map(str::to_owned), ..identity(&path).unwrap() };
            write(&path, &id, true).unwrap();
        };
        yeared("01 - A.flac", Some("2025"));
        yeared("02 - B.flac", Some("2025"));
        yeared("03 - C.flac", Some("2022"));
        yeared("04 - D.flac", None);
        let look = look_of(root, &dir);
        assert_eq!(look.year.as_deref(), Some("2025"));
        assert_eq!(look.retag, ["Fred again../USB/03 - C.flac", "Fred again../USB/04 - D.flac"]);
        let batch = trash::batch_name();
        tidy(root, &dir, &batch).unwrap();
        assert!(look_of(root, &dir).is_tidy());
        undo_tags(root, &batch);
        assert_eq!(identity(&dir.join("03 - C.flac")).unwrap().year.as_deref(), Some("2022"));
        assert_eq!(identity(&dir.join("04 - D.flac")).unwrap().year, None);

        // A record from before years were kept doesn't touch the year.
        let path = dir.join("01 - A.flac");
        let old = r#"{"file":"Fred again../USB/01 - A.flac","identity":{"album":"USB","album_artists":["Fred again.."],"artist":null,"date":"2025-12-12","release_date":null,"release_id":null,"release_group_id":null,"release_artist_id":null}}"#;
        let old_batch = trash::batch_name();
        fs::create_dir_all(root.join(trash::DIR).join(&old_batch)).unwrap();
        fs::write(root.join(trash::DIR).join(&old_batch).join(TAGS), old).unwrap();
        undo_tags(root, &old_batch);
        assert_eq!(identity(&path).unwrap().year.as_deref(), Some("2025"));
    }

    /// Two editions of one album (the 2011 remaster and the 2025 50th anniversary set)
    /// stay two albums, each one album in itself, and strays never cross between them.
    #[test]
    fn two_editions_stay_apart() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let pf = ["Pink Floyd"];
        let remaster = root.join("Pink Floyd/Wish You Were Here (2011)");
        let fifty = root.join("Pink Floyd/Wish You Were Here (2025)");
        let name = "Wish You Were Here";
        flac(&remaster.join("01 - Shine On.flac"), name, &pf, "2011-09-26", Some("r2011"));
        flac(&remaster.join("02 - Welcome to the Machine.flac"), name, &pf, "2011-09-26", Some("r2011"));
        flac(&fifty.join("01 - Shine On.flac"), "Wish You Were Here 50 [Explicit]", &pf, "2025-12-12", Some("r2025"));
        flac(
            &fifty.join("02 - Welcome to the Machine.flac"),
            "Wish You Were Here 50 [Explicit]",
            &pf,
            "2025-12-12",
            Some("r2025"),
        );
        flac(
            &fifty.join("05 - Shine On (Live at Wembley).flac"),
            "Wish You Were Here 50 [Explicit]",
            &pf,
            "2025-12-12",
            Some("r2025"),
        );
        // A 2011 track that ended up in the 50th anniversary folder.
        flac(&fifty.join("03 - Have a Cigar.flac"), name, &pf, "2011-09-26", Some("r2011"));
        // And one of a third edition nobody has.
        flac(&fifty.join("04 - Wish You Were Here.flac"), name, &pf, "1975-09-12", Some("r1975"));

        let scan = crate::health::scan(root);
        assert!(
            scan.findings
                .iter()
                .all(|f| f.kind != crate::health::Kind::SplitAlbum && f.kind != crate::health::Kind::DuplicateAlbum),
            "different editions aren't one album held twice: {:?}",
            scan.findings
        );

        let batch = trash::batch_name();
        let done = tidy(root, &fifty, &batch).unwrap();
        assert!(remaster.join("03 - Have a Cigar.flac").exists(), "the 2011 track went home");
        assert!(!remaster.join("04 - Wish You Were Here.flac").exists(), "the 1975 one didn't cross over");
        assert_eq!(done.moved_out + done.left.len(), 2);
        for dir in [&remaster, &fifty] {
            crate::album_tags::check_one_album(root, dir).unwrap();
        }
        let years: Vec<_> =
            [&remaster, &fifty].iter().map(|d| identity(&d.join("01 - Shine On.flac")).unwrap().release_id).collect();
        assert_eq!(years, [Some("r2011".to_owned()), Some("r2025".to_owned())], "each keeps its own edition");
    }

    fn look_of(root: &Path, dir: &Path) -> Look {
        look(root, dir).unwrap()
    }
}
