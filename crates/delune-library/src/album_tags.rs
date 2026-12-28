//! An album's album-level tags as one set: read, compared, and written to every track
//! together.
//!
//! Navidrome groups tracks into albums by their tags, not their folder. aether's library
//! keeps the grouping it was first scanned with,
//! `musicbrainz_albumid|albumartistid,album,albumversion,releasedate`. So two tracks of
//! one release that disagree on any of those show as two albums. The year counts here:
//! Navidrome reads `YEAR` (Vorbis) and `©day` (MP4) as the release date.
//!
//! [`harmonise`] writes one complete set to every track of an album. It first keeps every
//! track's old tags in a trash batch, then reads each track back, and finally checks that
//! the folder makes exactly one Navidrome album. If any of that fails, every track is put
//! back as it was. [`undo`] puts a batch's tags back later.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, FileType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag, TagItem, TagType};
use serde::{Deserialize, Serialize};

use crate::trash;

/// An album-level tag. Every track of one release should carry the same value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Field {
    Album,
    AlbumArtist,
    AlbumArtistSort,
    /// `DATE` / `TDRC` / `©day`.
    Date,
    /// `RELEASEDATE` / `TDRL`.
    ReleaseDate,
    OriginalDate,
    /// `YEAR` (Vorbis, APE). `ID3v2` has no year of its own: the date carries it.
    Year,
    /// MusicBrainz release (album) id.
    ReleaseId,
    ReleaseGroupId,
    ReleaseArtistId,
    ReleaseType,
    /// Navidrome's `albumversion`: "Deluxe", "2011 Remaster" and the like.
    Version,
    Label,
    Catalog,
    DiscTotal,
    /// iTunes' explicit flag.
    Advisory,
    /// The track's disc number. Not album-level, so not in [`Field::ALL`]: a fix only
    /// sets it from the disc an album's name says ("Glass Orchard CD2").
    Disc,
    /// The track's number, set where a fix numbers one part on from another.
    Track,
    /// How many tracks the track's disc has, set with [`Field::Track`].
    TrackTotal,
}

impl Field {
    pub const ALL: [Self; 16] = [
        Self::Album,
        Self::AlbumArtist,
        Self::AlbumArtistSort,
        Self::Date,
        Self::ReleaseDate,
        Self::OriginalDate,
        Self::Year,
        Self::ReleaseId,
        Self::ReleaseGroupId,
        Self::ReleaseArtistId,
        Self::ReleaseType,
        Self::Version,
        Self::Label,
        Self::Catalog,
        Self::DiscTotal,
        Self::Advisory,
    ];

    /// The generic key; `None` for the version, which only Vorbis comments hold by name.
    const fn key(self) -> Option<ItemKey> {
        Some(match self {
            Self::Album => ItemKey::AlbumTitle,
            Self::AlbumArtist => ItemKey::AlbumArtist,
            Self::AlbumArtistSort => ItemKey::AlbumArtistSortOrder,
            Self::Date => ItemKey::RecordingDate,
            Self::ReleaseDate => ItemKey::ReleaseDate,
            Self::OriginalDate => ItemKey::OriginalReleaseDate,
            Self::Year => ItemKey::Year,
            Self::ReleaseId => ItemKey::MusicBrainzReleaseId,
            Self::ReleaseGroupId => ItemKey::MusicBrainzReleaseGroupId,
            Self::ReleaseArtistId => ItemKey::MusicBrainzReleaseArtistId,
            Self::ReleaseType => ItemKey::MusicBrainzReleaseType,
            Self::Label => ItemKey::Label,
            Self::Catalog => ItemKey::CatalogNumber,
            Self::DiscTotal => ItemKey::DiscTotal,
            Self::Advisory => ItemKey::ParentalAdvisory,
            Self::Version | Self::Disc | Self::Track | Self::TrackTotal => return None,
        })
    }

