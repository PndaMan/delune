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
    /// Its parts number different songs the same, and nothing shows which comes first:
    /// as one album, two songs would share a disc and track.
    Crowded,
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
    /// When it's in several folders, the one every track ends up in: the first.
    #[serde(default)]
    pub into: Option<String>,
    /// Songs held in two folders: the worse copy of each, which goes to the trash.
    #[serde(default)]
    pub extra: Vec<String>,
    /// Maybe one album, maybe two of one name: nothing shows which. Fixed only when
    /// someone picks it, never by Fix all or by itself.
    #[serde(default)]
    pub asks: bool,
    /// One album spelt two ways with nothing to show which is its name (no release id,
    /// no record of which came first): both spellings. Its fix needs one picked (`keep`).
    #[serde(default)]
    pub spellings: Vec<String>,
    /// The spelling someone picked, of `spellings`.
    #[serde(default)]
    pub keep: Option<String>,
    /// With `spellings`, the fix each would make, in their order; `changes` and `into`
    /// stay empty until one is picked, so nothing previews a guess.
    #[serde(default)]
    pub plans: Vec<Plan>,
    /// Blocked as crowded, in two pieces: the fix that puts each piece after the other,
    /// numbered on from its last track. Only someone's press takes one (`after`).
    #[serde(default)]
    pub orders: Vec<Order>,
    /// The piece picked to go after the other, of `orders`.
    #[serde(default)]
    pub after: Option<String>,
}

/// A fix of a crowded album that puts the piece `after` after the piece `first`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub after: String,
    pub first: String,
    /// The name it keeps, where the pieces' names differ: someone picks it.
    #[serde(default)]
    pub keep: Option<String>,
    /// The folder every track ends up in.
    pub into: Option<String>,
    /// Only tracks that change, only tags that change.
    pub changes: Vec<FileChange>,
}

/// What a fix of an album spelt two ways does when it keeps `spelling`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub spelling: String,
    /// The folder every track ends up in.
    pub into: Option<String>,
    /// Only tracks that change, only tags that change.
    pub changes: Vec<FileChange>,
    /// Two names that aren't one misspelt ("Glass Orchard" and "… [24-96]"): the fix
    /// takes the tags of the tracks named `spelling`, wherever they are.
    #[serde(default)]
    pub by_name: bool,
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

/// When delune imported each folder, library-relative: unix seconds, from its own
/// record of imports (the server's download jobs), never a file's modified time, which
/// any later tag write moves.
pub type Imports = BTreeMap<String, u64>;

/// [`Imports`] by absolute folder.
type Known = BTreeMap<PathBuf, u64>;

/// An album spelt two ways, each spelling in folders of its own: the folder they all go
/// into. Whether anything shows which spelling is the album's (so Fix all may join it)
/// is told in [`releases`].
struct Spelt {
    into: PathBuf,
}

/// When `tracks` are one album spelt two ways, each spelling in folders of its own
/// ("1998 - Rumours" and "1998 - Rumors"), the folder they all go into: `into` when
/// given (a fix of an earlier finding); else the one whose tracks name a MusicBrainz
/// release; else the one delune imported first, when it knows for each; else, with
/// nothing to go by (and so only on a press), the one with the most tracks.
fn spelt_apart(tracks: &[(PathBuf, Read)], known: &Known, into: Option<&Path>) -> Option<Spelt> {
    let mut by_folder: BTreeMap<&Path, (BTreeSet<String>, usize)> = BTreeMap::new();
    let mut spellings: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for (path, read) in tracks {
        let (Some(folder), Some(album)) = (path.parent(), first(&read.values, Field::Album)) else { return None };
        let base = crate::merge::base_album_key(album);
        let entry = by_folder.entry(folder).or_default();
        entry.0.insert(base.clone());
        entry.1 += 1;
        spellings.entry(base).or_insert_with(|| (album.to_owned(), 0)).1 += 1;
    }
    if spellings.len() < 2 || by_folder.values().any(|(names, _)| names.len() > 1) {
        return None;
    }
    let names: Vec<&String> = spellings.values().map(|(n, _)| n).collect();
    if !names.iter().enumerate().all(|(i, a)| names[i + 1..].iter().all(|b| crate::typo::misspelt(a, b))) {
        return None;
    }
    // Two release ids: two releases, never one album spelt two ways.
    let ids: BTreeSet<String> =
        tracks.iter().filter_map(|(_, r)| first(&r.values, Field::ReleaseId)).map(str::to_lowercase).collect();
    if ids.len() > 1 {
        return None;
    }
    if let Some(into) = into.filter(|i| by_folder.contains_key(i)) {
        return Some(Spelt { into: into.to_path_buf() });
    }
    let released = |folder: &Path| {
        tracks.iter().any(|(p, r)| p.parent() == Some(folder) && r.values.contains_key(&Field::ReleaseId))
    };
    let count = |names: &BTreeSet<String>| names.iter().next().map_or(0, |b| spellings[b].1);
    let mixed = |names: &BTreeSet<String>| {
        names.iter().next().is_some_and(|b| {
            let n = &spellings[b].0;
            n.chars().any(char::is_lowercase) && n.chars().any(char::is_uppercase)
        })
    };
    let all_known = by_folder.keys().all(|f| known.contains_key(*f));
    by_folder
        .iter()
        .map(|(folder, (names, _))| {
            let when = if all_known { known.get(*folder).copied() } else { None };
            (!released(folder), when, std::cmp::Reverse(count(names)), !mixed(names), *folder)
        })
        .min()
        .map(|(_, _, _, _, folder)| Spelt { into: folder.to_path_buf() })
}

/// The album-level tags a fix gives `tracks`, and for one album spelt two ways which
/// folder's spelling they take (see [`spelt_apart`]). With `keep`, the name someone
/// picked: the tags of the tracks that spell it so.
fn target_of(
    tracks: &[(PathBuf, Read)],
    known: &Known,
    into: Option<&Path>,
    keep: Option<&str>,
) -> (Values, Option<Spelt>) {
    let spelt = if keep.is_some() { None } else { spelt_apart(tracks, known, into) };
    let mut reads: Vec<Read> = tracks
        .iter()
        .filter(|(p, _)| spelt.as_ref().is_none_or(|s| p.parent() == Some(s.into.as_path())))
        .map(|(_, r)| r.clone())
        .collect();
    if let Some(keep) = keep
        && reads.iter().any(|r| first(&r.values, Field::Album) == Some(keep))
    {
        reads.retain(|r| first(&r.values, Field::Album) == Some(keep));
    } else if spelt.is_none()
        && let Some(bare) = bare_name(tracks)
    {
        reads.retain(|r| first(&r.values, Field::Album).map(str::trim) == Some(bare.as_str()));
    }
    let mut target = album_tags::reference(&reads);
    // A release id is never dropped: a target without one takes the one the others name.
    // Tracks from other folders joining: a release id one of them names isn't lost.
    // (Within one folder, an id only one track names is a stray, and goes.)
    let several = tracks.iter().filter_map(|(p, _)| p.parent()).collect::<BTreeSet<_>>().len() > 1;
    if spelt.is_some() || several {
        album_tags::keep_release(&mut target, tracks.iter().map(|(_, r)| r));
    }
    name_discs(&mut target, tracks);
    (target, spelt)
}

