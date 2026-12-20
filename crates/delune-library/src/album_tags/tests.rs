use super::*;

use lofty::flac::FlacFile;
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;

/// A FLAC file with no audio, holding exactly these comments.
pub(crate) fn flac(path: &Path, comments: &[(&str, &str)]) {
    let mut bytes = b"fLaC".to_vec();
    bytes.extend_from_slice(&[0x80, 0, 0, 34]);
    bytes.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
    let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36);
    bytes.extend_from_slice(&packed.to_be_bytes());
    bytes.extend_from_slice(&[0; 16]);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    let mut file = FlacFile::read_from(&mut fs::File::open(path).unwrap(), ParseOptions::new()).unwrap();
    let mut tag = VorbisComments::default();
    for (k, v) in comments {
        tag.push((*k).to_owned(), (*v).to_owned());
    }
    file.set_vorbis_comments(tag);
    file.save_to_path(path, WriteOptions::default()).unwrap();
}

/// An MP3 of three silent frames with an ID3v2.3 tag naming the track.
fn mp3(path: &Path, title: &str) {
    use lofty::id3::v2::Id3v2Tag;
    let mut bytes = Vec::new();
    for _ in 0..3 {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x64];
        frame.resize(417, 0);
        bytes.extend(frame);
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    let mut file = MpegFile::read_from(&mut fs::File::open(path).unwrap(), ParseOptions::new()).unwrap();
    let mut tag = Id3v2Tag::default();
    tag.set_title(title.into());
    tag.set_artist("Pink Floyd".into());
    file.set_id3v2(tag);
    file.save_to_path(path, WriteOptions::default().use_id3v23(true)).unwrap();
}

/// A short silent AAC file, as ffmpeg writes one, with no tags.
fn m4a(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, include_bytes!("silence.m4a")).unwrap();
}

fn set(pairs: &[(Field, &str)]) -> Values {
    let mut values = Values::new();
    for (field, value) in pairs {
        values.entry(*field).or_default().push((*value).to_owned());
    }
    values
}

fn full_set() -> Values {
    set(&[
        (Field::Album, "Wish You Were Here 50 [Explicit]"),
        (Field::AlbumArtist, "Pink Floyd"),
        (Field::AlbumArtistSort, "Pink Floyd"),
        (Field::Date, "2025-12-12"),
        (Field::ReleaseDate, "2025-12-12"),
        (Field::OriginalDate, "1975-09-12"),
        (Field::Year, "2025"),
        (Field::ReleaseId, "3a6f1b9e-0000-4000-8000-000000000050"),
        (Field::ReleaseGroupId, "8b7c6d5e-0000-4000-8000-000000001975"),
        (Field::ReleaseArtistId, "83d91898-7763-47d7-b03b-b92132375c47"),
        (Field::ReleaseType, "album"),
        (Field::Version, "50th Anniversary"),
        (Field::Label, "Pink Floyd Records"),
        (Field::Catalog, "PFR50"),
        (Field::DiscTotal, "2"),
        (Field::Advisory, "1"),
    ])
}

#[test]
fn every_format_keeps_the_whole_set() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("Pink Floyd/Wish You Were Here 50");
    let files = [dir.join("01.flac"), dir.join("02.mp3"), dir.join("03.m4a")];
    flac(&files[0], &[("TITLE", "Shine On"), ("ARTIST", "Pink Floyd")]);
    mp3(&files[1], "Welcome to the Machine");
    m4a(&files[2]);
    let target = full_set();
    harmonise(root, &files, &target, "1-0").unwrap();
    for file in &files {
        let read = read(file).unwrap();
        assert_eq!(read.values, for_tag(&target, read.tag_type), "{}", file.display());
    }
    // Every format names the year somewhere Navidrome reads it.
    let mp3 = read(&files[1]).unwrap();
    assert_eq!(mp3.tag_type, TagTypeName::Id3v2);
    assert_eq!(mp3.values[&Field::Date], ["2025-12-12"]);
    assert!(!mp3.values.contains_key(&Field::Year), "ID3v2 has no year of its own");
    assert_eq!(read(&files[0]).unwrap().values[&Field::Version], ["50th Anniversary"]);
    // Other tags stay as they were.
    let flac_tags = crate::rating::track_tags(&files[0]).unwrap();
    assert_eq!(flac_tags.title.as_deref(), Some("Shine On"));
    assert_eq!(crate::rating::track_tags(&files[1]).unwrap().title.as_deref(), Some("Welcome to the Machine"));
}