    /// Whether a tag of this kind can hold this field.
    #[must_use]
    pub fn fits(self, tag_type: TagType) -> bool {
        match self.key() {
            // The explicit flag is a number in MP4 that a text value doesn't round-trip.
            Some(ItemKey::ParentalAdvisory) => {
                tag_type != TagType::Mp4Ilst && ItemKey::ParentalAdvisory.map_key(tag_type).is_some()
            }
            Some(key) => key.map_key(tag_type).is_some(),
            None => tag_type == TagType::VorbisComments,
        }
    }

    fn numeric(self) -> bool {
        matches!(self, Self::DiscTotal | Self::Advisory)
    }
}

/// The names the version goes by in Vorbis comments, as Navidrome reads them.
const VERSION_KEYS: &[&str] = &["ALBUMVERSION", "MUSICBRAINZ_ALBUMCOMMENT", "MUSICBRAINZ ALBUM COMMENT"];

/// Album-level values: a field that's missing or empty isn't set.
pub type Values = BTreeMap<Field, Vec<String>>;

/// What one track says about its album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub tag_type: TagTypeName,
    pub values: Values,
    /// The track artist, which Navidrome uses when there's no album artist.
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub disc: Option<u32>,
    #[serde(default)]
    pub track: Option<u32>,
    /// How many tracks its disc has, as the track says.
    #[serde(default)]
    pub track_total: Option<u32>,
    #[serde(default)]
    pub title: Option<String>,
}

/// [`TagType`], serialisable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TagTypeName {
    Vorbis,
    Id3v2,
    Mp4,
    Ape,
    Other,
}

impl TagTypeName {
    const fn of(tag_type: TagType) -> Self {
        match tag_type {
            TagType::VorbisComments => Self::Vorbis,
            TagType::Id3v2 => Self::Id3v2,
            TagType::Mp4Ilst => Self::Mp4,
            TagType::Ape => Self::Ape,
            _ => Self::Other,
        }
    }

    const fn tag_type(self) -> TagType {
        match self {
            Self::Vorbis => TagType::VorbisComments,
            Self::Id3v2 => TagType::Id3v2,
            Self::Mp4 => TagType::Mp4Ilst,
            Self::Ape => TagType::Ape,
            Self::Other => TagType::RiffInfo,
        }
    }
}

fn tidy_value(field: Field, value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if field.numeric() {
        return value.parse::<u32>().ok().map(|n| n.to_string()).or_else(|| Some(value.to_owned()));
    }
    Some(value.to_owned())
}

fn clean(field: Field, values: impl Iterator<Item = impl AsRef<str>>) -> Vec<String> {
    values.filter_map(|v| tidy_value(field, v.as_ref())).collect()
}

/// The version from Vorbis comments, read as their own format.
fn vorbis_version(path: &Path) -> Vec<String> {
    with_vorbis(path, |tag| {
        VERSION_KEYS.iter().flat_map(|k| tag.get_all(k).map(str::to_owned).collect::<Vec<_>>()).collect()
    })
    .unwrap_or_default()
}

fn with_vorbis<T>(path: &Path, read: impl FnOnce(&lofty::ogg::tag::VorbisComments) -> T) -> Option<T> {
    use lofty::flac::FlacFile;
    use lofty::ogg::{OpusFile, VorbisFile};
    let kind = Probe::open(path).ok()?.guess_file_type().ok()?.file_type()?;
    let mut file = fs::File::open(path).ok()?;
    let options = ParseOptions::new().read_properties(false);
    match kind {
        FileType::Flac => FlacFile::read_from(&mut file, options).ok()?.vorbis_comments().map(read),
        FileType::Vorbis => Some(read(VorbisFile::read_from(&mut file, options).ok()?.vorbis_comments())),
        FileType::Opus => Some(read(OpusFile::read_from(&mut file, options).ok()?.vorbis_comments())),
        _ => None,
    }
}