/// Whether something shows which of an album's two spellings is its name: a release id
/// one side names, or delune's record of when it imported every folder.
fn decided(tracks: &[(PathBuf, Read)], known: &Known) -> bool {
    tracks.iter().any(|(_, r)| r.values.contains_key(&Field::ReleaseId))
        || tracks.iter().filter_map(|(p, _)| p.parent()).all(|f| known.contains_key(f))
}

/// The title of an album spelt two ways before a name is picked: both, the one more of
/// its tracks have first (on a tie, in order), as "Rumours / Rumors".
fn both_names(tracks: &[(PathBuf, Read)], spellings: &[String]) -> String {
    let count = |name: &String| tracks.iter().filter(|(_, r)| first(&r.values, Field::Album) == Some(name)).count();
    let mut names: Vec<&String> = spellings.iter().collect();
    names.sort_by_key(|n| std::cmp::Reverse(count(n)));
    names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(" / ")
}

/// For one album spelt two ways with nothing to show which is its name, each spelling's
/// own fix, the spellings in order.
fn plans(root: &Path, tracks: &[(PathBuf, Read)], known: &Known) -> Vec<Plan> {
    let spellings: BTreeSet<&str> = tracks.iter().filter_map(|(_, r)| first(&r.values, Field::Album)).collect();
    spellings
        .into_iter()
        .filter_map(|spelling| {
            let folder = tracks.iter().find(|(_, r)| first(&r.values, Field::Album) == Some(spelling))?.0.parent()?;
            let planned = find_split(root, tracks, known, Some(folder), None, None)?;
            Some(Plan { spelling: spelling.to_owned(), into: planned.into, changes: planned.changes, by_name: false })
        })
        .collect()
}

