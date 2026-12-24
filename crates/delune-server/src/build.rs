//! Which commit the running server was deployed from.
//!
//! Whoever deploys delune writes the commit to a file and names it in `DELUNE_COMMIT_FILE`
//! (the NixOS module does). It isn't built in or passed as a variable because most commits
//! don't touch the server: those then change the file, with no rebuild and no restart.

use std::io::Read;
use std::path::{Path, PathBuf};

pub(crate) fn commit_file() -> Option<PathBuf> {
    std::env::var_os("DELUNE_COMMIT_FILE").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The commit in the file right now. Anything that doesn't look like one counts as unknown.
pub(crate) fn commit(file: Option<&Path>) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(file?).ok()?.take(64).read_to_string(&mut text).ok()?;
    let commit = text.trim();
    let valid = (7..=40).contains(&commit.len()) && commit.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| commit.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_what_looks_like_a_commit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commit");
        assert_eq!(commit(None), None);
        assert_eq!(commit(Some(&path)), None, "no such file");
        assert_eq!(commit(Some(dir.path())), None, "a folder");

        let full = "564744c5af0c37d1258c48e2e49f4a2c22b7ab6d";
        for (text, expected) in [
            (full.to_owned(), Some(full)),
            (format!("{full}\n"), Some(full)),
            ("564744c".to_owned(), Some("564744c")),
            (String::new(), None),
            ("564744".to_owned(), None),
            (format!("{full}0"), None),
            (format!("{full}-dirty"), None),
            ("<b>hello</b>".to_owned(), None),
            ("a".repeat(5000), None),
        ] {
            std::fs::write(&path, &text).unwrap();
            assert_eq!(commit(Some(&path)).as_deref(), expected, "{text:?}");
        }
        std::fs::write(&path, [0xff; 40]).unwrap();
        assert_eq!(commit(Some(&path)), None, "not text");
    }
}