/// Set the version in a file's Vorbis comments, leaving everything else as it was.
fn write_vorbis_version(path: &Path, values: &[String]) -> Result<(), String> {
    use lofty::flac::FlacFile;
    use lofty::ogg::tag::VorbisComments;
    use lofty::ogg::{OpusFile, VorbisFile};
    fn set(tag: &mut VorbisComments, values: &[String]) {
        // Field names match in any case, which `VorbisComments::remove` doesn't.
        let is_version = |key: &str| VERSION_KEYS.iter().any(|k| k.eq_ignore_ascii_case(key));
        let others: Vec<(String, String)> = tag.take_items().filter(|(key, _)| !is_version(key)).collect();
        for (key, value) in others {
            tag.push(key, value);
        }
        for value in values {
            tag.push("ALBUMVERSION".to_owned(), value.clone());
        }
    }
    let kind =
        Probe::open(path).and_then(|p| p.guess_file_type().map_err(Into::into)).map_err(|e| e.to_string())?.file_type();
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let options = ParseOptions::new().read_properties(false);
    let saved = match kind {
        Some(FileType::Flac) => {
            let mut f = FlacFile::read_from(&mut file, options).map_err(|e| e.to_string())?;
            if let Some(tag) = f.vorbis_comments_mut() {
                set(tag, values);
            } else {
                let mut tag = VorbisComments::default();
                set(&mut tag, values);
                f.set_vorbis_comments(tag);
            }
            drop(file);
            f.save_to_path(path, WriteOptions::default())
        }
        Some(FileType::Vorbis) => {
            let mut f = VorbisFile::read_from(&mut file, options).map_err(|e| e.to_string())?;
            set(f.vorbis_comments_mut(), values);
            drop(file);
            f.save_to_path(path, WriteOptions::default())
        }
        Some(FileType::Opus) => {
            let mut f = OpusFile::read_from(&mut file, options).map_err(|e| e.to_string())?;
            set(f.vorbis_comments_mut(), values);
            drop(file);
            f.save_to_path(path, WriteOptions::default())
        }
        _ => return Ok(()),
    };
    saved.map_err(|e| e.to_string())
}

/// Read what a track says about its album, without decoding audio.
///
/// # Errors
///
/// When the file can't be read as tagged audio.
pub fn read(path: &Path) -> Result<Read, String> {
    let file = Probe::open(path)
        .map_err(|e| e.to_string())?
        .options(ParseOptions::new().read_properties(false))
        .read()
        .map_err(|e| e.to_string())?;
    let primary = file.primary_tag_type();
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let tag_type = tag.map_or(primary, Tag::tag_type);
    let mut values = Values::new();
    if let Some(tag) = tag {
        for field in Field::ALL {
            let Some(key) = field.key() else { continue };
            if !field.fits(tag_type) {
                continue;
            }
            let mut found = clean(field, tag.get_strings(key));
            // ID3v2 keeps the label in `TPUB`, which reads back as the publisher.
            if found.is_empty() && field == Field::Label && tag_type == TagType::Id3v2 {
                found = clean(field, tag.get_strings(ItemKey::Publisher));
            }
            if !found.is_empty() {
                values.insert(field, found);
            }
        }
    }
    if Field::Version.fits(tag_type) {
        let version = clean(Field::Version, vorbis_version(path).iter());
        if !version.is_empty() {
            values.insert(Field::Version, version);
        }
    }
    let text = |key: ItemKey| tag.and_then(|t| t.get_string(key)).map(str::trim).filter(|s| !s.is_empty());
    Ok(Read {
        tag_type: TagTypeName::of(tag_type),
        values,
        artist: text(ItemKey::TrackArtist).map(str::to_owned),
        disc: tag.and_then(Accessor::disk),
        track: tag.and_then(Accessor::track),
        track_total: tag.and_then(Accessor::track_total),
        title: text(ItemKey::TrackTitle).map(str::to_owned),
    })
}

/// A year with no date becomes the date too, so every format says the year somewhere,
/// `ID3v2` (which has no year tag of its own) included.
#[must_use]
pub fn normalise(mut values: Values) -> Values {
    values.retain(|_, v| !v.is_empty());
    if !values.contains_key(&Field::Date)
        && let Some(year) = values.get(&Field::Year).cloned()
    {
        values.insert(Field::Date, year);
    }
    values
}

