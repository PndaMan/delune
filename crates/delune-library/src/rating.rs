//! Star ratings kept in audio files, read and written without touching anything else.
//!
//! Players disagree on where a rating lives, so every common place is read:
//!
//! | Format                  | Read                                   | Written when missing |
//! |-------------------------|----------------------------------------|----------------------|
//! | FLAC, Ogg Vorbis, Opus  | `FMPS_RATING` (0–1), `RATING`/`RATING:*` (1–5 or 0–100) | `FMPS_RATING` |
//! | MP3 (`ID3v2`)           | `POPM` (any email, 1–255), `TXXX:FMPS_Rating` | `POPM` (Windows Media Player's scale) |
//! | MP4/M4A                 | `----:com.apple.iTunes:FMPS_Rating`, `…:RATING` | `----:com.apple.iTunes:FMPS_Rating` |
//!
//! Each file is opened as its own format (not through lofty's generic tag, which
//! drops fields it has no name for), so saving writes back every other field, picture
//! and frame as it was read. An ID3v2.3 tag stays 2.3.
//!
//! [`fill`] never replaces a rating a file already has. Only [`replace`], for when
//! someone picked a side in a disagreement, changes one, and then only the rating
//! fields. [`strip`] clears them, for files that came with someone else's ratings.

use std::fs::File;
use std::path::Path;

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, FileType};
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, Id3v2Tag, Id3v2Version, PopularimeterFrame};
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, VorbisFile};

/// The email Windows Media Player writes in `POPM`, which most players read.
const POPM_EMAIL: &str = "Windows Media Player 9 Series";
const FMPS: &str = "FMPS_RATING";
const ITUNES: &str = "com.apple.iTunes";

/// Stars (1 to 5) from an FMPS value, 0.0 to 1.0. Zero is "not rated".
fn from_fmps(value: &str) -> Option<u8> {
    let value: f64 = value.trim().parse().ok()?;
    if !(0.0..=1.0).contains(&value) {
        return None;
    }
    stars((value * 5.0).round())
}

/// Stars from a `RATING` field: 1–5 as is, otherwise a 0–100 scale.
fn from_rating(value: &str) -> Option<u8> {
    let value: f64 = value.trim().parse().ok()?;
    if !(0.0..=100.0).contains(&value) {
        return None;
    }
    if value <= 5.0 { stars(value.round()) } else { stars((value / 20.0).round()) }
}

/// Stars from a `POPM` byte, by the ranges most taggers use. Zero is "not rated".
fn from_popm(value: u8) -> Option<u8> {
    match value {
        0 => None,
        1..=31 => Some(1),
        32..=95 => Some(2),
        96..=159 => Some(3),
        160..=223 => Some(4),
        _ => Some(5),
    }
}

/// Windows Media Player's `POPM` value for a number of stars.
const fn to_popm(stars: u8) -> u8 {
    match stars {
        1 => 1,
        2 => 64,
        3 => 128,
        4 => 196,
        _ => 255,
    }
}

fn to_fmps(stars: u8) -> String {
    format!("{:.1}", f64::from(stars) / 5.0)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "checked to be 1 to 5 first")]
fn stars(value: f64) -> Option<u8> {
    (1.0..=5.0).contains(&value).then_some(value as u8)
}

/// A file opened as its own format.
enum Opened {
    Flac(FlacFile),
    Vorbis(VorbisFile),
    Opus(OpusFile),
    Mpeg(Box<MpegFile>),
    Mp4(Mp4File),
}

fn open(path: &Path) -> Result<Opened, String> {
    let kind = lofty::probe::Probe::open(path)
        .and_then(|p| p.guess_file_type().map_err(Into::into))
        .map_err(|e| e.to_string())?
        .file_type();
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let options = ParseOptions::new().read_properties(false);
    let opened = match kind {
        Some(FileType::Flac) => Opened::Flac(FlacFile::read_from(&mut file, options).map_err(|e| e.to_string())?),
        Some(FileType::Vorbis) => Opened::Vorbis(VorbisFile::read_from(&mut file, options).map_err(|e| e.to_string())?),
        Some(FileType::Opus) => Opened::Opus(OpusFile::read_from(&mut file, options).map_err(|e| e.to_string())?),
        Some(FileType::Mpeg) => {
            Opened::Mpeg(Box::new(MpegFile::read_from(&mut file, options).map_err(|e| e.to_string())?))
        }
        Some(FileType::Mp4) => Opened::Mp4(Mp4File::read_from(&mut file, options).map_err(|e| e.to_string())?),
        _ => return Err("delune doesn't keep ratings in this kind of file".into()),
    };
    Ok(opened)
}