/// Work out one finding for these tracks, or `None` when they make one album.
#[allow(clippy::too_many_lines, reason = "one pass that decides every field of a finding")]
fn find_split(
    root: &Path,
    tracks: &[(PathBuf, Read)],
    known: &Known,
    into: Option<&Path>,
    after: Option<&str>,
    keep: Option<&str>,
) -> Option<Finding> {
    let into_dir = into;
    let keys: BTreeSet<String> = tracks.iter().map(|(_, r)| album_tags::navidrome_key(r)).collect();
    let several = tracks.iter().filter_map(|(p, _)| p.parent()).collect::<BTreeSet<_>>().len() > 1;
    // One album in Navidrome: an album held twice is Duplicates' to sort.
    if keys.len() < 2 {
        return None;
    }
    // In several folders, a song held in two would be one album with that song twice.
    let extras = if several { extra_copies(tracks) } else { Vec::new() };
    let (target, spelt) = target_of(tracks, known, into, keep);
    let target = album_tags::normalise(target);
    let discs = discs_of(tracks);
    let numbered = numbered_on(tracks, &discs, &extras, after);
    // Nothing shows which spelling is the album's, or its pieces name it two ways (not
    // one misspelt): whoever fixes it picks which name it keeps.
    let offered_names = if keep.is_none() && spelt.is_none() { names_in_order(tracks, known) } else { Vec::new() };
    let plans = match &spelt {
        Some(_) if into.is_none() && !decided(tracks, known) => plans(root, tracks, known),
        None if offered_names.len() > 1 && after.is_none() && numbered.is_some() => {
            plans_by_name(root, tracks, known, into, &offered_names)
        }
        _ => Vec::new(),
    };
    let mut differs = BTreeSet::new();
    let mut changes = Vec::new();
    let renumber = numbered.clone().unwrap_or_else(|| vec![None; tracks.len()]);
    for (((path, read), disc), on) in
        tracks.iter().zip(&discs).zip(&renumber).filter(|(((p, _), _), _)| !extras.contains(p))
    {
        let differing = track_changes(read, &target, *disc, *on);
        differs.extend(differing.iter().map(|c| c.field));
        if !differing.is_empty() {
            changes.push(FileChange { file: relative(root, path), changes: differing });
        }
    }
    let names: BTreeSet<String> =
        tracks.iter().filter_map(|(_, r)| first(&r.values, Field::Album)).map(crate::merge::base_album_key).collect();
    // Two copies of a song in one folder are Duplicates' to sort; in two folders, the
    // fix keeps the better one.
    let mut places = BTreeSet::new();
    let copies = tracks.iter().any(|(p, r)| {
        let (Some(track), Some(title)) = (r.track, r.title.as_deref()) else { return false };
        !places.insert((p.parent().map(Path::to_path_buf), crate::merge::disc_of(r), track, title_key(title)))
            && !title_key(title).is_empty()
    });
    let blocked = if names.len() > 1 && spelt.is_none() {
        Some(Blocked::OtherAlbum)
    } else if copies {
        Some(Blocked::Copies)
    } else if changes.len() > MAX_FILES {
        Some(Blocked::TooBig)
    } else if numbered.is_none() {
        Some(Blocked::Crowded)
    } else if changes.is_empty() && keys.len() > 1 {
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
    // Spelt two ways: into the folder whose spelling it takes.
    if let Some(spelt) = &spelt {
        let into = relative(root, &spelt.into);
        folders.sort_by_key(|(f, _)| *f != into);
    }
    let folders: Vec<String> = folders.into_iter().map(|(f, _)| f).collect();
    let paths: Vec<PathBuf> = tracks.iter().map(|(p, _)| p.clone()).collect();
    let mut sorted = folders.clone();
    sorted.sort();
    let into = (folders.len() > 1).then(|| folders[0].clone());
    let pieces = keys.len();
    let extra: Vec<String> = extras.iter().map(|p| relative(root, p)).collect();
    let asks = (several && releases(tracks, false, known).len() > 1) || plans.iter().any(|p| p.by_name);
    let spellings: Vec<String> = plans.iter().map(|p| p.spelling.clone()).collect();
    // None shown before a name is picked, and its title names both (see [`both_names`]).
    let (album, changes, into) = if spellings.is_empty() {
        (first(&target, Field::Album).unwrap_or_default().to_owned(), changes, into)
    } else {
        (both_names(tracks, &spellings), Vec::new(), None)
    };
    Some(Finding {
        id: fingerprint(&paths),
        key: format!("split:{}", sorted.join("\u{1f}")),
        artist: first(&target, Field::AlbumArtist)
            .map(str::to_owned)
            .or_else(|| tracks.iter().find_map(|(_, r)| r.artist.clone()))
            .unwrap_or_default(),
        album,
        folders,
        files: tracks.iter().map(|(p, _)| relative(root, p)).collect(),
        pieces,
        differs: differs.into_iter().collect(),
        blocked,
        changes,
        into,
        extra,
        asks,
        spellings,
        keep: None,
        orders: if blocked == Some(Blocked::Crowded) && after.is_none() && plans.is_empty() {
            orders(root, tracks, known, into_dir, &extras, &offered_names)
        } else {
            Vec::new()
        },
        plans,
        after: None,
    })
}

/// For an album whose pieces name it differently, the fix keeping each of `names`.
fn plans_by_name(
    root: &Path,
    tracks: &[(PathBuf, Read)],
    known: &Known,
    into: Option<&Path>,
    names: &[String],
) -> Vec<Plan> {
    names
        .iter()
        .filter_map(|name| {
            let planned = find_split(root, tracks, known, into, None, Some(name))?;
            planned.blocked.is_none().then(|| Plan {
                spelling: name.clone(),
                into: planned.into,
                changes: planned.changes,
                by_name: true,
            })
        })
        .collect()
}

/// For a crowded album in two pieces, the fix that puts each after the other.
fn orders(
    root: &Path,
    tracks: &[(PathBuf, Read)],
    known: &Known,
    into: Option<&Path>,
    extras: &[PathBuf],
    names: &[String],
) -> Vec<Order> {
    let Some(pieces) = two_pieces(tracks, extras) else { return Vec::new() };
    // Each name it may keep, the first the one to offer first; none when they agree.
    let keeps: Vec<Option<&str>> =
        if names.is_empty() { vec![None] } else { names.iter().map(|n| Some(n.as_str())).collect() };
    keeps
        .into_iter()
        .flat_map(|keep| [(1, 0), (0, 1)].into_iter().map(move |order| (keep, order)))
        .filter_map(|(keep, (a, b))| {
            let (after, first) = (&pieces[a].0, &pieces[b].0);
            let planned = find_split(root, tracks, known, into, Some(after), keep)?;
            planned.blocked.is_none().then(|| Order {
                after: after.clone(),
                first: first.clone(),
                keep: keep.map(str::to_owned),
                into: planned.into,
                changes: planned.changes,
            })
        })
        .collect()
}

/// When `tracks` name the album two ways, one exactly the other with a format or disc
/// note ("Glass Orchard" and "Glass Orchard [FLAC]"): the name without, which the album
/// takes with no one asked.
fn bare_name(tracks: &[(PathBuf, Read)]) -> Option<String> {
    let names: BTreeSet<&str> =
        tracks.iter().filter_map(|(_, r)| first(&r.values, Field::Album)).map(str::trim).collect();
    let bare: BTreeSet<String> =
        names.iter().map(|n| crate::merge::album_name(&crate::merge::album_disc(n).0).to_owned()).collect();
    match bare.into_iter().collect::<Vec<_>>().as_slice() {
        [one] if names.len() > 1 && names.contains(one.as_str()) => Some(one.clone()),
        _ => None,
    }
}

/// The album names `tracks` are tagged with, when its pieces, in one folder or several,
/// name the album differently by more than a format or disc note (see [`bare_name`];
/// misspelt is [`spelt_apart`]'s), the one to offer first first: the name of the piece delune imported first, else one with no
/// note after it ("[24-96]", "(2011 Remaster)", "(Deluxe Edition)"), else the shorter.
/// Never the bigger piece's for being bigger.
fn names_in_order(tracks: &[(PathBuf, Read)], known: &Known) -> Vec<String> {
    let names: BTreeSet<&str> = tracks.iter().filter_map(|(_, r)| first(&r.values, Field::Album)).collect();
    // Discs of one album, named for them, are one name: the fix drops the disc.
    let discless: BTreeSet<String> = names
        .iter()
        .map(|n| match crate::merge::album_disc(n) {
            (name, Some(_)) => name,
            _ => (*n).to_owned(),
        })
        .collect();
    // One album's names, not two albums': the same once notes are dropped.
    let bases: BTreeSet<String> = names.iter().map(|n| crate::merge::base_album_key(n)).collect();
    if names.len() < 2 || bases.len() > 1 || discless.len() < 2 || bare_name(tracks).is_some() {
        return Vec::new();
    }
    let all_known = tracks.iter().filter_map(|(p, _)| p.parent()).all(|f| known.contains_key(f));
    let when = |name: &str| {
        tracks
            .iter()
            .filter(|(_, r)| first(&r.values, Field::Album) == Some(name))
            .filter_map(|(p, _)| known.get(p.parent()?).copied())
            .min()
            .filter(|_| all_known)
            .unwrap_or(0)
    };
    let noted = |name: &str| {
        let name = name.trim();
        crate::merge::album_name(name) != name
            || crate::merge::album_disc(name).1.is_some()
            || name.ends_with(')')
            || name.ends_with(']')
    };
    let mut names: Vec<&str> = names.into_iter().collect();
    names.sort_by_key(|n| (when(n), noted(n), n.len(), *n));
    names.into_iter().map(str::to_owned).collect()
}

/// Where `tracks` are discs in folders of their own, named for them ("Glass Orchard CD1"
/// and "… CD2", see [`discs_of`]): `target` names the album without the disc, and as many
/// discs as they make.
fn name_discs(target: &mut Values, tracks: &[(PathBuf, Read)]) {
    let discs = discs_of(tracks);
    let Some(most) = discs.iter().flatten().max().copied() else { return };
    if let Some(album) = target.get(&Field::Album).and_then(|v| v.first()).cloned() {
        target.insert(Field::Album, vec![crate::merge::album_disc(&album).0]);
    }
    if most > 1 {
        target.insert(Field::DiscTotal, vec![most.to_string()]);
    }
}

/// Each track's place once `tracks` are one album with `discs` set (the worse copies,
/// `extras`, aside): its disc and number.
fn places_of<'a>(
    tracks: &'a [(PathBuf, Read)],
    discs: &'a [Option<u32>],
    extras: &'a [PathBuf],
) -> impl Iterator<Item = (usize, u32, u32)> + 'a {
    tracks.iter().zip(discs).enumerate().filter(|(_, ((p, _), _))| !extras.contains(p)).filter_map(
        |(i, ((_, read), disc))| Some((i, disc.unwrap_or_else(|| read.disc.unwrap_or(1).max(1)), read.track?)),
    )
}

/// The piece of an album a track is in: its folder, and the album Navidrome shows it in.
type PieceKey<'a> = (Option<&'a Path>, String);

fn piece_of((path, read): &(PathBuf, Read)) -> PieceKey<'_> {
    (path.parent(), album_tags::navidrome_key(read))
}

/// Whether two different songs of two pieces would share a place.
fn crowded(tracks: &[(PathBuf, Read)], discs: &[Option<u32>], extras: &[PathBuf], on: &[Option<(u32, u32)>]) -> bool {
    let mut places: BTreeMap<(u32, u32), (PieceKey, String)> = BTreeMap::new();
    places_of(tracks, discs, extras).any(|(i, disc, track)| {
        let track = on.get(i).copied().flatten().map_or(track, |(n, _)| n);
        let song = crate::merge::song_key(tracks[i].1.title.as_deref(), &tracks[i].0);
        let here = (piece_of(&tracks[i]), song);
        match places.insert((disc, track), here.clone()) {
            Some(other) => other.1 != here.1 && other.0 != here.0,
            None => false,
        }
    })
}