/// `values` limited to what a tag of `tag_type` holds.
#[must_use]
pub fn for_tag(values: &Values, tag_type: TagTypeName) -> Values {
    let tag_type = tag_type.tag_type();
    values.iter().filter(|(f, v)| f.fits(tag_type) && !v.is_empty()).map(|(f, v)| (*f, v.clone())).collect()
}

/// The album Navidrome puts a track in, as `musicbrainz_albumid|albumartistid,album,albumversion,releasedate`
/// works it out: the MusicBrainz release when there is one, otherwise the album artist,
/// album, version and release date together.
#[must_use]
pub fn navidrome_key(read: &Read) -> String {
    let get = |f: Field| read.values.get(&f).map(|v| v.join("\u{1e}")).unwrap_or_default();
    let release = get(Field::ReleaseId);
    if !release.is_empty() {
        return format!("mbid:{}", release.to_lowercase());
    }
    // Without an album artist, the track artist without its guests ("feat."); names
    // and the album compare in any case, as Navidrome's do.
    let artist = Some(get(Field::AlbumArtist))
        .filter(|a| !a.is_empty())
        .or_else(|| read.artist.as_deref().map(|a| crate::merge::main_artist(a).to_owned()))
        .unwrap_or_default()
        .to_lowercase();
    // What Navidrome reads as the release date, by format: `TDRL`; `RELEASEDATE` then
    // `YEAR`; `©day`.
    let release_date = match read.tag_type {
        TagTypeName::Vorbis | TagTypeName::Ape => {
            Some(get(Field::ReleaseDate)).filter(|d| !d.is_empty()).unwrap_or_else(|| get(Field::Year))
        }
        TagTypeName::Mp4 => Some(get(Field::ReleaseDate)).filter(|d| !d.is_empty()).unwrap_or_else(|| get(Field::Date)),
        TagTypeName::Id3v2 | TagTypeName::Other => get(Field::ReleaseDate),
    };
    format!("{artist}\u{1f}{}\u{1f}{}\u{1f}{release_date}", get(Field::Album).to_lowercase(), get(Field::Version))
}

/// Write `target`'s album-level tags to `path`: every field the format holds is set to
/// `target`'s value, or removed when `target` has none. Nothing else changes.
fn write(path: &Path, target: &Values) -> Result<(), String> {
    let mut file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    if file.primary_tag().is_none() {
        let tag_type = file.primary_tag_type();
        file.insert_tag(Tag::new(tag_type));
    }
    let tag = file.primary_tag_mut().ok_or("no tag to write")?;
    let tag_type = tag.tag_type();
    for field in Field::ALL {
        let Some(key) = field.key() else { continue };
        if !field.fits(tag_type) {
            continue;
        }
        tag.remove_key(key);
        if field == Field::Label && tag_type == TagType::Id3v2 {
            tag.remove_key(ItemKey::Publisher);
        }
        for value in target.get(&field).into_iter().flatten() {
            tag.push(TagItem::new(key, ItemValue::Text(value.clone())));
        }
    }
    file.save_to_path(path, WriteOptions::default()).map_err(|e| e.to_string())?;
    if Field::Version.fits(tag_type) {
        write_vorbis_version(path, target.get(&Field::Version).map_or(&[][..], Vec::as_slice))?;
    }
    Ok(())
}

/// Set a track's disc, track number and track total where `place` says; 0 removes one.
fn write_place(path: &Path, place: Place) -> Result<(), String> {
    let mut file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    if file.primary_tag().is_none() {
        let tag_type = file.primary_tag_type();
        file.insert_tag(Tag::new(tag_type));
    }
    let tag = file.primary_tag_mut().ok_or("no tag to write")?;
    match place.disc {
        Some(0) => tag.remove_disk(),
        Some(d) => tag.set_disk(d),
        None => {}
    }
    match place.track {
        Some(0) => tag.remove_track(),
        Some(n) => tag.set_track(n),
        None => {}
    }
    match place.track_total {
        Some(0) => tag.remove_track_total(),
        Some(n) => tag.set_track_total(n),
        None => {}
    }
    file.save_to_path(path, WriteOptions::default()).map_err(|e| e.to_string())
}