#[test]
fn a_year_alone_becomes_the_date_on_an_mp3() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("A/B/01.mp3");
    mp3(&file, "Have a Cigar");
    let target = set(&[(Field::Album, "B"), (Field::AlbumArtist, "A"), (Field::Year, "2011")]);
    harmonise(tmp.path(), std::slice::from_ref(&file), &target, "1-0").unwrap();
    assert_eq!(read(&file).unwrap().values[&Field::Date], ["2011"]);
}

/// One downloaded copy whose tracks disagree on year, date, MusicBrainz id and album
/// artist ends up as one album, and the backup puts it back.
#[test]
fn a_disagreeing_copy_becomes_one_album_and_can_go_back() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("Pink Floyd/Wish You Were Here 50 [Explicit]");
    let album = ("ALBUM", "Wish You Were Here 50 [Explicit]");
    flac(&dir.join("01.flac"), &[album, ("ALBUMARTIST", "Pink Floyd"), ("DATE", "2025"), ("YEAR", "2025")]);
    flac(&dir.join("02.flac"), &[album, ("ALBUMARTIST", "Pink Floyd"), ("DATE", "2025"), ("YEAR", "2025")]);
    flac(&dir.join("03.flac"), &[album, ("ALBUMARTIST", "Pink Floyd"), ("DATE", "2011"), ("YEAR", "2011")]);
    flac(&dir.join("04.flac"), &[album, ("ALBUMARTIST", "Pink Floyd; David Gilmour"), ("DATE", "2025")]);
    flac(
        &dir.join("05.flac"),
        &[album, ("ALBUMARTIST", "Pink Floyd"), ("DATE", "2025"), ("YEAR", "2025"), ("MUSICBRAINZ_ALBUMID", "x")],
    );
    assert_eq!(albums_in(&dir).len(), 4, "Navidrome shows four albums");
    assert!(check_one_album(root, &dir).is_err());

    let files = audio_in(&dir);
    let reads: Vec<Read> = files.iter().map(|f| read(f).unwrap()).collect();
    let target = reference(&reads);
    assert_eq!(target[&Field::Year], ["2025"], "taken from the tracks most agree with");
    assert!(!target.contains_key(&Field::ReleaseId), "one track's stray id isn't the album's");
    let befores: Vec<Values> = reads.iter().map(|r| r.values.clone()).collect();
    let done = harmonise(root, &files, &target, "7-0").unwrap();
    assert_eq!(done.retagged, 3);
    assert_eq!(albums_in(&dir).len(), 1);
    check_one_album(root, &dir).unwrap();
    assert_eq!(backed_up(root, "7-0").len(), 3, "every changed track's old tags were kept");

    undo(root, "7-0");
    let after: Vec<Values> = files.iter().map(|f| read(f).unwrap().values).collect();
    assert_eq!(after, befores);
}

#[test]
fn a_track_that_cant_be_read_stops_it_before_anything_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("A/B");
    flac(&dir.join("01.flac"), &[("ALBUM", "B"), ("DATE", "2001")]);
    fs::write(dir.join("02.flac"), b"not audio").unwrap();
    let before = fs::read(dir.join("01.flac")).unwrap();
    let target = set(&[(Field::Album, "B"), (Field::Date, "2002")]);
    assert!(harmonise(root, &audio_in(&dir), &target, "1-0").is_err());
    assert_eq!(fs::read(dir.join("01.flac")).unwrap(), before);
}

#[test]
fn the_navidrome_key_follows_what_it_reads_per_format() {
    let vorbis = Read {
        tag_type: TagTypeName::Vorbis,
        values: set(&[(Field::Album, "X"), (Field::AlbumArtist, "A"), (Field::Year, "2011")]),
        artist: None,
        disc: None,
        track: None,
        title: None,
    };
    let mut later = vorbis.clone();
    later.values.insert(Field::Year, vec!["2025".into()]);
    assert_ne!(navidrome_key(&vorbis), navidrome_key(&later), "YEAR is the release date to Navidrome");
    let mut id3 = vorbis.clone();
    id3.tag_type = TagTypeName::Id3v2;
    let mut id3_later = later.clone();
    id3_later.tag_type = TagTypeName::Id3v2;
    assert_eq!(navidrome_key(&id3), navidrome_key(&id3_later), "but not on an MP3");
    let mut with_id = vorbis.clone();
    with_id.values.insert(Field::ReleaseId, vec!["ABC".into()]);
    let mut other = later;
    other.values.insert(Field::ReleaseId, vec!["abc".into()]);
    assert_eq!(navidrome_key(&with_id), navidrome_key(&other), "a MusicBrainz id settles it");
}