/// The two pieces of `tracks` (the worse copies aside), each with its name as a person
/// knows it: its album, or where both have one album name, its folder. `None` for more
/// or fewer than two, or two that share a song.
fn two_pieces(tracks: &[(PathBuf, Read)], extras: &[PathBuf]) -> Option<[(String, Vec<usize>); 2]> {
    let mut pieces: BTreeMap<PieceKey, Vec<usize>> = BTreeMap::new();
    for i in (0..tracks.len()).filter(|&i| !extras.contains(&tracks[i].0)) {
        pieces.entry(piece_of(&tracks[i])).or_default().push(i);
    }
    let [a, b]: [Vec<usize>; 2] = pieces.into_values().collect::<Vec<_>>().try_into().ok()?;
    let songs = |part: &[usize]| -> BTreeSet<String> {
        part.iter().map(|&i| crate::merge::song_key(tracks[i].1.title.as_deref(), &tracks[i].0)).collect()
    };
    if !songs(&a).is_disjoint(&songs(&b)) {
        return None;
    }
    let album = |part: &[usize]| first(&tracks[part[0]].1.values, Field::Album).unwrap_or_default().to_owned();
    let folder = |part: &[usize]| {
        let dir = tracks[part[0]].0.parent();
        dir.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let (name_a, name_b) = if album(&a) == album(&b) { (folder(&a), folder(&b)) } else { (album(&a), album(&b)) };
    (name_a != name_b).then_some([(name_a, a), (name_b, b)])
}

/// How the tracks of `tracks` are numbered as one album: as they are (no track renumbered)
/// when no two songs of two pieces would share a disc and track; else, for two pieces where
/// one carries on the other's tracklist, that one's tracks numbered on, with the album's
/// track total. `None` when nothing shows the order.
///
/// One carries on the other when someone said so (`after` names it), or when each piece's
/// numbers run 1, 2, 3… and the first's track total is both together while the other's is
/// its own or none: "1–6 of 12" and "1–6 of 6".
fn numbered_on(
    tracks: &[(PathBuf, Read)],
    discs: &[Option<u32>],
    extras: &[PathBuf],
    after: Option<&str>,
) -> Option<Vec<Option<(u32, u32)>>> {
    let unchanged = vec![None; tracks.len()];
    if !crowded(tracks, discs, extras, &unchanged) {
        return after.is_none().then_some(unchanged);
    }
    let [(name_a, a), (name_b, b)] = two_pieces(tracks, extras)?;
    let disc_of = |i: usize| discs[i].unwrap_or_else(|| tracks[i].1.disc.unwrap_or(1).max(1));
    let numbers = |part: &[usize]| -> Option<Vec<u32>> {
        let one_disc = part.iter().map(|&i| disc_of(i)).collect::<BTreeSet<_>>().len() == 1;
        let mut numbers: Vec<u32> = part.iter().map(|&i| tracks[i].1.track).collect::<Option<_>>()?;
        numbers.sort_unstable();
        one_disc.then_some(numbers)
    };
    let (numbers_a, numbers_b) = (numbers(&a)?, numbers(&b)?);
    let runs = |n: &[u32]| n.iter().zip(1..).all(|(n, want)| *n == want);
    let (first_part, first_numbers, rest) = match after {
        Some(name) if name == name_b => (&a, &numbers_a, &b),
        Some(name) if name == name_a => (&b, &numbers_b, &a),
        Some(_) => return None,
        None => {
            let whole = u32::try_from(a.len() + b.len()).ok()?;
            // Certain only when every track of both says the one order: each of the first
            // "of" both together, each of the other "of" its own count, or none of it any.
            let all = |part: &[usize], total: Option<u32>| part.iter().all(|&i| tracks[i].1.track_total == total);
            let first = |x: &[usize], y: &[usize]| {
                let own = u32::try_from(y.len()).ok();
                all(x, Some(whole)) && (all(y, own) || all(y, None))
            };
            if !runs(&numbers_a) || !runs(&numbers_b) {
                return None;
            }
            match (first(&a, &b), first(&b, &a)) {
                (true, false) => (&a, &numbers_a, &b),
                (false, true) => (&b, &numbers_b, &a),
                _ => return None,
            }
        }
    };
    // On from the first's last track, one after another in the rest's own order; every
    // track of the album "of" its new count.
    let last = *first_numbers.last()?;
    let whole = last + u32::try_from(rest.len()).ok()?;
    let mut order: Vec<usize> = rest.clone();
    order.sort_by_key(|&i| (tracks[i].1.track, tracks[i].0.clone()));
    let mut on = unchanged;
    for &i in first_part {
        on[i] = tracks[i].1.track.map(|n| (n, whole));
    }
    for (i, n) in order.into_iter().zip(last + 1..) {
        on[i] = Some((n, whole));
    }
    (!crowded(tracks, discs, extras, &on)).then_some(on)
}

/// What changes in a track's tags to take `target`, `disc` and its number `on` (with
/// its new track total).
fn track_changes(read: &Read, target: &Values, disc: Option<u32>, on: Option<(u32, u32)>) -> Vec<TagChange> {
    let now = album_tags::for_tag(&read.values, read.tag_type);
    let wanted = album_tags::for_tag(target, read.tag_type);
    let mut differing: Vec<TagChange> = Field::ALL
        .iter()
        .filter(|f| now.get(f) != wanted.get(f))
        .map(|f| TagChange {
            field: *f,
            from: now.get(f).cloned().unwrap_or_default(),
            to: wanted.get(f).cloned().unwrap_or_default(),
        })
        .collect();
    differing.extend(disc_change(read, disc));
    differing.extend(on.iter().flat_map(|&(track, total)| number_changes(read, track, total)));
    differing
}

/// Each track's disc and number once `tracks` are one album; `None` when two songs would
/// share one.
fn places_at(
    tracks: &[(PathBuf, Read)],
    extras: &[PathBuf],
    after: Option<&str>,
) -> Option<BTreeMap<PathBuf, album_tags::Place>> {
    let discs = discs_of(tracks);
    let numbered = numbered_on(tracks, &discs, extras, after)?;
    Some(
        tracks
            .iter()
            .zip(discs.iter().zip(&numbered))
            .map(|((p, _), (disc, on))| {
                let place =
                    album_tags::Place { disc: *disc, track: on.map(|(n, _)| n), track_total: on.map(|(_, t)| t) };
                (p.clone(), place)
            })
            .collect(),
    )
}

/// A track's number and total, changed to `track` of `total` where those are others.
fn number_changes(read: &Read, track: u32, total: u32) -> Vec<TagChange> {
    let change = |field, now: Option<u32>, to: u32| {
        (now != Some(to)).then(|| TagChange {
            field,
            from: now.map(|n| n.to_string()).into_iter().collect(),
            to: vec![to.to_string()],
        })
    };
    change(Field::Track, read.track, track)
        .into_iter()
        .chain(change(Field::TrackTotal, read.track_total, total))
        .collect()
}

/// A track's disc, changed to `disc` when that's another.
fn disc_change(read: &Read, disc: Option<u32>) -> Option<TagChange> {
    let disc = disc.filter(|d| read.disc != Some(*d))?;
    Some(TagChange {
        field: Field::Disc,
        from: read.disc.map(|d| d.to_string()).into_iter().collect(),
        to: vec![disc.to_string()],
    })
}

/// The disc each track of `tracks` is set to, for an album whose discs are in folders of
/// their own and named for them: its disc tag, or the disc its album's name says where no
/// tag in its folder says more than disc 1. `None` for every track when they're one folder,
/// no name says a disc, or two songs would take one place.
fn discs_of(tracks: &[(PathBuf, Read)]) -> Vec<Option<u32>> {
    let none = vec![None; tracks.len()];
    let folders: BTreeSet<Option<&Path>> = tracks.iter().map(|(p, _)| p.parent()).collect();
    if folders.len() < 2 || !tracks.iter().any(|(_, r)| crate::merge::named_disc(r).is_some()) {
        return none;
    }
    let tagged_past_one: BTreeSet<Option<&Path>> =
        tracks.iter().filter(|(_, r)| r.disc.is_some_and(|d| d > 1)).map(|(p, _)| p.parent()).collect();
    let discs: Vec<u32> = tracks
        .iter()
        .map(|(p, r)| {
            let tagged = r.disc.unwrap_or(1).max(1);
            if tagged_past_one.contains(&p.parent()) {
                tagged
            } else {
                crate::merge::named_disc(r).filter(|n| *n > 1).unwrap_or(tagged)
            }
        })
        .collect();
    // The same song twice is a copy, which the fix sorts; two songs at one place aren't.
    let mut places: BTreeMap<(u32, u32), String> = BTreeMap::new();
    for ((path, read), disc) in tracks.iter().zip(&discs) {
        let Some(track) = read.track else { continue };
        let song = crate::merge::song_key(read.title.as_deref(), path);
        if places.insert((*disc, track), song.clone()).is_some_and(|other| other != song) {
            return none;
        }
    }
    discs.into_iter().map(Some).collect()
}

/// A song's place in an album, for telling two copies of it: its disc and its title.
fn song_of((path, read): &(PathBuf, Read)) -> String {
    let song = crate::merge::song_key(read.title.as_deref(), path);
    if song.is_empty() { String::new() } else { format!("{}:{song}", crate::merge::disc_of(read)) }
}

/// Of songs held in more than one folder, every copy but the best.
fn extra_copies(tracks: &[(PathBuf, Read)]) -> Vec<PathBuf> {
    let mut by_song: BTreeMap<String, Vec<&PathBuf>> = BTreeMap::new();
    for track in tracks {
        let song = song_of(track);
        if !song.is_empty() {
            by_song.entry(song).or_default().push(&track.0);
        }
    }
    let mut out = Vec::new();
    for copies in by_song.values() {
        let folders: BTreeSet<Option<&Path>> = copies.iter().map(|p| p.parent()).collect();
        if copies.len() < 2 || folders.len() < 2 {
            continue;
        }
        let best = copies
            .iter()
            .max_by(|a, b| crate::health::rank(a).cmp(&crate::health::rank(b)).then_with(|| b.cmp(a)))
            .copied();
        out.extend(copies.iter().filter(|p| Some(**p) != best).map(|p| (*p).clone()));
    }
    out.sort();
    out
}

/// Whether two pieces name one album spelt two ways: the same album artist, the same
/// year (or one names none), and names [`crate::typo::misspelt`] apart, guards and all
/// ("Vol. 1"/"Vol. 2" never are).
fn typo_apart(a: &Piece, b: &Piece) -> Option<Years> {
    let years = if a.songs.years == b.songs.years {
        Years::Same
    } else if a.songs.years.is_empty() || b.songs.years.is_empty() {
        Years::OneUnsaid
    } else {
        return None;
    };
    // Each names a release, and not the same one: two releases.
    if !a.songs.releases.is_empty() && !b.songs.releases.is_empty() && a.songs.releases.is_disjoint(&b.songs.releases) {
        return None;
    }
    (a.base != b.base
        && !a.name.is_empty()
        && !b.name.is_empty()
        && a.album_artists == b.album_artists
        && a.same_artist(b)
        && crate::typo::misspelt(&a.name, &b.name))
    .then_some(years)
}

/// How two pieces spelt two ways agree on their year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Years {
    Same,
    /// One names no year at all: maybe one album, never sure.
    OneUnsaid,
}