/// A track's album tags before [`harmonise`] changed them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Before {
    file: String,
    values: Values,
    /// The disc number before, when the change set one: 0 for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    disc: Option<u32>,
    /// The track number before, when the change set one: 0 for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    track: Option<u32>,
    /// The track total before, when the change set one: 0 for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    track_total: Option<u32>,
}

/// In a trash batch: every track's album tags from before, one JSON line each.
pub const BACKUP: &str = ".delune-album-tags";

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn keep(root: &Path, batch: &str, befores: &[Before]) -> io::Result<()> {
    use std::io::Write as _;
    let dir = root.join(trash::DIR).join(batch);
    fs::create_dir_all(&dir)?;
    let mut file = fs::OpenOptions::new().create(true).append(true).open(dir.join(BACKUP))?;
    for before in befores {
        writeln!(file, "{}", serde_json::to_string(before).map_err(io::Error::other)?)?;
    }
    file.sync_all()
}

/// What [`harmonise`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Harmonised {
    /// Tracks whose tags changed.
    pub retagged: usize,
}

/// Why [`harmonise`] put everything back.
#[derive(Debug, thiserror::Error)]
pub enum HarmoniseError {
    #[error("{0}")]
    Io(#[from] io::Error),
    /// A track couldn't be read or written, or didn't keep what was written.
    #[error("{0}")]
    Track(String),
    /// The tracks would still show as several albums.
    #[error("{0}")]
    Split(String),
}

/// Give every track in `files` (absolute paths under `root`) the album tags `target`,
/// keeping their old tags in trash batch `batch` first. Each track is read back
/// afterwards, and the tracks must then make exactly one Navidrome album. If anything
/// fails, every track goes back to how it was and the error says why.
///
/// # Errors
///
/// See [`HarmoniseError`]. Nothing is left half done.
pub fn harmonise(root: &Path, files: &[PathBuf], target: &Values, batch: &str) -> Result<Harmonised, HarmoniseError> {
    harmonise_places(root, files, target, &[], batch)
}

/// Where a fix puts one track: its disc, track number and track total, where `Some`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place {
    pub disc: Option<u32>,
    pub track: Option<u32>,
    pub track_total: Option<u32>,
}

impl Place {
    /// What this changes on a track that reads `read`: the same place with only what differs.
    fn new_for(self, read: &Read) -> Self {
        let differs = |want: Option<u32>, now: Option<u32>| want.filter(|w| *w > 0 && now != Some(*w));
        Self {
            disc: differs(self.disc, read.disc),
            track: differs(self.track, read.track),
            track_total: differs(self.track_total, read.track_total),
        }
    }

    fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// What `read` says of the fields this sets: 0 for none.
    fn before(self, read: &Read) -> Self {
        let was = |set: Option<u32>, now: Option<u32>| set.map(|_| now.unwrap_or(0));
        Self {
            disc: was(self.disc, read.disc),
            track: was(self.track, read.track),
            track_total: was(self.track_total, read.track_total),
        }
    }
}

