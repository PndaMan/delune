//! Albums whose tags or cover need a hand: no year, no (or a "feat.") album artist,
//! tracks called "Track 3", and covers that are missing or tiny.
//!
//! [`survey`] only reads. A fix changes exactly the fields it was shown, keeping what
//! they said before in a trash batch (see [`crate::tidy::undo`]); a cover it replaces
//! goes to the trash, and the new one is taken away again on undo.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lofty::config::ParseOptions;
use lofty::picture::PictureType;
use lofty::prelude::*;
use lofty::probe::Probe;
use serde::{Deserialize, Serialize};

use crate::trash;

/// A cover smaller than this on its longer side is worth replacing.
pub const SMALL_COVER: u32 = 500;

const IMAGE_NAMES: &[&str] = &["cover", "folder", "front", "album"];
const IMAGE_TYPES: &[&str] = &["jpg", "jpeg", "png", "webp"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoverProblem {
    Missing,
    Small,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Library-relative.
    pub file: String,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub title: Option<String>,
    /// Its title says nothing ("Track 3", "03", none).
    pub generic_title: bool,
}

/// An album with something to fix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Album {
    /// Changes when any of its tracks or covers do.
    pub id: String,
    /// Library-relative.
    pub folder: String,
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub album_artist: Option<String>,
    /// No album artist and the tracks' artists differ, or it names a guest ("feat.").
    pub album_artist_wrong: bool,
    pub cover: Option<CoverProblem>,
    /// The cover image file there now, library-relative.
    pub cover_file: Option<String>,
    /// The current cover's longer side, when known.
    pub cover_size: Option<u32>,
    pub tracks: Vec<Track>,
}

impl Album {
    #[must_use]
    pub fn needs_anything(&self) -> bool {
        self.year.is_none()
            || self.album_artist_wrong
            || self.cover.is_some()
            || self.tracks.iter().any(|t| t.generic_title)
    }
}

/// One field a fix sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Year(String),
    AlbumArtist(String),
    /// A track (library-relative) and its new title.
    Title(String, String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub retagged: usize,
    pub cover: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("The album changed since it was checked. Check again first.")]
    Changed,
    #[error("{0}")]
    Io(#[from] io::Error),
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && crate::health::is_audio(p))
        .filter(|p| !p.file_name().and_then(|n| n.to_str()).is_some_and(hidden))
        .collect();
    files.sort();
    files
}

/// `<artist>/<album>` folders holding audio, skipping hidden ones (and the trash).
fn album_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(artists) = fs::read_dir(root) else { return out };
    for artist in artists.flatten() {
        let name = artist.file_name().to_string_lossy().into_owned();
        if hidden(&name) || !artist.path().is_dir() {
            continue;
        }
        let Ok(albums) = fs::read_dir(artist.path()) else { continue };
        for album in albums.flatten() {
            let name = album.file_name().to_string_lossy().into_owned();
            if !hidden(&name) && album.path().is_dir() {
                out.push(album.path());
            }
        }
    }
    out.sort();
    out
}

/// "Track 3", "03", "Track03", "Piste 3", or nothing at all.
#[must_use]
pub fn is_generic_title(title: Option<&str>) -> bool {
    let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) else { return true };
    let lower = title.to_lowercase();
    let rest = ["track", "piste", "titel", "pista"]
        .iter()
        .find_map(|word| lower.strip_prefix(word))
        .unwrap_or(&lower)
        .trim_start_matches([' ', '_', '-', '.', '#']);
    !rest.is_empty() && rest.len() <= 3 && rest.chars().all(|c| c.is_ascii_digit())
}

fn names_guest(artist: &str) -> bool {
    let lower = format!(" {} ", artist.to_lowercase());
    [" feat. ", " feat ", " ft. ", " featuring "].iter().any(|w| lower.contains(w))
}

/// Width and height of a JPEG, PNG or WebP image, from its header.
#[must_use]
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return match &bytes[12..16] {
            b"VP8X" => {
                let w = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]) + 1;
                let h = u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]) + 1;
                Some((w, h))
            }
            b"VP8 " => {
                let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff);
                let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff);
                Some((w, h))
            }
            b"VP8L" => {
                let b = &bytes[21..25];
                let w = (u32::from(b[0]) | (u32::from(b[1] & 0x3f) << 8)) + 1;
                let h = ((u32::from(b[1]) >> 6) | (u32::from(b[2]) << 2) | (u32::from(b[3] & 0x0f) << 10)) + 1;
                Some((w, h))
            }
            _ => None,
        };
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            let length = usize::from(u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]));
            // Start of frame (not DHT, JPG or DAC, which share the range).
            if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
                let h = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
                let w = u32::from(u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]));
                return Some((w, h));
            }
            i += 2 + length;
        }
    }
    None
}