fn vorbis_rating(tag: &VorbisComments) -> Option<u8> {
    let mut fmps = None;
    let mut rating = None;
    for (key, value) in tag.items() {
        let key = key.to_ascii_uppercase();
        if key == FMPS {
            fmps = fmps.or_else(|| from_fmps(value));
        } else if key == "RATING" || key.starts_with("RATING:") {
            rating = rating.or_else(|| from_rating(value));
        }
    }
    fmps.or(rating)
}

/// Set every rating field to `stars`, or add `FMPS_RATING` when there's none.
fn set_vorbis(tag: &mut VorbisComments, stars: u8) {
    let keys: Vec<(String, String)> = tag.items().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
    let mut found = false;
    let mut items = Vec::with_capacity(keys.len());
    for (key, value) in keys {
        let upper = key.to_ascii_uppercase();
        let value = if upper == FMPS {
            found = true;
            to_fmps(stars)
        } else if upper == "RATING" || upper.starts_with("RATING:") {
            found = true;
            // Keep the field's own scale.
            let hundred = value.trim().parse::<f64>().is_ok_and(|v| v > 5.0);
            if hundred { (u16::from(stars) * 20).to_string() } else { stars.to_string() }
        } else {
            value
        };
        items.push((key, value));
    }
    if found {
        // Replace in place, in the same order, so nothing else moves.
        let _ = tag.take_items().count();
        for (key, value) in items {
            tag.push(key, value);
        }
    } else {
        tag.push(FMPS.to_owned(), to_fmps(stars));
    }
}

fn id3_rating(tag: &Id3v2Tag) -> Option<u8> {
    let mut fmps = None;
    let mut popm = None;
    for frame in tag {
        match frame {
            Frame::UserText(text) if text.description.eq_ignore_ascii_case(FMPS) => {
                fmps = fmps.or_else(|| from_fmps(&text.content));
            }
            Frame::Popularimeter(p) => popm = popm.or_else(|| from_popm(p.rating)),
            _ => {}
        }
    }
    fmps.or(popm)
}

fn set_id3(tag: &mut Id3v2Tag, stars: u8) {
    let mut found = false;
    tag.retain_mut(|frame| {
        match frame {
            Frame::UserText(text) if text.description.eq_ignore_ascii_case(FMPS) => {
                found = true;
                text.content = to_fmps(stars).into();
            }
            Frame::Popularimeter(p) if p.rating != 0 => {
                found = true;
                p.rating = to_popm(stars);
            }
            _ => {}
        }
        true
    });
    if !found {
        tag.insert(Frame::Popularimeter(PopularimeterFrame::new(POPM_EMAIL, to_popm(stars), 0)));
    }
}

fn is_vorbis_rating(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    key == FMPS || key == "RATING" || key.starts_with("RATING:")
}

fn strip_vorbis(tag: &mut VorbisComments) -> bool {
    if !tag.items().any(|(k, _)| is_vorbis_rating(k)) {
        return false;
    }
    let items: Vec<(String, String)> = tag.take_items().filter(|(k, _)| !is_vorbis_rating(k)).collect();
    for (key, value) in items {
        tag.push(key, value);
    }
    true
}

/// Drops `TXXX:FMPS_Rating` and zeroes every `POPM` rating, keeping its play count.
fn strip_id3(tag: &mut Id3v2Tag) -> bool {
    let mut stripped = false;
    tag.retain_mut(|frame| match frame {
        Frame::UserText(text) if text.description.eq_ignore_ascii_case(FMPS) => {
            stripped = true;
            false
        }
        Frame::Popularimeter(p) if p.rating != 0 => {
            stripped = true;
            p.rating = 0;
            true
        }
        _ => true,
    });
    stripped
}