/// [`harmonise`], also putting each track in `files` at the place at its index in
/// `places` (missing or `None` fields stay): the discs of an album ripped as "… CD1" and
/// "… CD2", or the second half of an album numbered on from the first.
///
/// # Errors
///
/// As for [`harmonise`].
pub fn harmonise_places(
    root: &Path,
    files: &[PathBuf],
    target: &Values,
    places: &[Place],
    batch: &str,
) -> Result<Harmonised, HarmoniseError> {
    let target = normalise(target.clone());
    let mut reads = Vec::with_capacity(files.len());
    for file in files {
        let read = read(file).map_err(|e| HarmoniseError::Track(format!("{}: {e}", relative(root, file))))?;
        reads.push(read);
    }
    let place = |i: usize| places.get(i).copied().unwrap_or_default();
    let moving = |i: usize, r: &Read| place(i).new_for(r);
    let changing: Vec<bool> = reads
        .iter()
        .enumerate()
        .map(|(i, r)| for_tag(&r.values, r.tag_type) != for_tag(&target, r.tag_type) || !moving(i, r).is_empty())
        .collect();
    let befores: Vec<Before> = files
        .iter()
        .zip(&reads)
        .zip(&changing)
        .enumerate()
        .filter(|(_, (_, changes))| **changes)
        .map(|(i, ((f, r), _))| {
            let was = moving(i, r).before(r);
            Before {
                file: relative(root, f),
                values: r.values.clone(),
                disc: was.disc,
                track: was.track,
                track_total: was.track_total,
            }
        })
        .collect();
    // The backup is on disk before the first track changes.
    if !befores.is_empty() {
        keep(root, batch, &befores)?;
    }

    let mut done = Harmonised::default();
    let outcome = (|| {
        for (i, ((file, read), changes)) in files.iter().zip(&reads).zip(&changing).enumerate() {
            if !changes {
                continue;
            }
            let wanted = for_tag(&target, read.tag_type);
            write(file, &wanted).map_err(|e| HarmoniseError::Track(format!("{}: {e}", relative(root, file))))?;
            let to = moving(i, read);
            if !to.is_empty() {
                write_place(file, to).map_err(|e| HarmoniseError::Track(format!("{}: {e}", relative(root, file))))?;
            }
            done.retagged += 1;
        }
        let mut keys = BTreeSet::new();
        for (i, file) in files.iter().enumerate() {
            let after = read(file).map_err(|e| HarmoniseError::Track(format!("{}: {e}", relative(root, file))))?;
            if !moving(i, &after).is_empty() {
                return Err(HarmoniseError::Track(format!("{} didn't keep its place", relative(root, file))));
            }
            let (got, wanted) = (for_tag(&after.values, after.tag_type), for_tag(&target, after.tag_type));
            if got != wanted {
                let lost: Vec<String> = Field::ALL
                    .iter()
                    .filter(|f| got.get(f) != wanted.get(f))
                    .map(|f| format!("{f:?}: {:?} not {:?}", got.get(f), wanted.get(f)))
                    .collect();
                return Err(HarmoniseError::Track(format!(
                    "{} didn't keep its new album tags ({})",
                    relative(root, file),
                    lost.join(", ")
                )));
            }
            keys.insert(navidrome_key(&after));
        }
        if keys.len() > 1 {
            return Err(HarmoniseError::Split(format!(
                "The tracks would still show as {} albums in Navidrome",
                keys.len()
            )));
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            for dir in files.iter().filter_map(|f| f.parent()).collect::<BTreeSet<_>>() {
                crate::tidy::nudge(dir);
            }
            Ok(done)
        }
        Err(error) => {
            put_back(root, &befores);
            Err(error)
        }
    }
}

fn put_back(root: &Path, befores: &[Before]) {
    for before in befores.iter().rev() {
        if !trash::is_safe(&before.file) {
            continue;
        }
        let path = root.join(&before.file);
        if path.is_file()
            && let Err(error) = write(&path, &before.values).and_then(|()| {
                let place = Place { disc: before.disc, track: before.track, track_total: before.track_total };
                if place.is_empty() { Ok(()) } else { write_place(&path, place) }
            })
        {
            tracing::warn!(%error, path = %path.display(), "couldn't put album tags back");
        }
    }
}

/// Put back the album tags batch `batch` changed, newest change first.
pub fn undo(root: &Path, batch: &str) {
    let Ok(text) = fs::read_to_string(root.join(trash::DIR).join(batch).join(BACKUP)) else { return };
    let befores: Vec<Before> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    put_back(root, &befores);
    let dirs: BTreeSet<PathBuf> =
        befores.iter().filter_map(|b| root.join(&b.file).parent().map(Path::to_path_buf)).collect();
    for dir in dirs {
        crate::tidy::nudge(&dir);
    }
}

/// The tracks batch `batch` kept album tags for, library-relative.
#[must_use]
pub fn backed_up(root: &Path, batch: &str) -> Vec<String> {
    let text = fs::read_to_string(root.join(trash::DIR).join(batch).join(BACKUP)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str::<Before>(l).ok()).map(|b| b.file).collect()
}

/// The values most tracks share, taken whole from one track: the one whose Navidrome
/// album most other tracks are in (the first such track on a tie). Taking them from a
/// single track means the set never mixes two releases' ids and dates.
#[must_use]
pub fn reference(reads: &[Read]) -> Values {
    reference_named(reads, None)
}

/// A release id is never lost: when `target` names none and the tracks it's for name
/// exactly one, `target` takes it.
pub fn keep_release<'a>(target: &mut Values, reads: impl IntoIterator<Item = &'a Read>) {
    if target.contains_key(&Field::ReleaseId) {
        return;
    }
    let ids: BTreeSet<&Vec<String>> = reads.into_iter().filter_map(|r| r.values.get(&Field::ReleaseId)).collect();
    if let [id] = ids.into_iter().collect::<Vec<_>>()[..] {
        target.insert(Field::ReleaseId, id.clone());
    }
}