/// For two pieces spelt two ways: sure they're one album when their songs show it (a few
/// songs in common, each with its own) or their numbers fill one tracklist, the one its
/// track total names or, with delune's record of both (`recorded`), 1 to the last with no
/// gap and no place twice; maybe, when nothing shows they aren't.
fn typo_fill(a: &Piece, b: &Piece, recorded: bool) -> crate::merge::Fill {
    use crate::merge::Fill;
    match a.songs.fills_in(&b.songs) {
        Fill::No => Fill::No,
        Fill::Yes
            if !a.songs.titles.is_disjoint(&b.songs.titles)
                || a.songs.one_tracklist(&b.songs)
                || (recorded && a.songs.numbered_through(&b.songs)) =>
        {
            Fill::Yes
        }
        _ => Fill::Unsure,
    }
}

/// What every piece joined to `root` so far holds.
fn side(root: usize, pieces: &[(usize, Piece)], groups: &mut Groups) -> Piece {
    pieces.iter().filter(|(r, _)| groups.find(*r) == root).fold(Piece::default(), |all, (_, p)| all.with(p))
}

/// Join pieces in folders of their own that spell one album two ways ("Rumours" and
/// "Rumors"): surely when their songs or numbers show it and something shows which
/// spelling is the album's, else (with `unsure`) as maybe.
fn join_spelt(pieces: &[(usize, Piece)], groups: &mut Groups, passes: &[bool], known: &Known) {
    // Only pieces of one album artist and year are compared, so a big library stays quick.
    let mut by_artist: BTreeMap<&BTreeSet<String>, Vec<usize>> = BTreeMap::new();
    for (n, (_, piece)) in pieces.iter().enumerate() {
        if !piece.name.is_empty() {
            by_artist.entry(&piece.album_artists).or_default().push(n);
        }
    }
    let candidates: Vec<(usize, usize)> = by_artist
        .values()
        .flat_map(|members| {
            members.iter().enumerate().flat_map(move |(x, &a)| members[x + 1..].iter().map(move |&b| (a, b)))
        })
        .filter(|&(a, b)| typo_apart(&pieces[a].1, &pieces[b].1).is_some())
        .collect();
    for &unsure in passes {
        for &(a, b) in &candidates {
            {
                let (ra, rb) = (groups.find(pieces[a].0), groups.find(pieces[b].0));
                if ra == rb {
                    continue;
                }
                let (pa, pb) = (side(ra, pieces, groups), side(rb, pieces, groups));
                if pa.stray || pb.stray {
                    continue;
                }
                let Some(years) = typo_apart(&pa, &pb) else { continue };
                // Sure only when something shows which spelling is the album's: a
                // release id on one side, or delune's record of which came first.
                let recorded = pa.folders.iter().chain(&pb.folders).all(|f| known.contains_key(f));
                let decided = pa.songs.releases.is_empty() != pb.songs.releases.is_empty() || recorded;
                match typo_fill(&pa, &pb, recorded) {
                    crate::merge::Fill::Yes if years == Years::Same && decided => groups.join(ra, rb),
                    crate::merge::Fill::Yes | crate::merge::Fill::Unsure if unsure => groups.join(ra, rb),
                    _ => {}
                }
            }
        }
    }
}

