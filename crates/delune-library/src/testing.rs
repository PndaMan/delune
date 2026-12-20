//! Helpers for tests here and in the server: tagged audio files with no audio.

use std::fs;
use std::path::Path;

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::AudioFile as _;
use lofty::flac::FlacFile;
use lofty::ogg::tag::VorbisComments;

/// A FLAC file with no audio, holding exactly these comments.
///
/// # Panics
///
/// When the file can't be written.
pub fn flac(path: &Path, comments: &[(&str, &str)]) {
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