/// Whether an album name is written in mixed or title case, not all lower or all upper.
fn mixed_case(album: &str) -> bool {
    album.chars().any(char::is_lowercase) && album.chars().any(char::is_uppercase)
}

/// [`reference()`], where `named` is how the folder spells the album: a track spelling it
/// exactly, case and all, gives the set, so no track that does is ever respelt.
/// Otherwise, within one Navidrome album, the album name most tracks spell exactly wins
/// (names compare in any case there, so two "glass orchard" mustn't respell three
/// "Glass Orchard"); on a tie, mixed or title case over all lower or all upper.
#[must_use]
pub fn reference_named(reads: &[Read], named: Option<&str>) -> Values {
    let album = |r: &Read| r.values.get(&Field::Album).and_then(|v| v.first()).cloned();
    let pool: Vec<usize> = match named {
        Some(name) if reads.iter().any(|r| album(r).as_deref() == Some(name)) => {
            (0..reads.len()).filter(|&i| album(&reads[i]).as_deref() == Some(name)).collect()
        }
        _ => (0..reads.len()).collect(),
    };
    let keys: Vec<String> = reads.iter().map(navidrome_key).collect();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for key in &keys {
        *counts.entry(key.as_str()).or_default() += 1;
    }
    let spelling = |i: usize| {
        let name = album(&reads[i]);
        reads.iter().filter(|r| album(r) == name).count()
    };
    let best = pool.into_iter().max_by_key(|&i| {
        (
            counts[keys[i].as_str()],
            spelling(i),
            album(&reads[i]).is_some_and(|a| mixed_case(&a)),
            reads[i].values.len(),
            std::cmp::Reverse(i),
        )
    });
    best.map(|i| normalise(reads[i].values.clone())).unwrap_or_default()
}

/// The audio files directly in `dir`, skipping hidden ones.
#[must_use]
pub fn audio_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && crate::health::is_audio(p))
        .filter(|p| !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.')))
        .collect();
    files.sort();
    files
}

/// How many Navidrome albums the tracks in `dir` make, by key.
#[must_use]
pub fn albums_in(dir: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let mut out: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for file in audio_in(dir) {
        if let Ok(read) = read(&file) {
            out.entry(navidrome_key(&read)).or_default().push(file);
        }
    }
    out
}

/// `Ok` when `dir` makes at most one Navidrome album; otherwise a one-line reason.
///
/// # Errors
///
/// The reason, naming the folder and how many albums it would show as.
pub fn check_one_album(root: &Path, dir: &Path) -> Result<(), String> {
    let albums = albums_in(dir);
    if albums.len() > 1 {
        return Err(format!("{} would show as {} albums in Navidrome", relative(root, dir), albums.len()));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
