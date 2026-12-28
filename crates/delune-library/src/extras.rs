//! Finishing touches on imported files: embedded artwork and lyrics.
//!
//! Both are best effort. A file whose tags can't be written keeps its audio
//! untouched, and the reason comes back for the log.

use std::fs;
use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::picture::{Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};
use serde::{Deserialize, Serialize};

use crate::trash;

/// Where lyrics go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum LyricsMode {
    Off,
    /// A `.lrc` file beside the track (plain text as `.txt` when there are no timings).
    #[default]
    Sidecar,
    /// Inside the file's tags.
    Embed,
    Both,
}

/// Lyrics for one track: synced (LRC) when known, plain otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lyrics {
    pub synced: Option<String>,
    pub plain: Option<String>,
}

fn tag_of(file: &mut lofty::file::TaggedFile) -> &mut Tag {
    if file.primary_tag().is_none() {
        let tag_type = file.primary_tag_type();
        file.insert_tag(Tag::new(tag_type));
    }
    file.primary_tag_mut().expect("a primary tag was just inserted")
}

/// A track's own numbers to set; `None` leaves one as it is. Album-level tags are never
/// written one at a time: see [`crate::album_tags::harmonise`], which writes them as a set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumTags {
    pub track: Option<u32>,
    pub disc: Option<u32>,
    /// How many tracks the track's disc has. A file that names more keeps its word: part of
    /// the album wasn't downloaded.
    pub track_total: Option<u32>,
}

/// Set a track's numbers.
///
/// # Errors
///
/// When the file can't be read or its tags can't be written.
pub fn write_album_tags(audio: &Path, tags: &AlbumTags) -> Result<(), String> {
    let mut file = lofty::read_from_path(audio).map_err(|e| e.to_string())?;
    let tag = tag_of(&mut file);
    if let Some(track) = tags.track {
        tag.set_track(track);
    }
    if let Some(disc) = tags.disc {
        tag.set_disk(disc);
    }
    if let Some(total) = tags.track_total.filter(|t| tag.track_total().is_none_or(|own| own < *t)) {
        tag.set_track_total(total);
    }
    file.save_to_path(audio, WriteOptions::default()).map_err(|e| e.to_string())
}

/// Set a track's numbers to exactly `tags`: `None` takes one away. For putting a file's
/// own numbers back.
///
/// # Errors
///
/// When the file can't be read or its tags can't be written.
pub fn restore_numbers(audio: &Path, tags: &AlbumTags) -> Result<(), String> {
    let mut file = lofty::read_from_path(audio).map_err(|e| e.to_string())?;
    let tag = tag_of(&mut file);
    match tags.track {
        Some(track) => tag.set_track(track),
        None => tag.remove_track(),
    }
    match tags.disc {
        Some(disc) => tag.set_disk(disc),
        None => tag.remove_disk(),
    }
    match tags.track_total {
        Some(total) => tag.set_track_total(total),
        None => tag.remove_track_total(),
    }
    file.save_to_path(audio, WriteOptions::default()).map_err(|e| e.to_string())
}

/// Embed `image` as the front cover, unless the file already has one.
///
/// # Errors
///
/// When the file or image can't be read, or the tags can't be written.
pub fn embed_cover(audio: &Path, image: &Path) -> Result<bool, String> {
    embed(audio, image, |_| Ok(()))
}

/// Embed `image` as [`embed_cover`] does, noted in trash batch `batch` so undoing it takes the picture out again.
///
/// # Errors
///
/// As for [`embed_cover`], and when the note can't be written.
pub fn embed_cover_in(root: &Path, batch: &str, audio: &Path, image: &Path) -> Result<bool, String> {
    let file = audio.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
    embed(audio, image, |bytes| {
        let line = serde_json::to_string(&Embedded { file, bytes }).map_err(|e| e.to_string())?;
        trash::note(root, batch, PICTURES, &line).map_err(|e| e.to_string())
    })
}

/// In a trash batch: the tracks given a cover picture, one JSON line each.
const PICTURES: &str = ".delune-pictures";

#[derive(Serialize, Deserialize)]
struct Embedded {
    file: String,
    /// The picture's size, to tell it from one someone put there since.
    bytes: usize,
}