/// Group tracks into releases: those in one folder, and those naming one edition. With
/// `unsure`, also pieces that may be one album or two (see [`crate::merge::Fill::Unsure`]),
/// once every sure join is made.
fn releases(tracks: &[(PathBuf, Read)], unsure: bool, known: &Known) -> Vec<Vec<usize>> {
    let mut groups = Groups((0..tracks.len()).collect());
    let mut by_folder: BTreeMap<&Path, usize> = BTreeMap::new();
    let mut by_name: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    let strays = lone_strays(tracks);
    for (i, (path, read)) in tracks.iter().enumerate() {
        // A lone track of another album isn't a piece of the folder's: it's a stray, the library check's to sort.
        if let Some(folder) = path.parent().filter(|_| !strays.contains(&i)) {
            match by_folder.get(folder) {
                Some(&j) => groups.join(j, i),
                None => {
                    by_folder.insert(folder, i);
                }
            }
        }
        if let Some(album) = first(&read.values, Field::Album) {
            let album = crate::merge::album_disc(album).0;
            by_name.entry((artist_key(&artist_of(read)), title_key(&album))).or_default().push(i);
        }
    }
    // Across folders, only the same edition: two editions of one album stay two. One
    // that doesn't say its year or release, where the other does, is only the same as
    // far as it says: whether it fills the other in is told below.
    let says = |e: &Edition| (e.year.is_some(), e.release_id.is_some());
    for members in by_name.values() {
        let editions: Vec<Option<Edition>> =
            members.iter().map(|&i| Edition::of(&tracks[i].1.values, tracks[i].1.artist.as_deref())).collect();
        for (a, ea) in members.iter().zip(&editions) {
            for (b, eb) in members.iter().zip(&editions) {
                if a < b
                    && let (Some(ea), Some(eb)) = (ea, eb)
                    && ea.same(eb)
                    && says(ea) == says(eb)
                {
                    groups.join(*a, *b);
                }
            }
        }
    }
    // Pieces of one album that name other editions (or the same album a little
    // differently: "(Deluxe Edition)", "The" in the artist, a guest in the artist) still
    // make one release when they fill each other in: songs added later from another
    // copy. Two whole editions share their songs, so they stay two (see
    // [`crate::merge::fills_in`]).
    let mut roots: Vec<usize> =
        (0..tracks.len()).map(|i| groups.find(i)).collect::<BTreeSet<_>>().into_iter().collect();
    roots.sort_unstable();
    let mut pieces: Vec<(usize, Piece)> = roots
        .iter()
        .map(|&r| {
            let members: Vec<usize> = (0..tracks.len()).filter(|&j| groups.find(j) == r).collect();
            let mut piece = Piece::of(tracks, members.iter().copied());
            piece.stray = members.iter().any(|j| strays.contains(j));
            (r, piece)
        })
        .collect();
    let mut by_base: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (n, (_, piece)) in pieces.iter().enumerate() {
        if !piece.base.is_empty() {
            by_base.entry(piece.base.clone()).or_default().push(n);
        }
    }
    let passes: &[bool] = if unsure { &[false, true] } else { &[false] };
    for &unsure in passes {
        for members in by_base.values() {
            for (x, &a) in members.iter().enumerate() {
                for &b in &members[x + 1..] {
                    let (ra, rb) = (groups.find(pieces[a].0), groups.find(pieces[b].0));
                    if ra == rb {
                        continue;
                    }
                    // Compare what each side holds now, joins so far included.
                    let (pa, pb) = (side(ra, &pieces, &mut groups), side(rb, &pieces, &mut groups));
                    if pa.same_artist(&pb) && pa.fills_in(&pb, unsure) {
                        groups.join(ra, rb);
                    }
                }
            }
        }
    }
    join_spelt(&pieces, &mut groups, passes, known);
    pieces.clear();
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..tracks.len() {
        out.entry(groups.find(i)).or_default().push(i);
    }
    out.into_values().collect()
}

/// Tracks that are alone in their folder in naming an album, where the folder's other tracks name another one, more
/// than once: a track of another album that strayed in, not a piece of the folder's.
fn lone_strays(tracks: &[(PathBuf, Read)]) -> BTreeSet<usize> {
    let mut by_folder: BTreeMap<&Path, BTreeMap<String, Vec<usize>>> = BTreeMap::new();
    for (i, (path, read)) in tracks.iter().enumerate() {
        if let (Some(folder), Some(album)) = (path.parent(), first(&read.values, Field::Album)) {
            by_folder.entry(folder).or_default().entry(crate::merge::base_album_key(album)).or_default().push(i);
        }
    }
    let mut out = BTreeSet::new();
    for names in by_folder.values() {
        let most = names.values().map(Vec::len).max().unwrap_or(0);
        if names.len() > 1 && most > 1 {
            out.extend(names.values().filter(|members| members.len() == 1).flatten());
        }
    }
    out
}

/// What a piece of an album holds: its songs, who it's by, and its name.
#[derive(Debug, Clone, Default)]
struct Piece {
    songs: crate::merge::Songs,
    /// Album artists, and track artists without their guests.
    artists: BTreeSet<String>,
    /// Track artists without their guests, for telling a compilation.
    track_artists: BTreeSet<String>,
    /// Its album named as a compilation's.
    various: bool,
    /// The album's name without edition notes.
    base: String,
    /// The album's name as most of its tracks write it.
    name: String,
    /// Album artists alone, without their guests.
    album_artists: BTreeSet<String>,
    /// The folders its tracks are in.
    folders: BTreeSet<PathBuf>,
    /// It holds a track alone in its folder in naming its album: the library check
    /// moves that first, so a misspelling isn't joined across it.
    stray: bool,
}

impl Piece {
    fn of(tracks: &[(PathBuf, Read)], members: impl Iterator<Item = usize>) -> Self {
        let mut piece = Self::default();
        let mut bases: BTreeMap<String, usize> = BTreeMap::new();
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for i in members {
            let (path, read) = &tracks[i];
            piece.songs.add(path, read);
            piece.folders.extend(path.parent().map(Path::to_path_buf));
            if let Some(album_artist) = first(&read.values, Field::AlbumArtist) {
                piece.various |= crate::merge::is_various(album_artist);
                piece.artists.insert(artist_key(crate::merge::main_artist(album_artist)));
                piece.album_artists.insert(artist_key(crate::merge::main_artist(album_artist)));
            }
            if let Some(artist) = &read.artist {
                let key = artist_key(crate::merge::main_artist(artist));
                piece.artists.insert(key.clone());
                piece.track_artists.insert(key);
            }
            if let Some(album) = first(&read.values, Field::Album) {
                *bases.entry(crate::merge::base_album_key(album)).or_default() += 1;
                *names.entry(album.to_owned()).or_default() += 1;
            }
        }
        piece.name = names.into_iter().max_by_key(|(_, n)| *n).map(|(b, _)| b).unwrap_or_default();
        piece.songs.titles.remove("");
        piece.artists.remove("");
        piece.base = bases.into_iter().max_by_key(|(_, n)| *n).map(|(b, _)| b).unwrap_or_default();
        piece
    }

    fn compilation(&self) -> bool {
        self.various || self.track_artists.len() >= 3
    }

    /// Whether the two are by the same artist, or both look like one compilation.
    fn same_artist(&self, other: &Self) -> bool {
        !self.artists.is_disjoint(&other.artists) || (self.compilation() && other.compilation())
    }