fn strip_mp4(ilst: &mut Ilst) -> bool {
    use lofty::tag::TagExt as _;
    let before = ilst.len();
    ilst.retain(|atom| {
        !matches!(atom.ident(), AtomIdent::Freeform { mean, name }
            if mean == ITUNES && (name.eq_ignore_ascii_case("FMPS_Rating") || name.eq_ignore_ascii_case("RATING")))
    });
    ilst.len() != before
}

fn mp4_ident(name: &'static str) -> AtomIdent<'static> {
    AtomIdent::Freeform { mean: ITUNES.into(), name: name.into() }
}

fn mp4_text(ilst: &Ilst, name: &'static str) -> Option<String> {
    ilst.get(&mp4_ident(name))?.data().find_map(|d| match d {
        AtomData::UTF8(text) => Some(text.clone()),
        _ => None,
    })
}

fn mp4_rating(ilst: &Ilst) -> Option<u8> {
    mp4_text(ilst, "FMPS_Rating")
        .and_then(|v| from_fmps(&v))
        .or_else(|| mp4_text(ilst, "RATING").and_then(|v| from_rating(&v)))
}

fn set_mp4(ilst: &mut Ilst, stars: u8) {
    let mut found = false;
    if mp4_text(ilst, "FMPS_Rating").is_some() {
        ilst.replace_atom(Atom::new(mp4_ident("FMPS_Rating"), AtomData::UTF8(to_fmps(stars))));
        found = true;
    }
    if let Some(old) = mp4_text(ilst, "RATING") {
        let hundred = old.trim().parse::<f64>().is_ok_and(|v| v > 5.0);
        let value = if hundred { (u16::from(stars) * 20).to_string() } else { stars.to_string() };
        ilst.replace_atom(Atom::new(mp4_ident("RATING"), AtomData::UTF8(value)));
        found = true;
    }
    if !found {
        ilst.insert(Atom::new(mp4_ident("FMPS_Rating"), AtomData::UTF8(to_fmps(stars))));
    }
}

impl Opened {
    fn rating(&self) -> Option<u8> {
        match self {
            Self::Flac(f) => f.vorbis_comments().and_then(vorbis_rating),
            Self::Vorbis(f) => vorbis_rating(f.vorbis_comments()),
            Self::Opus(f) => vorbis_rating(f.vorbis_comments()),
            Self::Mpeg(f) => f.id3v2().and_then(id3_rating),
            Self::Mp4(f) => f.ilst().and_then(mp4_rating),
        }
    }

    fn set(&mut self, stars: u8) {
        match self {
            Self::Flac(f) => {
                if let Some(tag) = f.vorbis_comments_mut() {
                    set_vorbis(tag, stars);
                } else {
                    let mut tag = VorbisComments::default();
                    set_vorbis(&mut tag, stars);
                    f.set_vorbis_comments(tag);
                }
            }
            Self::Vorbis(f) => set_vorbis(f.vorbis_comments_mut(), stars),
            Self::Opus(f) => set_vorbis(f.vorbis_comments_mut(), stars),
            Self::Mpeg(f) => {
                if let Some(tag) = f.id3v2_mut() {
                    set_id3(tag, stars);
                } else {
                    let mut tag = Id3v2Tag::default();
                    set_id3(&mut tag, stars);
                    f.set_id3v2(tag);
                }
            }
            Self::Mp4(f) => {
                if let Some(ilst) = f.ilst_mut() {
                    set_mp4(ilst, stars);
                } else {
                    let mut ilst = Ilst::default();
                    set_mp4(&mut ilst, stars);
                    f.set_ilst(ilst);
                }
            }
        }
    }

    /// Removes every rating field. Whether there was one.
    fn strip(&mut self) -> bool {
        match self {
            Self::Flac(f) => f.vorbis_comments_mut().is_some_and(strip_vorbis),
            Self::Vorbis(f) => strip_vorbis(f.vorbis_comments_mut()),
            Self::Opus(f) => strip_vorbis(f.vorbis_comments_mut()),
            Self::Mpeg(f) => f.id3v2_mut().is_some_and(strip_id3),
            Self::Mp4(f) => f.ilst_mut().is_some_and(strip_mp4),
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let mut options = WriteOptions::default();
        if let Self::Mpeg(f) = self
            && f.id3v2().is_some_and(|t| t.original_version() == Id3v2Version::V3)
        {
            options = options.use_id3v23(true);
        }
        let saved = match self {
            Self::Flac(f) => f.save_to_path(path, options),
            Self::Vorbis(f) => f.save_to_path(path, options),
            Self::Opus(f) => f.save_to_path(path, options),
            Self::Mpeg(f) => f.save_to_path(path, options),
            Self::Mp4(f) => f.save_to_path(path, options),
        };
        saved.map_err(|e| e.to_string())
    }
}

/// What a track says it is, for matching it to the library's songs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackTags {
    pub title: Option<String>,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
}

/// A track's title, album, artist and numbers, without reading its audio.
///
/// # Errors
///
/// When the file can't be read as audio.
pub fn track_tags(path: &Path) -> Result<TrackTags, String> {
    use lofty::prelude::*;
    let file = lofty::probe::Probe::open(path)
        .map_err(|e| e.to_string())?
        .options(ParseOptions::new().read_properties(false))
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else { return Ok(TrackTags::default()) };
    Ok(TrackTags {
        title: tag.title().map(std::borrow::Cow::into_owned),
        album: tag.album().map(std::borrow::Cow::into_owned),
        artist: tag.artist().map(std::borrow::Cow::into_owned),
        track: tag.track(),
        disc: tag.disk(),
    })
}

fn checked(stars: u8) -> Result<u8, String> {
    if (1..=5).contains(&stars) { Ok(stars) } else { Err("a rating is 1 to 5 stars".into()) }
}

/// The file's rating in stars (1 to 5), if it has one.
///
/// # Errors
///
/// When the file can't be read, or isn't a kind delune keeps ratings in.
pub fn read(path: &Path) -> Result<Option<u8>, String> {
    Ok(open(path)?.rating())
}

/// Give the file `stars` only if it has no rating. Returns the rating it already
/// had, which is left exactly as it was, or `None` when `stars` was written.
///
/// # Errors
///
/// When the file can't be read or written, or `stars` isn't 1 to 5.
pub fn fill(path: &Path, stars: u8) -> Result<Option<u8>, String> {
    let stars = checked(stars)?;
    let mut file = open(path)?;
    if let Some(existing) = file.rating() {
        return Ok(Some(existing));
    }
    file.set(stars);
    file.save(path)?;
    Ok(None)
}

/// Set the file's rating to `stars`, replacing the one it has: for when someone chose
/// this rating over the file's. Only rating fields change.
///
/// # Errors
///
/// When the file can't be read or written, or `stars` isn't 1 to 5.
pub fn replace(path: &Path, stars: u8) -> Result<(), String> {
    let stars = checked(stars)?;
    let mut file = open(path)?;
    if file.rating() == Some(stars) {
        return Ok(());
    }
    file.set(stars);
    file.save(path)
}

/// Remove the file's rating fields, and only those: for files that arrived carrying
/// someone else's ratings. Returns whether there were any. A file delune doesn't keep
/// ratings in is left alone.
///
/// # Errors
///
/// When the file can't be read or written.
pub fn strip(path: &Path) -> Result<bool, String> {
    let Ok(mut file) = open(path) else { return Ok(false) };
    if !file.strip() {
        return Ok(false);
    }
    file.save(path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::TextEncoding;
    use lofty::id3::v2::ExtendedTextFrame;
    use lofty::ogg::OggPictureStorage as _;
    use lofty::picture::{MimeType, Picture, PictureInformation, PictureType};
    use lofty::tag::Accessor;

    /// A FLAC file with no audio, holding these comments and a cover.
    fn flac(path: &Path, comments: &[(&str, &str)]) {
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x80, 0, 0, 34]);
        bytes.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
        let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36);
        bytes.extend_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&[0; 16]);
        std::fs::write(path, bytes).unwrap();
        let mut file = FlacFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap();
        let mut tag = VorbisComments::default();
        for (k, v) in comments {
            tag.push((*k).to_owned(), (*v).to_owned());
        }
        file.set_vorbis_comments(tag);
        file.insert_picture(
            Picture::unchecked(vec![0x89, b'P', b'N', b'G'])
                .mime_type(MimeType::Png)
                .pic_type(PictureType::CoverFront)
                .build(),
            Some(PictureInformation::default()),
        )
        .unwrap();
        file.save_to_path(path, WriteOptions::default()).unwrap();
    }

    fn comments(path: &Path) -> Vec<(String, String)> {
        let file = FlacFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap();
        file.vorbis_comments().unwrap().items().map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    fn pictures(path: &Path) -> usize {
        FlacFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap().pictures().len()
    }

    /// An MP3 of three silent frames with an ID3v2.3 tag.
    fn mp3(path: &Path, popm: Option<u8>) {
        let mut bytes = Vec::new();
        for _ in 0..3 {
            let mut frame = vec![0xFF, 0xFB, 0x90, 0x64];
            frame.resize(417, 0);
            bytes.extend(frame);
        }
        std::fs::write(path, bytes).unwrap();
        let mut file = MpegFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap();
        let mut tag = Id3v2Tag::default();
        tag.set_title("Archangel".into());
        tag.set_artist("Burial".into());
        tag.set_album("Untrue".into());
        tag.insert(Frame::UserText(ExtendedTextFrame::new(TextEncoding::UTF8, "MusicBrainz Album Id", "be7a")));
        if let Some(value) = popm {
            tag.insert(Frame::Popularimeter(PopularimeterFrame::new("MusicBee", value, 7)));
        }
        file.set_id3v2(tag);
        file.save_to_path(path, WriteOptions::default().use_id3v23(true)).unwrap();
    }

    fn id3(path: &Path) -> Id3v2Tag {
        MpegFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap().id3v2().unwrap().clone()
    }

    #[test]
    fn reads_every_common_scale() {
        assert_eq!(from_fmps("0.8"), Some(4));
        assert_eq!(from_fmps("1.0"), Some(5));
        assert_eq!(from_fmps("0"), None, "zero is unrated");
        assert_eq!(from_fmps("2"), None);
        assert_eq!(from_rating("3"), Some(3));
        assert_eq!(from_rating("80"), Some(4));
        assert_eq!(from_rating("100"), Some(5));
        assert_eq!(from_rating("0"), None);
        assert_eq!(from_rating("nonsense"), None);
        assert_eq!(from_popm(0), None);
        for stars in 1..=5 {
            assert_eq!(from_popm(to_popm(stars)), Some(stars));
            assert_eq!(from_fmps(&to_fmps(stars)), Some(stars));
        }
        assert_eq!(from_popm(64), Some(2));
        assert_eq!(from_popm(51), Some(2), "Picard's two stars");
    }

    #[test]
    fn filling_a_flac_adds_only_the_rating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.flac");
        let tags = [("TITLE", "Archangel"), ("ARTIST", "Burial"), ("ALBUM", "Untrue"), ("CUSTOMTHING", "kept")];
        flac(&path, &tags);
        let before = comments(&path);
        assert_eq!(read(&path).unwrap(), None);

        assert_eq!(fill(&path, 4).unwrap(), None, "written");
        assert_eq!(read(&path).unwrap(), Some(4));
        let after = comments(&path);
        let added: Vec<_> = after.iter().filter(|i| !before.contains(i)).collect();
        assert_eq!(added, [&(FMPS.to_owned(), "0.8".to_owned())], "only the rating is new");
        assert!(before.iter().all(|i| after.contains(i)), "nothing else changed or went");
        assert_eq!(pictures(&path), 1, "the cover stays");
    }

    #[test]
    fn filling_never_replaces_a_rating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.flac");
        flac(&path, &[("TITLE", "Archangel"), ("RATING", "60")]);
        let before = std::fs::read(&path).unwrap();
        assert_eq!(fill(&path, 5).unwrap(), Some(3), "it says what's there");
        assert_eq!(std::fs::read(&path).unwrap(), before, "the file wasn't written at all");
        assert_eq!(read(&path).unwrap(), Some(3));
    }

    #[test]
    fn replacing_keeps_the_fields_own_scale_and_nothing_else_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.flac");
        flac(&path, &[("TITLE", "Archangel"), ("RATING", "60"), ("COMMENT", "kept")]);
        replace(&path, 5).unwrap();
        assert_eq!(read(&path).unwrap(), Some(5));
        let after = comments(&path);
        assert!(after.contains(&("RATING".to_owned(), "100".to_owned())), "{after:?}");
        assert!(after.contains(&("TITLE".to_owned(), "Archangel".to_owned())));
        assert!(after.contains(&("COMMENT".to_owned(), "kept".to_owned())));
        assert_eq!(after.len(), 3, "no second rating field");
        assert_eq!(pictures(&path), 1);
        assert!(replace(&path, 0).is_err() && replace(&path, 6).is_err());
    }

    #[test]
    fn an_mp3_gets_a_popm_and_stays_id3v2_3() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.mp3");
        mp3(&path, None);
        let before = id3(&path);
        assert_eq!(before.original_version(), Id3v2Version::V3);
        assert_eq!(read(&path).unwrap(), None);

        assert_eq!(fill(&path, 2).unwrap(), None);
        let after = id3(&path);
        assert_eq!(after.original_version(), Id3v2Version::V3, "still ID3v2.3");
        assert_eq!(read(&path).unwrap(), Some(2));
        let others =
            |t: &Id3v2Tag| t.into_iter().filter(|f| !matches!(f, Frame::Popularimeter(_))).cloned().collect::<Vec<_>>();
        assert_eq!(others(&after), others(&before), "every other frame is as it was");
        assert_eq!(after.title().as_deref(), Some("Archangel"));
        let tags = track_tags(&path).unwrap();
        assert_eq!((tags.title.as_deref(), tags.album.as_deref()), (Some("Archangel"), Some("Untrue")));
    }

    #[test]
    fn an_mp3_rating_from_another_player_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.mp3");
        mp3(&path, Some(196));
        assert_eq!(read(&path).unwrap(), Some(4));
        assert_eq!(fill(&path, 1).unwrap(), Some(4));
        replace(&path, 5).unwrap();
        let tag = id3(&path);
        let popms: Vec<_> = tag
            .into_iter()
            .filter_map(|f| match f {
                Frame::Popularimeter(p) => Some((p.email.to_string(), p.rating, p.counter)),
                _ => None,
            })
            .collect();
        assert_eq!(popms, [("MusicBee".to_owned(), 255, 7)], "the player's own frame, play count kept");
    }

    #[test]
    fn stripping_removes_only_the_ratings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.flac");
        let tags = [
            ("TITLE", "Archangel"),
            ("FMPS_RATING", "0.4"),
            ("ALBUM", "Untrue"),
            ("RATING", "80"),
            ("RATING:WMP", "3"),
            ("CUSTOMTHING", "kept"),
        ];
        flac(&path, &tags);
        assert_eq!(read(&path).unwrap(), Some(2));

        assert!(strip(&path).unwrap());
        assert_eq!(read(&path).unwrap(), None);
        let kept: Vec<_> = comments(&path).into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(kept, ["TITLE=Archangel", "ALBUM=Untrue", "CUSTOMTHING=kept"], "the rest, in order");
        assert_eq!(pictures(&path), 1, "the cover stays");
        assert!(!strip(&path).unwrap(), "nothing left to strip, and the file isn't rewritten");
    }

    #[test]
    fn stripping_an_mp3_keeps_the_play_count_and_id3v2_3() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01.mp3");
        mp3(&path, Some(196));
        let before = id3(&path);
        assert_eq!(read(&path).unwrap(), Some(4));

        assert!(strip(&path).unwrap());
        assert_eq!(read(&path).unwrap(), None);
        let after = id3(&path);
        assert_eq!(after.original_version(), Id3v2Version::V3, "still ID3v2.3");
        let others =
            |t: &Id3v2Tag| t.into_iter().filter(|f| !matches!(f, Frame::Popularimeter(_))).cloned().collect::<Vec<_>>();
        assert_eq!(others(&after), others(&before), "every other frame is as it was");
        let popms: Vec<_> = after
            .into_iter()
            .filter_map(|f| match f {
                Frame::Popularimeter(p) => Some((p.email.to_string(), p.rating, p.counter)),
                _ => None,
            })
            .collect();
        assert_eq!(popms, [("MusicBee".to_owned(), 0, 7)], "unrated, play count kept");
    }

    #[test]
    fn other_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "hello").unwrap();
        assert!(read(&path).is_err());
        assert!(fill(&path, 3).is_err());
        assert!(!strip(&path).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }
}