/// A cover image beside the tracks, by the names players look for.
fn cover_file(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
            p.is_file() && IMAGE_NAMES.contains(&stem.as_str()) && IMAGE_TYPES.contains(&ext.as_str())
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// The front cover embedded in `track`, if any.
fn embedded_cover(track: &Path) -> Option<Vec<u8>> {
    let file = Probe::open(track).ok()?.options(ParseOptions::new().read_properties(false)).read().ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let pictures = tag.pictures();
    pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())
        .map(|p| p.data().to_vec())
}

/// The start of a file: enough for any image header.
fn read_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut buf = vec![0; 256 * 1024];
    let mut file = fs::File::open(path).ok()?;
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return None,
        }
    }
    buf.truncate(filled);
    Some(buf)
}

fn fingerprint(dir: &Path) -> String {
    use sha2::{Digest as _, Sha256};
    let mut hash = Sha256::new();
    hash.update(dir.to_string_lossy().as_bytes());
    let Ok(entries) = fs::read_dir(dir) else { return String::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    for file in files {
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
    hex::encode(&hash.finalize()[..12])
}

/// Look one album folder over.
#[must_use]
pub fn look(root: &Path, dir: &Path) -> Option<Album> {
    let files = audio_files(dir);
    if files.is_empty() {
        return None;
    }
    let mut tracks = Vec::new();
    let mut years = Vec::new();
    let mut album_artists: Vec<String> = Vec::new();
    let mut artists: Vec<String> = Vec::new();
    let mut albums: Vec<String> = Vec::new();
    for file in &files {
        let tags = crate::inspect::inspect(file).map(|i| i.tags).unwrap_or_default();
        if let Some(year) = tags.year {
            years.push(year);
        }
        album_artists.extend(tags.album_artist.clone());
        artists.extend(tags.artist.clone());
        albums.extend(tags.album.clone());
        tracks.push(Track {
            file: relative(root, file),
            track: tags.track,
            disc: tags.disc,
            generic_title: is_generic_title(tags.title.as_deref()),
            title: tags.title,
        });
    }
    let first_or = |values: &[String], fallback: &dyn Fn() -> String| values.first().cloned().unwrap_or_else(fallback);
    let folder_name = |p: &Path| p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let album_artist = album_artists.first().cloned();
    let artists_differ = artists.iter().any(|a| !a.eq_ignore_ascii_case(&artists[0]));
    let album_artist_wrong = match &album_artist {
        Some(a) => names_guest(a),
        None => artists_differ,
    };
    let artist = album_artist
        .clone()
        .or_else(|| artists.first().cloned())
        .unwrap_or_else(|| dir.parent().map(folder_name).unwrap_or_default());
    let album = first_or(&albums, &|| folder_name(dir));

    let file = cover_file(dir);
    let image = match &file {
        Some(path) => read_head(path),
        None => embedded_cover(&files[0]),
    };
    let longest = image.as_deref().and_then(image_size).map(|(w, h)| w.max(h));
    let cover = match (&image, longest) {
        (None, _) => Some(CoverProblem::Missing),
        (Some(_), Some(side)) if side < SMALL_COVER => Some(CoverProblem::Small),
        _ => None,
    };
    Some(Album {
        id: fingerprint(dir),
        folder: relative(root, dir),
        artist,
        album,
        year: years.first().copied(),
        album_artist,
        album_artist_wrong,
        cover,
        cover_file: file.map(|f| relative(root, &f)),
        cover_size: longest,
        tracks,
    })
}

/// Every album with something to fix, and how many albums were looked at.
#[must_use]
pub fn survey(root: &Path) -> (usize, Vec<Album>) {
    let mut looked = 0;
    let mut out = Vec::new();
    each(root, &mut |_, album| {
        looked += usize::from(album.is_some());
        out.extend(album.filter(Album::needs_anything));
        true
    });
    (looked, out)
}

/// Looks every album folder over, one after another. `see` hears how many there are, and each one as it's read (`None`
/// for a folder with no tracks), and says whether to go on.
pub fn each(root: &Path, see: &mut dyn FnMut(usize, Option<Album>) -> bool) {
    let dirs = album_dirs(root);
    let total = dirs.len();
    for dir in dirs {
        if !see(total, look(root, &dir)) {
            break;
        }
    }
}

/// Make `changes` to the album `album` describes (and save `cover`, its bytes and file
/// extension, as its cover), recording everything in trash batch `batch`.
///
/// # Errors
///
/// [`ApplyError::Changed`] when the album's files differ from what was looked at, or
/// an I/O error part way (what was done stays recorded in the batch).
pub fn apply(
    root: &Path,
    album: &Album,
    changes: &[Change],
    cover: Option<(&[u8], &str)>,
    batch: &str,
) -> Result<Applied, ApplyError> {
    if !trash::is_safe(&album.folder) {
        return Err(ApplyError::Changed);
    }
    let dir = root.join(&album.folder);
    if fingerprint(&dir) != album.id {
        return Err(ApplyError::Changed);
    }
    let mut applied = Applied::default();
    let year = changes.iter().find_map(|c| if let Change::Year(y) = c { Some(y.as_str()) } else { None });
    let artist = changes.iter().find_map(|c| if let Change::AlbumArtist(a) = c { Some(a.as_str()) } else { None });
    let mut touched = std::collections::BTreeSet::new();
    let mut retagged = 0;
    if year.is_some() || artist.is_some() {
        let files: Vec<String> = album.tracks.iter().map(|t| t.file.clone()).collect();
        retagged = crate::tidy::set_album_fields(root, &files, year, artist, batch)?;
    }
    for change in changes {
        if let Change::Title(file, title) = change {
            // Only a track this album has.
            if album.tracks.iter().any(|t| &t.file == file) && crate::tidy::set_title(root, file, title, batch)? {
                touched.insert(file.clone());
            }
        }
    }
    applied.retagged = retagged.max(touched.len());
    if let Some((bytes, ext)) = cover {
        if let Some(old) = &album.cover_file {
            trash::put(root, old, batch)?;
        }
        let ext = if ["jpg", "png", "webp"].contains(&ext) { ext } else { "jpg" };
        let name = format!("cover.{ext}");
        fs::write(dir.join(&name), bytes)?;
        trash::record_added(root, batch, &format!("{}/{name}", album.folder))?;
        applied.cover = true;
    }
    if applied.retagged > 0 || applied.cover {
        crate::tidy::nudge(&dir);
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_titles_are_numbers_and_nothing() {
        for generic in [None, Some(""), Some("Track 03"), Some("track3"), Some("03"), Some("Track_12"), Some("Piste 4")]
        {
            assert!(is_generic_title(generic), "{generic:?}");
        }
        for real in ["Untitled", "1999", "Track 03 (Remix) Song", "4 Minutes", "Archangel", "Track"] {
            assert!(!is_generic_title(Some(real)), "{real}");
        }
    }

    #[test]
    fn reads_image_sizes_from_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&300u32.to_be_bytes());
        png.extend_from_slice(&200u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((300, 200)));
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8, 0x01, 0xf4, 0x02, 0x58, 3, 0, 0];
        assert_eq!(image_size(&jpeg), Some((600, 500)));
        assert_eq!(image_size(b"nope"), None);
    }

    /// A FLAC file with no audio, tagged as given.
    fn flac(path: &Path, title: Option<&str>, artist: &str, year: Option<&str>) {
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x80, 0, 0, 34]);
        bytes.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
        let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36);
        bytes.extend_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&[0; 16]);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        let mut file = lofty::read_from_path(path).unwrap();
        let tag_type = file.primary_tag_type();
        file.insert_tag(lofty::tag::Tag::new(tag_type));
        let tag = file.primary_tag_mut().unwrap();
        if let Some(title) = title {
            tag.set_title(title.to_owned());
        }
        tag.set_artist(artist.to_owned());
        tag.set_album("Untrue".to_owned());
        if let Some(year) = year {
            tag.insert_text(lofty::tag::ItemKey::Year, year.to_owned());
        }
        file.save_to_path(path, lofty::config::WriteOptions::default()).unwrap();
    }

    #[test]
    fn fixes_only_what_it_was_given_and_undoes_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Burial/Untrue");
        flac(&dir.join("01.flac"), Some("Untitled"), "Burial", None);
        flac(&dir.join("02.flac"), Some("Track 02"), "Burial", None);
        let mut tiny = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        tiny.extend_from_slice(&100u32.to_be_bytes());
        tiny.extend_from_slice(&100u32.to_be_bytes());
        fs::write(dir.join("folder.png"), &tiny).unwrap();

        let (looked, found) = survey(root);
        assert_eq!((looked, found.len()), (1, 1));
        let album = &found[0];
        assert_eq!((album.year, album.cover), (None, Some(CoverProblem::Small)));
        assert_eq!(album.tracks.iter().filter(|t| t.generic_title).count(), 1);

        let batch = trash::batch_name();
        let changes = [Change::Year("2007".into()), Change::Title("Burial/Untrue/02.flac".into(), "Archangel".into())];
        let applied = apply(root, album, &changes, Some((b"new cover", "jpg")), &batch).unwrap();
        assert_eq!(applied, Applied { retagged: 2, cover: true });
        let tags = |f: &str| crate::inspect::inspect(&dir.join(f)).unwrap().tags;
        assert_eq!((tags("01.flac").year, tags("01.flac").title.as_deref()), (Some(2007), Some("Untitled")));
        assert_eq!(tags("02.flac").title.as_deref(), Some("Archangel"));
        assert_eq!(tags("02.flac").artist.as_deref(), Some("Burial"), "other tags stay");
        assert!(dir.join("cover.jpg").exists() && !dir.join("folder.png").exists());

        // Applying the same look again is refused: the files changed.
        assert!(matches!(apply(root, album, &changes, None, &batch), Err(ApplyError::Changed)));

        assert!(crate::tidy::undo(root, &batch).unwrap().is_empty());
        assert_eq!((tags("01.flac").year, tags("02.flac").title.as_deref()), (None, Some("Track 02")));
        assert!(!dir.join("cover.jpg").exists());
        assert_eq!(fs::read(dir.join("folder.png")).unwrap(), tiny);
    }
}