    fn fills_in(&self, other: &Self, unsure: bool) -> bool {
        match self.songs.fills_in(&other.songs) {
            crate::merge::Fill::Yes => true,
            crate::merge::Fill::Unsure => unsure,
            crate::merge::Fill::No => false,
        }
    }

    fn with(mut self, other: &Self) -> Self {
        self.songs = self.songs.with(&other.songs);
        self.artists.extend(other.artists.iter().cloned());
        self.track_artists.extend(other.track_artists.iter().cloned());
        self.various |= other.various;
        if self.base.is_empty() {
            self.base.clone_from(&other.base);
        }
        if self.name.is_empty() {
            self.name.clone_from(&other.name);
        }
        self.album_artists.extend(other.album_artists.iter().cloned());
        self.folders.extend(other.folders.iter().cloned());
        self.stray |= other.stray;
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
    scan_known(root, &Imports::new(), progress)
}

/// [`scan_with`], knowing when delune imported which folders (see [`Imports`]).
#[must_use]
pub fn scan_known(root: &Path, imports: &Imports, progress: &(dyn Fn(usize, usize) + Sync)) -> Scan {
    let known: Known =
        imports.iter().filter(|(f, _)| crate::trash::is_safe(f)).map(|(f, when)| (root.join(f), *when)).collect();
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
    for members in releases(&tracks, true, &known) {
        let group: Vec<(PathBuf, Read)> = members.iter().map(|&i| tracks[i].clone()).collect();
        if let Some(found) = find_split(root, &group, &known, None, None, None) {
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
    let strays = lone_strays(&tracks);
    let tracks: Vec<(PathBuf, Read)> =
        tracks.into_iter().enumerate().filter(|(i, _)| !strays.contains(i)).map(|(_, t)| t).collect();
    // A finding whose name is still to be picked stays one: nothing about it is settled.
    let into = finding
        .into
        .as_ref()
        .filter(|f| finding.spellings.is_empty() && crate::trash::is_safe(f))
        .map(|f| root.join(f));
    find_split(root, &tracks, &Known::new(), into.as_deref(), None, None)
}

/// What [`apply`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub retagged: usize,
    /// Tracks moved into the album's one folder.
    #[serde(default)]
    pub moved: usize,
    /// Worse copies of songs held twice, now in the trash.
    #[serde(default)]
    pub trashed: usize,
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
    #[error("Pick which name it keeps.")]
    Choose,
    #[error("{0}")]
    Failed(String),
}

/// Apply `finding`'s fix exactly as its dry run says: the album-level tags that differ,
/// on the tracks that differ; for an album in several folders, its tracks into the first
/// folder, the worse copy of a song held twice to the trash. Old tags, and anything
/// moved, are kept in a trash batch first.
///
/// # Errors
///
/// [`ApplyError::Changed`] when any of its tracks changed since the scan,
/// [`ApplyError::Blocked`] for a finding with a reason it can't be fixed, or
/// [`ApplyError::Failed`] when writing failed, after which every track is as it was.
pub fn apply(root: &Path, finding: &Finding) -> Result<Applied, ApplyError> {
    let batch = crate::trash::batch_name();
    let result = apply_in(root, finding, &batch, true);
    if matches!(result, Err(ApplyError::Failed(_))) {
        let _ = crate::tidy::undo(root, &batch);
    }
    result
}

/// The fix `finding` showed for what was picked: its changes, the folder it goes into,
/// and the name it keeps where someone picked one by name, the same for the fix.
type Shown<'a> = (&'a Vec<FileChange>, &'a Option<String>, Option<&'a str>);

fn shown(finding: &Finding) -> Result<Shown<'_>, ApplyError> {
    if let Some(after) = finding.after.as_deref() {
        let order = finding.orders.iter().find(|o| o.after == after && o.keep == finding.keep).ok_or(
            if finding.orders.iter().any(|o| o.keep.is_some()) { ApplyError::Choose } else { ApplyError::Changed },
        )?;
        return Ok((&order.changes, &order.into, order.keep.as_deref()));
    }
    if finding.spellings.is_empty() {
        return Ok((&finding.changes, &finding.into, None));
    }
    let keep = finding.keep.as_ref().filter(|k| finding.spellings.contains(k)).ok_or(ApplyError::Choose)?;
    let plan = finding.plans.iter().find(|p| p.spelling == *keep).ok_or(ApplyError::Changed)?;
    Ok((&plan.changes, &plan.into, plan.by_name.then_some(keep.as_str())))
}

/// What a fix of `finding` is called in Recent changes.
#[must_use]
pub fn label(finding: &Finding) -> String {
    format!("Made {} by {} one album", finding.album, finding.artist)
}