fn embed(audio: &Path, image: &Path, about_to: impl FnOnce(usize) -> Result<(), String>) -> Result<bool, String> {
    let mut file = lofty::read_from_path(audio).map_err(|e| e.to_string())?;
    let tag = tag_of(&mut file);
    // MP4 pictures don't say what they show.
    let untyped = tag.tag_type() == TagType::Mp4Ilst;
    if tag.pictures().iter().any(|p| untyped || p.pic_type() == PictureType::CoverFront) {
        return Ok(false);
    }
    let mut reader = fs::File::open(image).map_err(|e| e.to_string())?;
    let mut picture = Picture::from_reader(&mut reader).map_err(|e| e.to_string())?;
    picture.set_pic_type(PictureType::CoverFront);
    about_to(picture.data().len())?;
    tag.push_picture(picture);
    file.save_to_path(audio, WriteOptions::default()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Take out the cover pictures batch `batch` put in tracks.
pub(crate) fn undo_covers(root: &Path, batch: &str) {
    for line in trash::notes(root, batch, PICTURES).iter().rev() {
        let Ok(embedded) = serde_json::from_str::<Embedded>(line) else { continue };
        let path = root.join(&embedded.file);
        if !trash::is_safe(&embedded.file) || !path.is_file() {
            continue;
        }
        if let Err(error) = take_out(&path, embedded.bytes) {
            tracing::warn!(%error, path = %path.display(), "couldn't take a cover out again");
        }
    }
}

fn take_out(audio: &Path, bytes: usize) -> Result<(), String> {
    let mut file = lofty::read_from_path(audio).map_err(|e| e.to_string())?;
    let tag = tag_of(&mut file);
    let Some(at) = tag.pictures().iter().position(|p| p.data().len() == bytes) else { return Ok(()) };
    tag.remove_picture(at);
    file.save_to_path(audio, WriteOptions::default()).map_err(|e| e.to_string())
}

/// Save lyrics beside the track and/or in its tags.
///
/// # Errors
///
/// When a sidecar can't be written or the tags can't be saved.
pub fn write_lyrics(audio: &Path, lyrics: &Lyrics, mode: LyricsMode) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    if matches!(mode, LyricsMode::Sidecar | LyricsMode::Both) {
        let sidecar = match (&lyrics.synced, &lyrics.plain) {
            (Some(synced), _) => Some((audio.with_extension("lrc"), synced)),
            (None, Some(plain)) => Some((audio.with_extension("txt"), plain)),
            (None, None) => None,
        };
        if let Some((path, text)) = sidecar
            && !path.exists()
        {
            fs::write(&path, text).map_err(|e| e.to_string())?;
            written.push(path);
        }
    }
    if matches!(mode, LyricsMode::Embed | LyricsMode::Both)
        && let Some(text) = lyrics.synced.as_ref().or(lyrics.plain.as_ref())
    {
        let mut file = lofty::read_from_path(audio).map_err(|e| e.to_string())?;
        let tag = tag_of(&mut file);
        // ID3v2 only takes unsynchronised lyrics as text; other formats take either.
        if !tag.insert_text(ItemKey::Lyrics, text.clone()) {
            let plain = lyrics.plain.clone().unwrap_or_else(|| strip_timestamps(text));
            tag.insert_text(ItemKey::UnsyncLyrics, plain);
        }
        file.save_to_path(audio, WriteOptions::default()).map_err(|e| e.to_string())?;
        written.push(audio.to_owned());
    }
    Ok(written)
}

/// "[01:02.30] words" → "words".
fn strip_timestamps(lrc: &str) -> String {
    lrc.lines()
        .map(|line| {
            let mut rest = line;
            while let Some(stripped) = rest.strip_prefix('[').and_then(|r| r.split_once(']')).map(|(_, r)| r) {
                rest = stripped;
            }
            rest.trim()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_lrc_timings() {
        assert_eq!(strip_timestamps("[00:01.00]Hello\n[00:02.50][00:05.00]World"), "Hello\nWorld");
    }

    /// A picture one album fix put in goes with its undo; the track's own, or a newer one, stays.
    #[test]
    fn an_embedded_cover_goes_back_out_and_no_other_does() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let image = |name: &str, extra: &[u8]| {
            let path = root.join(name);
            fs::write(&path, [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", extra].concat()).unwrap();
            path
        };
        let (ours, theirs) = (image("a.png", b"ours"), image("b.png", b"someone else's"));
        let pictures = |file: &Path| {
            let read = lofty::read_from_path(file).unwrap();
            read.primary_tag().map_or(0, |t| t.pictures().len())
        };
        let [bare, had, changed] = ["1.flac", "2.flac", "3.flac"].map(|n| root.join("Burial/Untrue").join(n));
        for file in [&bare, &had, &changed] {
            crate::testing::flac(file, &[("TITLE", "Archangel")]);
        }
        embed_cover(&had, &theirs).unwrap();
        for (file, embedded) in [(&bare, true), (&had, false), (&changed, true)] {
            assert_eq!(embed_cover_in(root, "1-0", file, &ours), Ok(embedded));
        }
        take_out(&changed, fs::read(&ours).unwrap().len()).unwrap();
        embed_cover(&changed, &theirs).unwrap();
        assert!(crate::tidy::undo(root, "1-0").unwrap().is_empty());
        assert_eq!([&bare, &had, &changed].map(|f| pictures(f)), [0, 1, 1]);
        assert_eq!(crate::inspect::inspect(&bare).unwrap().tags.title.as_deref(), Some("Archangel"));
    }

    #[test]
    fn a_file_that_names_more_tracks_keeps_its_word() {
        let dir = std::env::temp_dir().join(format!("delune-totals-{}", std::process::id()));
        for (total, written) in [(None, 7), (Some("5"), 7), (Some("9"), 9)] {
            let file = dir.join("01 Song.flac");
            let total: Vec<_> = total.map(|t| ("TRACKTOTAL", t)).into_iter().collect();
            crate::testing::flac(&file, &total);
            write_album_tags(&file, &AlbumTags { track_total: Some(7), ..AlbumTags::default() }).unwrap();
            assert_eq!(crate::inspect::inspect(&file).unwrap().tags.track_total, Some(written));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writes_sidecars_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("delune-lyrics-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("01 Song.flac");
        let lyrics = Lyrics { synced: Some("[00:01.00]Hi".into()), plain: Some("Hi".into()) };
        let written = write_lyrics(&audio, &lyrics, LyricsMode::Sidecar).unwrap();
        assert_eq!(written, [dir.join("01 Song.lrc")]);
        assert_eq!(fs::read_to_string(dir.join("01 Song.lrc")).unwrap(), "[00:01.00]Hi");
        assert!(write_lyrics(&audio, &lyrics, LyricsMode::Sidecar).unwrap().is_empty(), "existing sidecars are kept");

        let plain_only = Lyrics { synced: None, plain: Some("Just words".into()) };
        let other = dir.join("02 Other.flac");
        assert_eq!(write_lyrics(&other, &plain_only, LyricsMode::Sidecar).unwrap(), [dir.join("02 Other.txt")]);
        fs::remove_dir_all(dir).unwrap();
    }
}