/// [`apply`] into `batch`, which may hold other fixes too (Tidy all's one batch): it's
/// described with [`label`] when `describe`. A failed retag puts this album's tags back;
/// what it moved stays recorded in `batch`, for the caller to undo.
///
/// # Errors
///
/// As for [`apply`].
pub fn apply_in(root: &Path, finding: &Finding, batch: &str, describe: bool) -> Result<Applied, ApplyError> {
    // Crowded, it's fixed only by putting one piece after the other.
    let ordered = finding.blocked == Some(Blocked::Crowded) && finding.after.is_some();
    if finding.blocked.is_some() && !ordered {
        return Err(ApplyError::Blocked);
    }
    if !finding.files.iter().chain(&finding.extra).chain(&finding.into).all(|f| crate::trash::is_safe(f)) {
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
    // Into the folder the finding named (what showed which spelling it takes was judged
    // when it was found), or for one whose name someone picks, that spelling's folder.
    // For one whose name someone picks, exactly the plan shown for that name.
    // Put one piece after the other: exactly the order shown for it.
    let after = finding.after.as_deref();
    let (shown_changes, shown_into, by_name) = shown(finding)?;
    if !shown_into.iter().all(|f| crate::trash::is_safe(f)) {
        return Err(ApplyError::Changed);
    }
    let into = shown_into.as_ref().map(|f| root.join(f));
    // The same reads give the same fix: the one that was shown (the tracks are as they
    // were, by the fingerprint).
    let again = find_split(root, &tracks, &Known::new(), into.as_deref(), after, by_name).ok_or(ApplyError::Changed)?;
    if again.changes != *shown_changes || again.into != *shown_into || again.extra != finding.extra {
        return Err(ApplyError::Changed);
    }
    // Refused before anything moves or is written: never two songs at one place, whatever
    // was shown.
    if again.blocked.is_some() {
        return Err(ApplyError::Blocked);
    }
    let (target, _) = target_of(&tracks, &Known::new(), into.as_deref(), by_name);
    let extras: Vec<PathBuf> = finding.extra.iter().map(|f| root.join(f)).collect();
    let place_at = places_at(&tracks, &extras, after).ok_or(ApplyError::Blocked)?;
    if describe {
        let named = Finding { album: finding.keep.clone().unwrap_or_else(|| finding.album.clone()), ..finding.clone() };
        crate::trash::describe(root, batch, &label(&named));
    }
    let failed = |e: std::io::Error| ApplyError::Failed(e.to_string());
    let mut trashed = 0;
    for extra in &finding.extra {
        crate::trash::put(root, extra, batch).map_err(failed)?;
        trashed += 1;
    }
    // Into one folder first, so the old tags are kept where the tracks now are.
    let mut moved = 0;
    let mut kept: Vec<PathBuf> = Vec::new();
    let mut places: Vec<album_tags::Place> = Vec::new();
    for (path, extra) in finding.files.iter().map(|f| (root.join(f), finding.extra.contains(f))) {
        if extra {
            continue;
        }
        places.push(place_at.get(&path).copied().unwrap_or_default());
        match &into {
            Some(into) if path.parent() != Some(into.as_path()) => {
                let before: BTreeSet<PathBuf> = album_tags::audio_in(into).into_iter().collect();
                crate::health::move_in(root, &path, into, batch).map_err(failed)?;
                let arrived = album_tags::audio_in(into).into_iter().find(|p| !before.contains(p));
                kept.push(arrived.ok_or_else(|| ApplyError::Failed(format!("{} didn't move", relative(root, &path))))?);
                moved += 1;
            }
            _ => kept.push(path),
        }
    }
    if let Some(into) = &into {
        for folder in &finding.folders {
            let dir = root.join(folder);
            if dir == *into || !crate::trash::is_safe(folder) {
                continue;
            }
            // What's left beside the music (covers, playlists) goes to the trash, so the
            // emptied folder can go.
            if album_tags::audio_in(&dir).is_empty() {
                for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let path = entry.path();
                    let name = entry.file_name();
                    if path.is_file() && !hidden(&name) {
                        crate::trash::put(root, &relative(root, &path), batch).map_err(failed)?;
                    }
                }
                let _ = fs::remove_dir(&dir);
                if let Some(artist) = dir.parent().filter(|a| *a != root) {
                    let _ = fs::remove_dir(artist);
                }
            }
        }
    }
    let done = album_tags::harmonise_places(root, &kept, &target, &places, batch)
        .map_err(|e| ApplyError::Failed(e.to_string()))?;
    Ok(Applied {
        retagged: done.retagged,
        moved,
        trashed,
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

    /// Guests in the artist and no album artist: Navidrome reads the artist without its
    /// guests, so that's one album and nothing to show.
    #[test]
    fn guests_in_the_artist_are_no_split() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Burial/Untrue");
        flac(&dir.join("01.flac"), &[("ALBUM", "Untrue"), ("ARTIST", "Burial"), ("TRACKNUMBER", "1")]);
        flac(&dir.join("02.flac"), &[("ALBUM", "Untrue"), ("ARTIST", "Burial feat. Four Tet"), ("TRACKNUMBER", "2")]);
        assert!(scan(root).findings.is_empty());
    }

    /// Other artists on its tracks and no album artist: no tag here would make it one
    /// album, so no fix is offered that fails.
    #[test]
    fn an_album_split_by_its_artists_has_no_fix_here() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Burial/Untrue");
        flac(&dir.join("01.flac"), &[("ALBUM", "Untrue"), ("ARTIST", "Burial"), ("TRACKNUMBER", "1")]);
        flac(&dir.join("02.flac"), &[("ALBUM", "Untrue"), ("ARTIST", "Four Tet"), ("TRACKNUMBER", "2")]);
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
            ("TRACKTOTAL", "13"),
            ("DATE", date),
        ];
        if let Some(release) = release {
            pairs.push(("MUSICBRAINZ_ALBUMID", release));
        }
        flac(&dir.join(format!("{n:0>2} - {title}.flac")), &pairs);
    }

    /// Songs added later from another copy, in a folder of their own: "The" in the
    /// artist, another year and another release id, but one tracklist (numbers that
    /// don't clash, the same total). They fill the album in, so it's a split, and the
    /// fix makes them one album.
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

    /// Half an album, and the rest from another copy that has one of its songs again, in
    /// a better quality: one finding, and its fix leaves one folder, every song once, the
    /// better copy kept and the other in the trash.
    #[test]
    fn halves_that_overlap_become_one_album_in_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let first = root.join("Goo Goo Dolls/1998 - Dizzy Up the Girl");
        for (n, title) in [(1, "Dizzy"), (2, "Slide"), (3, "Broadway"), (4, "January Friend")] {
            song(&first, n, title, "Goo Goo Dolls", "1998", None);
        }
        let added = root.join("Goo Goo Dolls/2008 - Dizzy Up the Girl");
        for (n, title) in [(4, "January Friend"), (7, "Amigone"), (11, "Iris")] {
            let n = n.to_string();
            crate::testing::flac_at(
                &added.join(format!("{n:0>2} - {title}.flac")),
                &[
                    ("ALBUM", "Dizzy Up the Girl"),
                    ("ALBUMARTIST", "Goo Goo Dolls"),
                    ("TITLE", title),
                    ("TRACKNUMBER", &n),
                    ("DATE", "2008"),
                    ("YEAR", "2008"),
                ],
                24,
                96_000,
            );
        }
        let found = scan(root).findings.remove(0);
        assert_eq!(found.blocked, None);
        assert_eq!(found.into.as_deref(), Some("Goo Goo Dolls/1998 - Dizzy Up the Girl"));
        assert_eq!(found.extra, ["Goo Goo Dolls/1998 - Dizzy Up the Girl/04 - January Friend.flac"], "the worse copy");
        let applied = apply(root, &found).unwrap();
        assert_eq!((applied.moved, applied.trashed), (3, 1));
        assert!(!added.exists(), "the emptied folder goes");
        assert_eq!(album_tags::albums_in(&first).len(), 1);
        assert_eq!(album_tags::audio_in(&first).len(), 6);
        assert!(scan(root).findings.is_empty());
        crate::tidy::undo(root, &applied.batch).unwrap();
        assert_eq!(album_tags::audio_in(&first).len(), 4, "undo puts every track back");
        assert_eq!(album_tags::audio_in(&added).len(), 3);
        assert_eq!(scan(root).findings.len(), 1);
    }

    /// Half of one edition, the rest named another edition ("Deluxe"): still one album.
    #[test]
    fn the_rest_from_a_deluxe_copy_fills_the_album_in() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let first = root.join("Goo Goo Dolls/Dizzy Up the Girl");
        for (n, title) in [(1, "Dizzy"), (2, "Slide"), (3, "Broadway")] {
            song(&first, n, title, "Goo Goo Dolls", "1998", None);
        }
        let added = root.join("Goo Goo Dolls/Dizzy Up the Girl (Deluxe Edition)");
        for (n, title) in [(7, "Amigone"), (11, "Iris")] {
            let n = n.to_string();
            flac(
                &added.join(format!("{n} {title}.flac")),
                &[
                    ("ALBUM", "Dizzy Up the Girl (Deluxe Edition)"),
                    ("ARTIST", "Goo Goo Dolls feat. Someone"),
                    ("TITLE", title),
                    ("TRACKNUMBER", &n),
                ],
            );
        }
        let mut found = scan(root).findings.remove(0);
        assert_eq!((found.blocked, found.files.len()), (None, 5));
        // Two names: it asks which, the one with no note first.
        assert_eq!(found.spellings, ["Dizzy Up the Girl", "Dizzy Up the Girl (Deluxe Edition)"]);
        found.keep = Some(found.spellings[0].clone());
        apply(root, &found).unwrap();
        assert_eq!(album_tags::albums_in(&first).len(), 1);
        assert!(scan(root).findings.is_empty());
    }
}
