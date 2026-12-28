//! Planning and performing the move from staging into the library.
//!
//! [`plan`] is pure: given what each staged file is (from [`crate::inspect`]), the
//! release it came from, and the naming template, it decides every destination
//! path. The review screen shows that plan. [`execute`] then checks the library
//! for conflicts *before* moving anything, and moves files into place.
//!
//! Fields come from tags first, then from what delune knows about the release (the
//! folder the files came from), then from file names, so an untagged rip still
//! lands somewhere sensible.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::inspect::AudioInfo;
use crate::merge::{self, ExistingAlbum, ListedTrack, Renumber};
use crate::naming::{NamingOptions, Template, TrackFields};

/// A staged audio file and what's known about it.
#[derive(Debug, Clone)]
pub struct StagedTrack {
    pub path: PathBuf,
    pub info: AudioInfo,
}

/// What delune knows about the release beyond the files' own tags.
#[derive(Debug, Clone, Default)]
pub struct ReleaseContext {
    pub artist: Option<String>,
    pub album: String,
    /// Where it came from, for the `{source}` token.
    pub source: String,
    /// The library's copy of this album, when these tracks fill gaps in it.
    pub existing: Option<ExistingAlbum>,
    /// The album's current tracklist, which numbers tracks added to an existing album.
    pub tracklist: Vec<ListedTrack>,
    /// `existing` is the album the download was started to fill in: the tracks join it
    /// and take its album tags whatever edition their own tags name.
    pub target: bool,
    /// Joining `existing` would put two songs at one track, and someone said these go
    /// after it: they're numbered on from its last track.
    pub after: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedFile {
    pub source: PathBuf,
    /// Relative to the library root, `/`-separated.
    pub destination: String,
    pub fields: TrackFields,
    /// The library's copy of this track, in lower quality, which this one replaces.
    /// It goes to the library's trash, not away.
    #[serde(default)]
    pub replaces: Option<Replaced>,
    /// The library already has this track in the same or better quality, so it isn't
    /// imported.
    #[serde(default)]
    pub skip: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replaced {
    /// Relative to the library root, `/`-separated.
    pub file: String,
    pub quality: Option<delune_core::Quality>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub tracks: Vec<PlannedFile>,
    /// Cover image copied next to the tracks as `cover.<ext>`.
    pub cover: Option<(PathBuf, String)>,
    /// Things a reviewer should know, in plain language.
    pub warnings: Vec<String>,
    /// Files already in the library that move to their new place in the tracklist.
    #[serde(default)]
    pub renumber: Vec<Renumber>,
    /// Write the planned album tags into the files, so they join the existing album.
    #[serde(default)]
    pub retag: bool,
    /// The existing album is the one the download was started for: the tracks take its
    /// album tags (release ids included) even when theirs name another edition.
    #[serde(default)]
    pub joins_target: bool,
    /// These number different songs the same as the album they join, and nothing shows
    /// which come first: joined, two songs would share a track. Not imported.
    #[serde(default)]
    pub crowded: bool,
    /// Joining an album of one disc: the count every track of it says once these join,
    /// the album's own (never less than its last track), else theirs.
    #[serde(default)]
    pub track_total: Option<u32>,
}

/// Decide where every file goes.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one pass that decides every field of every file")]
pub fn plan(
    tracks: &[StagedTrack],
    images: &[PathBuf],
    context: &ReleaseContext,
    template: &Template,
    options: &NamingOptions,
) -> Plan {
    let mut warnings = Vec::new();
    let existing = context.existing.as_ref();
    let tracklist = existing.filter(|e| merge::usable(&context.tracklist, e)).map(|_| context.tracklist.as_slice());

    let (album_artist, album) = identity(tracks, context, &mut warnings);

    if tracks.iter().any(|t| t.info.tags.title.is_none()) {
        warnings.push("Some tracks have no title tag; their titles come from the file names.".into());
    }

    // Disc numbers and per-disc track counts, for multi-disc naming.
    let discs: Vec<u32> = if tracklist.is_some() { vec![1; tracks.len()] } else { discs_of(tracks, context) };
    let disc_count = discs
        .iter()
        .copied()
        .max()
        .unwrap_or(1)
        .max(tracks.iter().filter_map(|t| t.info.tags.disc_total).max().unwrap_or(1));
    let mut per_disc: BTreeMap<u32, u32> = BTreeMap::new();
    for disc in &discs {
        *per_disc.entry(*disc).or_default() += 1;
    }

    let matches = already_there(tracks, existing);
    let (numbers, crowded, track_total) = numbers_of(tracks, &discs, existing, tracklist, &matches, context.after);

    let mut used = HashSet::new();
    let planned: Vec<PlannedFile> = tracks
        .iter()
        .zip(&discs)
        .enumerate()
        .map(|(index, (track, &disc))| {
            let tags = &track.info.tags;
            let (_, name_title) = parse_file_name(&track.path);
            let quality = track.info.quality;
            let title = tags.title.clone().unwrap_or(name_title);
            let fields = TrackFields {
                title,
                artist: tags.artist.clone().unwrap_or_else(|| album_artist.clone()),
                album_artist: album_artist.clone(),
                album: album.clone(),
                edition: None,
                year: existing.map_or(tags.year, |e| e.year.or(tags.year)),
                track: numbers[index],
                disc,
                disc_count: if tracklist.is_some() { 1 } else { disc_count },
                tracks_before_disc: per_disc.range(..disc).map(|(_, count)| count).sum(),
                genre: tags.genre.clone(),
                composer: None,
                label: tags.label.clone(),
                catalog: tags.catalog.clone(),
                isrc: tags.isrc.clone(),
                codec: quality.codec.label().to_owned(),
                quality: quality.to_string(),
                bit_depth: quality.bit_depth,
                sample_rate: quality.sample_rate,
                bitrate: quality.bitrate_kbps,
                source: context.source.clone(),
                mbid: tags.musicbrainz_release.clone(),
            };
            let extension = track.path.extension().and_then(|e| e.to_str()).unwrap_or("audio").to_ascii_lowercase();
            let rendered = template.render(&fields, options);
            // Into the album's existing folder, whatever the template would make of it.
            let stem = match existing {
                Some(e) => format!("{}/{}", e.folder, rendered.rsplit('/').next().unwrap_or(&rendered)),
                None => rendered,
            };
            let mut destination = format!("{stem}.{extension}");
            let mut n = 2;
            while !used.insert(destination.to_lowercase()) {
                destination = format!("{stem} ({n}).{extension}");
                n += 1;
            }
            let (replaces, skip) = match (existing, matches[index]) {
                (Some(e), Some(i)) => {
                    let old = &e.tracks[i];
                    if old.quality.is_none_or(|q| quality.rank() > q.rank()) {
                        (Some(Replaced { file: format!("{}/{}", e.folder, old.file), quality: old.quality }), false)
                    } else {
                        (None, true)
                    }
                }
                _ => (None, false),
            };
            PlannedFile { source: track.path.clone(), destination, fields, replaces, skip }
        })
        .collect();

    let skipped = planned.iter().filter(|p| p.skip).count();
    if skipped > 0 {
        warnings.push(format!(
            "{skipped} track(s) are already in your library in the same or better quality and won't be imported."
        ));
    }
    let replacing = planned.iter().filter(|p| p.replaces.is_some()).count();
    if replacing > 0 {
        warnings.push(format!(
            "{replacing} track(s) replace lower-quality copies in your library; those go to the library's trash."
        ));
    }

    if used.len() < planned.len() || planned.iter().any(|p| p.destination.contains(" (2).")) {
        warnings.push("Two tracks would get the same name; a number was added to keep both.".into());
    }

    let cover = pick_cover(images).and_then(|image| {
        let folder = planned.first()?.destination.rsplit_once('/').map(|(dir, _)| dir.to_owned())?;
        let extension = image.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
        Some((image, format!("{folder}/cover.{extension}")))
    });

    let leaving: HashSet<String> =
        planned.iter().filter_map(|p| p.replaces.as_ref()).map(|r| r.file.to_lowercase()).collect();
    let renumber = match (existing, tracklist) {
        (Some(e), Some(list)) => renumbered(e, list, template, options, &album_artist, &album)
            .into_iter()
            .filter(|r| !leaving.contains(&r.from.to_lowercase()))
            .collect(),
        _ => Vec::new(),
    };
    if !renumber.is_empty() {
        warnings.push(format!(
            "The album's track order has changed; {} track(s) already in your library get new numbers.",
            renumber.len()
        ));
    }

    let joins_target = context.target && existing.is_some();
    Plan { tracks: planned, cover, warnings, renumber, retag: existing.is_some(), joins_target, crowded, track_total }
}

/// [`plan`], for the library at `root`, as Review plans: a new album the naming template
/// would put with an album already there, none of its songs that album's, keeps the
/// download's own name (`Glass Orchard [FLAC]`) and so is an album of its own. One that
/// would still be the same album as the one there, two songs at one track, is refused
/// as crowded.
#[must_use]
pub fn plan_in(
    root: &Path,
    tracks: &[StagedTrack],
    images: &[PathBuf],
    context: &ReleaseContext,
    template: &Template,
    options: &NamingOptions,
) -> Plan {
    let mut plan = plan(tracks, images, context, template, options);
    if context.existing.is_some() || plan.tracks.len() != tracks.len() {
        return plan;
    }
    let there = Beside::of(&plan, root);
    if !there.lands(&plan, tracks) {
        return plan;
    }
    let raw = most_common(tracks.iter().filter_map(|t| t.info.tags.album.clone())).map(|a| a.trim().to_owned());
    let album = plan.tracks.first().map(|t| t.fields.album.clone()).unwrap_or_default();
    if let Some(raw) = raw.filter(|raw| !raw.is_empty() && !raw.eq_ignore_ascii_case(&album))
        && !there.holds_any(&plan)
    {
        let renamed = named(&plan, &raw, template, options);
        if !Beside::of(&renamed, root).lands(&renamed, tracks) {
            return renamed;
        }
    }
    if there.crowds(&plan, tracks) {
        plan.crowded = true;
    }
    plan
}

/// `plan` filed under `album` instead.
fn named(plan: &Plan, album: &str, template: &Template, options: &NamingOptions) -> Plan {
    let mut plan = plan.clone();
    let mut used = HashSet::new();
    for track in &mut plan.tracks {
        album.clone_into(&mut track.fields.album);
        let extension = track.source.extension().and_then(|e| e.to_str()).unwrap_or("audio").to_ascii_lowercase();
        let stem = template.render(&track.fields, options);
        let mut destination = format!("{stem}.{extension}");
        let mut n = 2;
        while !used.insert(destination.to_lowercase()) {
            destination = format!("{stem} ({n}).{extension}");
            n += 1;
        }
        track.destination = destination;
    }
    let folder = plan.tracks.first().and_then(|t| t.destination.rsplit_once('/')).map(|(dir, _)| dir.to_owned());
    if let (Some((_, cover)), Some(folder)) = (plan.cover.as_mut(), folder)
        && let Some((_, name)) = cover.rsplit_once('/')
    {
        *cover = format!("{folder}/{name}");
    }
    plan
}

/// What's already in the library beside where a plan files its album: every track in
/// its folder and the folders next to it, each with its Navidrome album, its place and
/// its song.
struct Beside {
    /// The plan's folder holds audio already.
    occupied: bool,
    tracks: Vec<(String, (u32, u32), String)>,
}

impl Beside {
    fn of(plan: &Plan, root: &Path) -> Self {
        let folder = plan.tracks.first().and_then(|t| t.destination.rsplit_once('/')).map(|(dir, _)| root.join(dir));
        let Some(folder) = folder else { return Self { occupied: false, tracks: Vec::new() } };
        let occupied = !crate::album_tags::audio_in(&folder).is_empty();
        let dirs: Vec<PathBuf> = folder
            .parent()
            .and_then(|parent| fs::read_dir(parent).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        let tracks =
            dirs.iter().flat_map(|dir| crate::album_tags::audio_in(dir)).filter_map(|file| placed(&file)).collect();
        Self { occupied, tracks }
    }

    /// Whether `plan` goes in with another album: into its folder, or crowding it.
    fn lands(&self, plan: &Plan, tracks: &[StagedTrack]) -> bool {
        self.occupied || self.crowds(plan, tracks)
    }

    /// Whether any of `plan`'s songs is there already.
    fn holds_any(&self, plan: &Plan) -> bool {
        plan.tracks.iter().any(|t| {
            let song = merge::title_key(&t.fields.title);
            self.tracks.iter().any(|(_, _, s)| *s == song)
        })
    }

    /// Whether a track of `plan` would be another song at a track of the same Navidrome
    /// album there.
    fn crowds(&self, plan: &Plan, tracks: &[StagedTrack]) -> bool {
        plan.tracks.iter().zip(tracks).filter(|(t, _)| !t.skip).any(|(t, staged)| {
            let Ok(mut read) = crate::album_tags::read(&staged.path) else { return false };
            read.values.insert(crate::album_tags::Field::Album, vec![t.fields.album.clone()]);
            read.values.insert(crate::album_tags::Field::AlbumArtist, vec![t.fields.album_artist.clone()]);
            let key = crate::album_tags::navidrome_key(&read);
            let place = (t.fields.disc.max(1), t.fields.track);
            let song = merge::title_key(&t.fields.title);
            self.tracks.iter().any(|(k, p, s)| *k == key && *p == place && *s != song)
        })
    }
}

/// A track's Navidrome album, its disc and track, and its song.
fn placed(file: &Path) -> Option<(String, (u32, u32), String)> {
    let read = crate::album_tags::read(file).ok()?;
    let track = read.track?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let song = merge::title_key(&read.title.clone().unwrap_or_else(|| merge::file_title(&name)));
    Some((crate::album_tags::navidrome_key(&read), (read.disc.unwrap_or(1).max(1), track), song))
}

/// Whether a track just imported to `imported` is another song at a track of the same
/// Navidrome album as one already in its folder or a folder beside it.
fn crowded_after(imported: &[PathBuf]) -> bool {
    let dirs: std::collections::BTreeSet<PathBuf> = imported
        .iter()
        .filter_map(|p| p.parent()?.parent().map(Path::to_path_buf))
        .flat_map(|parent| fs::read_dir(parent).into_iter().flatten().flatten().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    let new: HashSet<&PathBuf> = imported.iter().collect();
    let old: HashMap<(String, (u32, u32)), Vec<String>> = dirs
        .iter()
        .flat_map(|dir| crate::album_tags::audio_in(dir))
        .filter(|f| !new.contains(f))
        .filter_map(|f| placed(&f))
        .fold(HashMap::new(), |mut map, (key, place, song)| {
            map.entry((key, place)).or_default().push(song);
            map
        });
    imported
        .iter()
        .filter_map(|f| placed(f))
        .any(|(key, place, song)| old.get(&(key, place)).is_some_and(|songs| songs.iter().any(|s| *s != song)))
}

/// Whether every file `plan` replaces is of the very edition its tracks are: their
/// years and release ids agree, or neither says one. Only then may a better copy replace
/// one without someone saying so.
#[must_use]
pub fn replaces_same_edition(plan: &Plan, root: &Path) -> bool {
    let reads: Vec<crate::album_tags::Read> =
        plan.tracks.iter().filter_map(|t| crate::album_tags::read(&t.source).ok()).collect();
    let artist = reads.iter().find_map(|r| r.artist.clone());
    let arriving = merge::Edition::of(&crate::album_tags::reference(&reads), artist.as_deref());
    let key = |e: Option<&merge::Edition>| {
        e.map(|e| {
            (
                e.year.as_deref().map(|y| y.chars().take(4).collect::<String>()),
                e.release_id.as_deref().map(str::to_lowercase),
            )
        })
    };
    let folders: std::collections::BTreeSet<&str> = plan
        .tracks
        .iter()
        .filter(|t| !t.skip)
        .filter_map(|t| t.replaces.as_ref())
        .map(|r| r.file.rsplit_once('/').map_or("", |(dir, _)| dir))
        .collect();
    folders.into_iter().all(|dir| {
        let there = merge::Edition::of_folder(&root.join(dir));
        there.is_some() && key(there.as_ref()) == key(arriving.as_ref())
    })
}

/// Why a plan that would crowd its album isn't imported.
pub const CROWDED: &str = "These number different songs the same as the album they join.";

/// Each track's number, and whether, joining `existing`, they'd crowd it: a different song
/// at a disc and track the album has, with nothing to show which come first.
///
/// A track takes its place in the tracklist, else its own number, else (joining an album)
/// the number of the copy it replaces or the next past the album's last. Tracks that keep
/// their own numbers carry on from the album's where those clash and the track totals show
/// the order: the album 1 to n "of n + m", and these, none already there, 1 to m "of m" or
/// of nothing said, or when someone said they go after it (`after`).
fn numbers_of(
    tracks: &[StagedTrack],
    discs: &[u32],
    existing: Option<&ExistingAlbum>,
    tracklist: Option<&[ListedTrack]>,
    matches: &[Option<usize>],
    after: bool,
) -> (Vec<u32>, bool, Option<u32>) {
    let title = |t: &StagedTrack| t.info.tags.title.clone().unwrap_or_else(|| parse_file_name(&t.path).1);
    let listed: Vec<Option<u32>> =
        tracks.iter().map(|t| tracklist.and_then(|list| merge::position(list, &title(t)))).collect();
    let own: Vec<Option<u32>> =
        tracks.iter().map(|t| t.info.tags.track.or_else(|| parse_file_name(&t.path).0)).collect();
    let Some(existing) = existing else {
        let numbers = (0..tracks.len())
            .map(|i| listed[i].or(own[i]).unwrap_or_else(|| u32::try_from(i + 1).unwrap_or(0)))
            .collect();
        return (numbers, false, None);
    };
    // Where the album's tracks are once these join: the tracklist renumbers them.
    let place = |t: &merge::ExistingTrack| {
        let listed = tracklist.and_then(|list| merge::position(list, &t.title));
        listed.map(|n| (1, n)).or_else(|| Some((t.disc.unwrap_or(1).max(1), t.track?)))
    };
    let held: HashMap<(u32, u32), String> =
        existing.tracks.iter().filter_map(|t| Some((place(t)?, merge::title_key(&t.title)))).collect();
    // The new songs that keep their own numbers.
    let keeping: Vec<usize> =
        (0..tracks.len()).filter(|&i| matches[i].is_none() && listed[i].is_none() && own[i].is_some()).collect();
    let crowds = keeping.iter().any(|&i| {
        own[i].is_some_and(|n| {
            held.get(&(discs[i], n)).is_some_and(|other| *other != merge::title_key(&title(&tracks[i])))
        })
    });
    let runs = |mut numbers: Vec<u32>| {
        numbers.sort_unstable();
        numbers.iter().copied().eq(1..=u32::try_from(numbers.len()).unwrap_or(0))
    };
    let (n, m) = (existing.tracks.len(), keeping.len());
    let whole = u32::try_from(n + m).ok();
    let carries_on = tracklist.is_none()
        && matches.iter().all(Option::is_none)
        && keeping.len() == tracks.len()
        && existing.tracks.iter().all(|t| t.disc.unwrap_or(1) <= 1 && t.track.is_some() && t.track_total == whole)
        && runs(existing.tracks.iter().filter_map(|t| t.track).collect())
        && discs.iter().all(|d| *d == 1)
        && runs(keeping.iter().filter_map(|&i| own[i]).collect())
        // Every one "of" its own count, or none of them any.
        && (tracks.iter().all(|t| t.info.tags.track_total.is_some_and(|total| Some(total) == u32::try_from(m).ok()))
            || tracks.iter().all(|t| t.info.tags.track_total.is_none()));
    // On from the album's last track, one after another in their own order: the album's
    // tracks 1 to n "of n + m" carry on so, or someone said these go after it.
    let last = held.keys().filter(|(disc, _)| *disc == 1).map(|(_, n)| *n).max();
    let on = |last: u32| -> HashMap<usize, u32> {
        let mut order = keeping.clone();
        order.sort_by_key(|&i| (own[i], i));
        order.into_iter().zip(last + 1..).collect()
    };
    let (renumbered, crowded) = match (crowds, carries_on, after && discs.iter().all(|d| *d == 1)) {
        (false, _, _) => (HashMap::new(), false),
        (true, true, _) => (on(u32::try_from(n).unwrap_or(0)), false),
        (true, false, true) if last.is_some() => (on(last.unwrap_or(0)), false),
        (true, false, _) => (HashMap::new(), true),
    };
    let mut next = held
        .keys()
        .map(|(_, n)| *n)
        .chain(renumbered.values().copied())
        .chain(keeping.iter().filter(|i| !renumbered.contains_key(i)).filter_map(|&i| own[i]))
        .max()
        .unwrap_or(0);
    let numbers: Vec<u32> = (0..tracks.len())
        .map(|i| {
            if let Some(n) = listed[i] {
                return n;
            }
            if let Some(n) = renumbered.get(&i) {
                return *n;
            }
            if let Some(n) = own[i] {
                return n;
            }
            if let Some(n) = matches[i].and_then(|m| existing.tracks[m].track) {
                return n;
            }
            next += 1;
            next
        })
        .collect();
    // One count for the whole album once these join it: the album's, else theirs, and
    // never less than its last track. Numbered on, that last track's.
    let last = held.keys().map(|(_, n)| *n).chain(numbers.iter().copied()).max();
    let uniform = |mut totals: std::vec::IntoIter<Option<u32>>| {
        let first = totals.next()?;
        totals.all(|t| t == first).then_some(first).flatten()
    };
    let one_disc = discs.iter().all(|d| *d == 1) && existing.tracks.iter().all(|t| t.disc.unwrap_or(1) <= 1);
    let theirs: Vec<Option<u32>> = tracks.iter().map(|t| t.info.tags.track_total).collect();
    let albums: Vec<Option<u32>> = existing.tracks.iter().map(|t| t.track_total).collect();
    let said =
        if albums.iter().all(Option::is_none) { uniform(theirs.into_iter()) } else { uniform(albums.into_iter()) };
    let total = if renumbered.is_empty() { said.zip(last).map(|(t, l)| t.max(l)).filter(|_| one_disc) } else { last };
    (numbers, crowded, total)
}

/// For each staged track, the existing track it duplicates, if any. Each existing
/// track is matched once, exact titles first.
fn already_there(tracks: &[StagedTrack], existing: Option<&ExistingAlbum>) -> Vec<Option<usize>> {
    let mut claimed: HashSet<usize> = HashSet::new();
    tracks
        .iter()
        .map(|track| {
            let existing = existing?;
            let title = track.info.tags.title.clone().unwrap_or_else(|| parse_file_name(&track.path).1);
            let key = merge::title_key(&title);
            let candidates = || existing.tracks.iter().enumerate().filter(|(i, _)| !claimed.contains(i));
            let found = candidates()
                .find(|(_, t)| merge::title_key(&t.title) == key)
                .or_else(|| {
                    let mut loose = candidates().filter(|(_, t)| merge::same_song(&merge::title_key(&t.title), &key));
                    let first = loose.next()?;
                    loose.next().is_none().then_some(first)
                })
                .map(|(i, _)| i);
            if let Some(i) = found {
                claimed.insert(i);
            }
            found
        })
        .collect()
}

/// Existing tracks whose number no longer matches the tracklist, and their new names.
fn renumbered(
    existing: &ExistingAlbum,
    tracklist: &[ListedTrack],
    template: &Template,
    options: &NamingOptions,
    album_artist: &str,
    album: &str,
) -> Vec<Renumber> {
    existing
        .tracks
        .iter()
        .filter_map(|t| {
            let position = merge::position(tracklist, &t.title)?;
            if t.track == Some(position) {
                return None;
            }
            let quality = t.quality;
            let fields = TrackFields {
                title: t.title.clone(),
                artist: album_artist.to_owned(),
                album_artist: album_artist.to_owned(),
                album: album.to_owned(),
                year: existing.year,
                track: position,
                disc: 1,
                disc_count: 1,
                codec: quality.map(|q| q.codec.label().to_owned()).unwrap_or_default(),
                quality: quality.map(|q| q.to_string()).unwrap_or_default(),
                bit_depth: quality.and_then(|q| q.bit_depth),
                sample_rate: quality.and_then(|q| q.sample_rate),
                bitrate: quality.and_then(|q| q.bitrate_kbps),
                ..TrackFields::default()
            };
            let rendered = template.render(&fields, options);
            let name = rendered.rsplit('/').next().unwrap_or(&rendered);
            let extension = t.file.rsplit_once('.').map_or("", |(_, e)| e);
            Some(Renumber {
                from: format!("{}/{}", existing.folder, t.file),
                to: format!("{}/{name}.{}", existing.folder, extension.to_ascii_lowercase()),
                track: position,
                old_track: t.track,
            })
        })
        .collect()
}

/// Each staged track's disc: its tag, or the disc its album's name says ("Glass Orchard
/// CD2") where no track's tag says more than disc 1, as each disc of a rip is often tagged
/// disc 1 of its own. Never two tracks at one place: then the tags stand.
fn discs_of(tracks: &[StagedTrack], context: &ReleaseContext) -> Vec<u32> {
    let tagged: Vec<u32> = tracks.iter().map(|t| t.info.tags.disc.unwrap_or(1).max(1)).collect();
    if tracks.iter().any(|t| t.info.tags.disc.is_some_and(|d| d > 1)) {
        return tagged;
    }
    let named: Vec<u32> = tracks
        .iter()
        .zip(&tagged)
        .map(|(t, &d)| {
            let album = t.info.tags.album.as_deref().unwrap_or(&context.album);
            merge::album_disc(album).1.filter(|n| *n > 1).unwrap_or(d)
        })
        .collect();
    if named == tagged {
        return tagged;
    }
    // Who else is at each place: these tracks, and the album they join.
    let mut places = std::collections::BTreeSet::new();
    let existing = context.existing.iter().flat_map(|e| {
        let named =
            merge::album_disc(&e.album).1.filter(|n| *n > 1 && e.tracks.iter().all(|t| t.disc.unwrap_or(1) <= 1));
        e.tracks.iter().filter_map(move |t| Some((named.or(t.disc).unwrap_or(1).max(1), t.track?)))
    });
    let staged = tracks.iter().zip(&named).filter_map(|(t, &d)| {
        let number = t.info.tags.track.or_else(|| parse_file_name(&t.path).0)?;
        Some((d, number))
    });
    if existing.chain(staged).all(|place| places.insert(place)) { named } else { tagged }
}

/// The album artist and album name the tracks are filed under, noting any guesswork.
fn identity(tracks: &[StagedTrack], context: &ReleaseContext, warnings: &mut Vec<String>) -> (String, String) {
    let existing = context.existing.as_ref();
    let album_artist = existing
        .map(|e| e.album_artist.clone())
        .or_else(|| tracks.iter().find_map(|t| t.info.tags.album_artist.clone()))
        .or_else(|| most_common(tracks.iter().filter_map(|t| t.info.tags.artist.clone())))
        .or_else(|| context.artist.clone())
        .unwrap_or_else(|| {
            warnings.push("No artist in the tags or folder names; using “Unknown Artist”.".into());
            "Unknown Artist".into()
        });
    let raw_album =
        most_common(tracks.iter().filter_map(|t| t.info.tags.album.clone())).unwrap_or_else(|| context.album.clone());
    let album = existing.map_or_else(|| clean_album(&raw_album), |e| e.album.clone());
    if let Some(e) = existing {
        warnings.push(format!(
            "Your library already has {} of this album; these tracks join it in {}.",
            e.tracks.len(),
            e.folder
        ));
    } else if album != raw_album.trim() {
        warnings
            .push(format!("The album name “{raw_album}” looked like a folder name, so it was tidied to “{album}”."));
    }

    (album_artist, album)
}

/// Words that mark a bracketed group as rip details rather than part of the title.
const RIP_WORDS: &[&str] = &[
    "flac", "mp3", "khz", "kbps", "bit", "24-96", "24-192", "16-44", "vinyl", "rip", "web", "cd", "lossless", "hi-res",
    "hires", "dr", "log", "cue", "remaster",
];

/// Strip rip details from an album name: `[1995] Twoism [96khz vinyl rip]` → `Twoism`.
/// Brackets that look like part of the real title (`(Deluxe Edition)`) are kept.
fn clean_album(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name.trim();
    while let Some(start) = rest.find(['[', '(', '{']) {
        let close = match rest.as_bytes()[start] {
            b'[' => ']',
            b'(' => ')',
            _ => '}',
        };
        let Some(end) = rest[start..].find(close).map(|e| start + e) else { break };
        let inner = rest[start + 1..end].to_ascii_lowercase();
        let is_year = inner.len() == 4 && inner.chars().all(|c| c.is_ascii_digit());
        // "[CD2]" names the disc: that's the album's to keep.
        let disc = merge::album_disc(&format!("x [{inner}]")).1.is_some();
        let is_rip = !disc && RIP_WORDS.iter().any(|w| inner.contains(w));
        out.push_str(&rest[..start]);
        if !is_year && !is_rip {
            out.push_str(&rest[start..=end]);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_owned();
    if cleaned.is_empty() { name.trim().to_owned() } else { cleaned }
}

fn most_common(values: impl Iterator<Item = String>) -> Option<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_default() += 1;
    }
    counts.into_iter().max_by_key(|(_, count)| *count).map(|(value, _)| value)
}

/// "03 - Time.flac" → (Some(3), "Time"); "A2. Oirectine.flac" → (None, "Oirectine").
pub(crate) fn parse_file_name(path: &Path) -> (Option<u32>, String) {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().replace('_', " ");
    let trimmed = stem.trim();
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    let (number, rest) = if !digits.is_empty() && digits.len() <= 3 {
        (digits.parse().ok(), &trimmed[digits.len()..])
    } else if trimmed.len() > 2 && trimmed.as_bytes()[0].is_ascii_uppercase() && trimmed.as_bytes()[1].is_ascii_digit()
    {
        // Vinyl sides: "A1", "B12"
        let side_len = 1 + trimmed[1..].chars().take_while(char::is_ascii_digit).count();
        (None, &trimmed[side_len..])
    } else {
        (None, trimmed)
    };
    let title = rest.trim_start_matches([' ', '.', '-', ')', '_']).trim();
    (number, if title.is_empty() { trimmed.to_owned() } else { title.to_owned() })
}

fn pick_cover(images: &[PathBuf]) -> Option<PathBuf> {
    let named = |p: &&PathBuf| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| ["cover", "folder", "front", "album"].contains(&s.to_ascii_lowercase().as_str()))
    };
    images.iter().find(named).or_else(|| images.iter().max_by_key(|p| fs::metadata(p).map_or(0, |m| m.len()))).cloned()
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("{} file(s) already exist in the library, e.g. {}", .0.len(), .0.first().map(|p| p.display().to_string()).unwrap_or_default())]
    Conflicts(Vec<PathBuf>),
    /// The album wouldn't be one album in Navidrome, or isn't the album it was meant to join.
    #[error("{0}")]
    Album(String),
    #[error("refusing an unsafe destination: {0}")]
    UnsafeDestination(String),
    #[error("couldn't move {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    /// The import failed, and putting it back failed too: these files, library-relative,
    /// are still in the library, listed in Recent changes to undo by hand.
    #[error("{reason}. These couldn't be put back and are in Recent changes to undo: {}", .left.join(", "))]
    HalfDone { reason: String, left: Vec<String> },
}

/// `error`, naming the files `left` in the library when putting the import back failed.
fn failed(error: ImportError, left: Vec<String>) -> ImportError {
    if left.is_empty() { error } else { ImportError::HalfDone { reason: error.to_string(), left } }
}

/// Move the tracks that arrived back where they came from, with their own numbers again,
/// so the download in Review is checked as it came. The ones that couldn't move, by
/// library path, noted in Recent changes so someone can undo them by hand.
fn put_back(root: &Path, arrived: &[(&PlannedFile, PathBuf, crate::extras::AlbumTags)]) -> Vec<String> {
    let mut left = Vec::new();
    for (track, destination, own) in arrived {
        if let Err(undo) = move_file(destination, &track.source) {
            tracing::warn!(%undo, path = %destination.display(), "couldn't undo part of an import");
            left.push(destination.strip_prefix(root).unwrap_or(destination).to_string_lossy().replace('\\', "/"));
        } else if let Err(error) = crate::extras::restore_numbers(&track.source, own) {
            tracing::warn!(%error, path = %track.source.display(), "couldn't put a track's own numbers back");
        }
    }
    if !left.is_empty() {
        let batch = crate::trash::batch_name();
        crate::trash::describe(root, &batch, "Part of an import that couldn't be put back");
        for file in &left {
            if let Err(error) = crate::trash::record_added(root, &batch, file) {
                tracing::warn!(%error, %file, "couldn't list a file left by an import");
            }
        }
    }
    left
}

fn resolve(root: &Path, relative: &str) -> Result<PathBuf, ImportError> {
    let path = Path::new(relative);
    if relative.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(ImportError::UnsafeDestination(relative.to_owned()));
    }
    Ok(root.join(path))
}

/// Files in `plan` whose destination already exists under `root`, not counting files
/// the plan moves out of the way first.
pub fn conflicts(plan: &Plan, root: &Path) -> Result<Vec<PathBuf>, ImportError> {
    let vacated: HashSet<String> = plan
        .renumber
        .iter()
        .map(|r| r.from.to_lowercase())
        .chain(plan.tracks.iter().filter_map(|t| t.replaces.as_ref()).map(|r| r.file.to_lowercase()))
        .collect();
    let taken: HashSet<String> = plan.renumber.iter().map(|r| r.to.to_lowercase()).collect();
    let mut existing = Vec::new();
    let renames = plan.renumber.iter().map(|r| (r.to.as_str(), true));
    let arriving = plan.tracks.iter().filter(|t| !t.skip).map(|t| (t.destination.as_str(), false));
    for (destination, renaming) in arriving.chain(renames) {
        let path = resolve(root, destination)?;
        let key = destination.to_lowercase();
        let freed = vacated.contains(&key) && (renaming || !taken.contains(&key));
        // A new track can't take a name an existing track is being renumbered to.
        if (path.exists() && !freed) || (!renaming && taken.contains(&key)) {
            existing.push(path);
        }
    }
    Ok(existing)
}

/// A track's own numbers: its place, its disc, and how many tracks that disc has.
fn track_numbers(plan: &Plan, fields: &TrackFields) -> crate::extras::AlbumTags {
    let on_disc = plan.tracks.iter().filter(|t| t.fields.disc == fields.disc).count();
    crate::extras::AlbumTags {
        track: Some(fields.track),
        disc: Some(fields.disc),
        // A track joining an album keeps the album's own count.
        track_total: plan.track_total.or_else(|| (!plan.retag).then(|| u32::try_from(on_disc).unwrap_or(u32::MAX))),
    }
}

/// Give every track of the album the import touched one complete set of album tags,
/// then check the folder makes exactly one Navidrome album. Tracks joining an album take
/// the album's own tags; a new album takes them whole from one of its tracks, with the
/// album and album artist it was filed under. On failure nothing is left half tagged.
fn settle_album(plan: &Plan, root: &Path, imported: &[PathBuf]) -> Result<(), String> {
    use crate::album_tags::{self, Field};
    let folders: std::collections::BTreeSet<PathBuf> =
        imported.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
    let readable = |p: &PathBuf| match album_tags::read(p) {
        Ok(read) => Some((p.clone(), read)),
        Err(error) => {
            tracing::warn!(%error, path = %p.display(), "can't read this track's tags; it keeps them");
            None
        }
    };
    let all: Vec<(PathBuf, album_tags::Read)> =
        folders.iter().flat_map(|dir| album_tags::audio_in(dir)).filter_map(|p| readable(&p)).collect();
    if all.is_empty() {
        return Ok(());
    }
    let (new, old): (Vec<_>, Vec<_>) = all.iter().partition(|(p, _)| imported.contains(p));
    let new_reads: Vec<album_tags::Read> = new.iter().map(|(_, r)| r.clone()).collect();
    let old_reads: Vec<album_tags::Read> = old.iter().map(|(_, r)| r.clone()).collect();
    let fields = plan.tracks.iter().find(|t| !t.skip).map(|t| &t.fields);
    let folder_name = folders.iter().next().map(|d| d.strip_prefix(root).unwrap_or(d).display().to_string());
    let folder_name = folder_name.unwrap_or_default();
    let mut target = if plan.retag && !old_reads.is_empty() {
        let album = album_tags::reference(&old_reads);
        let arriving = album_tags::reference(&new_reads);
        // The album someone asked to fill in takes them whatever they say; any other
        // album only takes its own edition.
        if !plan.joins_target
            && let (Some(a), Some(b)) = (album.get(&Field::ReleaseId), arriving.get(&Field::ReleaseId))
            && !a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err(format!("These tracks are another edition of the album in {folder_name}"));
        }
        album
    } else {
        if !old_reads.is_empty() {
            return Err(format!("{folder_name} already holds another album"));
        }
        let mut album = album_tags::reference(&new_reads);
        if let Some(fields) = fields {
            album.insert(Field::Album, vec![fields.album.clone()]);
            album.insert(Field::AlbumArtist, vec![fields.album_artist.clone()]);
            album.insert(Field::DiscTotal, vec![fields.disc_count.max(1).to_string()]);
        }
        album
    };
    if let Some(fields) = fields {
        target.entry(Field::Album).or_insert_with(|| vec![fields.album.clone()]);
        target.entry(Field::AlbumArtist).or_insert_with(|| vec![fields.album_artist.clone()]);
    }
    let files: Vec<PathBuf> = all.iter().map(|(p, _)| p.clone()).collect();
    let batch = crate::trash::batch_name();
    let album = fields.map_or_else(|| folder_name.clone(), |f| f.album.clone());
    crate::trash::describe(root, &batch, &format!("Album tags for {album} on import"));
    // Numbered on: the album's own tracks say its new count too.
    let places: Vec<album_tags::Place> = plan
        .track_total
        .map(|total| vec![album_tags::Place { disc: None, track: None, track_total: Some(total) }; files.len()])
        .unwrap_or_default();
    album_tags::harmonise_places(root, &files, &target, &places, &batch).map_err(|e| e.to_string())?;
    for dir in &folders {
        if let Err(reason) = album_tags::check_one_album(root, dir) {
            album_tags::undo(root, &batch);
            return Err(reason);
        }
    }
    // Never one album with two songs at a track, whatever the plan said.
    if crowded_after(imported) {
        album_tags::undo(root, &batch);
        return Err(CROWDED.into());
    }
    Ok(())
}

/// Move every planned file into `root`, renumbering existing tracks first when the
/// plan says so. Nothing moves if any destination is taken, and a failure part way
/// puts everything back. Returns the final paths of the new tracks.
#[allow(clippy::too_many_lines, reason = "each step pairs with its own undo")]
pub fn execute(plan: &Plan, root: &Path) -> Result<Vec<PathBuf>, ImportError> {
    if plan.crowded {
        return Err(ImportError::Album(CROWDED.into()));
    }
    let existing = conflicts(plan, root)?;
    if !existing.is_empty() {
        return Err(ImportError::Conflicts(existing));
    }

    // Renumber in two steps, through temporary names, so swapped numbers can't collide.
    let mut renamed: Vec<(&Renumber, PathBuf, PathBuf)> = Vec::new();
    let mut parked: Vec<(&Renumber, PathBuf, PathBuf)> = Vec::new();
    let undo_renames = |parked: &[(&Renumber, PathBuf, PathBuf)], renamed: &[(&Renumber, PathBuf, PathBuf)]| {
        for (r, from, to) in renamed {
            if let Some(old) = r.old_track {
                let _ = crate::extras::write_album_tags(
                    to,
                    &crate::extras::AlbumTags { track: Some(old), ..Default::default() },
                );
            }
            if let Err(undo) = move_file(to, from) {
                tracing::warn!(%undo, path = %to.display(), "couldn't undo renumbering");
            }
        }
        for (_, from, temporary) in parked {
            if let Err(undo) = move_file(temporary, from) {
                tracing::warn!(%undo, path = %temporary.display(), "couldn't undo renumbering");
            }
        }
    };
    for r in &plan.renumber {
        let step = resolve(root, &r.from).and_then(|from| {
            let temporary = from.with_extension(format!(
                "{}.delune-renumber",
                from.extension().and_then(|e| e.to_str()).unwrap_or("audio")
            ));
            move_file(&from, &temporary)?;
            Ok((from, temporary))
        });
        match step {
            Ok((from, temporary)) => parked.push((r, from, temporary)),
            Err(error) => {
                undo_renames(&parked, &[]);
                return Err(error);
            }
        }
    }
    while let Some((r, from, temporary)) = parked.pop() {
        let step = resolve(root, &r.to).and_then(|to| {
            move_file(&temporary, &to)?;
            Ok(to)
        });
        match step {
            Ok(to) => {
                let tags = crate::extras::AlbumTags { track: Some(r.track), ..Default::default() };
                if let Err(error) = crate::extras::write_album_tags(&to, &tags) {
                    tracing::warn!(%error, path = %to.display(), "couldn't write the new track number");
                }
                renamed.push((r, from, to));
            }
            Err(error) => {
                parked.push((r, from, temporary));
                undo_renames(&parked, &renamed);
                return Err(error);
            }
        }
    }

    // Lower-quality copies step aside into the trash before their replacements arrive.
    let batch = crate::trash::batch_name();
    let trashed = match trash_replaced(plan, root, &batch) {
        Ok(trashed) => trashed,
        Err(error) => {
            undo_renames(&[], &renamed);
            return Err(error);
        }
    };
    let undo_trash = |trashed: bool| {
        if trashed && let Err(undo) = crate::trash::restore(root, &batch) {
            tracing::warn!(%undo, "couldn't put replaced tracks back");
        }
    };

    let mut imported = Vec::with_capacity(plan.tracks.len());
    let mut arrived: Vec<(&PlannedFile, PathBuf, crate::extras::AlbumTags)> = Vec::new();
    for track in plan.tracks.iter().filter(|t| !t.skip) {
        let moved = resolve(root, &track.destination).and_then(|destination| {
            move_file(&track.source, &destination)?;
            Ok(destination)
        });
        match moved {
            Ok(destination) => {
                let own = crate::album_tags::read(&destination).map_or_else(
                    |_| crate::extras::AlbumTags::default(),
                    |r| crate::extras::AlbumTags { track: r.track, disc: r.disc, track_total: r.track_total },
                );
                if let Err(error) = crate::extras::write_album_tags(&destination, &track_numbers(plan, &track.fields)) {
                    tracing::warn!(%error, path = %destination.display(), "couldn't number an added track");
                }
                imported.push(destination.clone());
                arrived.push((track, destination, own));
            }
            Err(error) => {
                // Half an album in the library would block importing it again; put back
                // what already moved so the next try starts clean.
                let left = put_back(root, &arrived);
                undo_trash(trashed);
                undo_renames(&[], &renamed);
                return Err(failed(error, left));
            }
        }
    }
    // One album, one set of album tags: or nothing stays.
    if let Err(reason) = settle_album(plan, root, &imported) {
        let left = put_back(root, &arrived);
        undo_trash(trashed);
        undo_renames(&[], &renamed);
        return Err(failed(ImportError::Album(reason), left));
    }
    if let Some((image, relative)) = &plan.cover {
        let destination = resolve(root, relative)?;
        if !destination.exists() {
            move_file(image, &destination)?;
        }
    }
    Ok(imported)
}

/// Move the files `plan` replaces into trash batch `batch`. Whether anything moved; on
/// failure, what moved is put back.
fn trash_replaced(plan: &Plan, root: &Path, batch: &str) -> Result<bool, ImportError> {
    let mut trashed = false;
    for replaced in plan.tracks.iter().filter(|t| !t.skip).filter_map(|t| t.replaces.as_ref()) {
        if !resolve(root, &replaced.file)?.exists() {
            continue;
        }
        if !trashed {
            let folder = replaced.file.rsplit_once('/').map_or(replaced.file.as_str(), |(d, _)| d);
            crate::trash::describe(root, batch, &format!("Replaced by better copies in {folder}"));
        }
        trashed = true;
        if let Err(source) = crate::trash::put(root, &replaced.file, batch) {
            let _ = crate::trash::restore(root, batch);
            return Err(ImportError::Io { path: root.join(&replaced.file), source });
        }
    }
    Ok(trashed)
}

fn move_file(from: &Path, to: &Path) -> Result<(), ImportError> {
    let io_err = |source| ImportError::Io { path: from.to_owned(), source };
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        // Staging and library on different filesystems (a NAS mount): copy, sync, delete.
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            if let Err(e) = fs::copy(from, to).and_then(|_| fs::File::open(to)?.sync_all()) {
                // Don't leave a partial copy behind in the library.
                let _ = fs::remove_file(to);
                return Err(io_err(e));
            }
            fs::remove_file(from).map_err(io_err)
        }
        Err(e) => Err(io_err(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::Tags;
    use delune_core::{Codec, Quality};

    fn track(dir: &Path, name: &str, tags: Tags) -> StagedTrack {
        let path = dir.join(name);
        fs::write(&path, name).unwrap();
        StagedTrack {
            path,
            info: AudioInfo {
                quality: Quality::lossless(Codec::Flac, 24, 96_000),
                duration_secs: 300,
                channels: Some(2),
                tags,
            },
        }
    }

    fn tags(artist: &str, album: &str, title: &str, track: u32, disc: Option<u32>) -> Tags {
        Tags {
            artist: Some(artist.into()),
            album: Some(album.into()),
            title: Some(title.into()),
            track: Some(track),
            disc,
            year: Some(1997),
            ..Tags::default()
        }
    }

    fn template() -> Template {
        Template::parse("{album_artist}/{year} - {album}/{track} - {title}").unwrap()
    }

    #[test]
    fn plans_tagged_tracks_and_cover() {
        let staging = tempfile::tempdir().unwrap();
        let tracks = [
            track(staging.path(), "01.flac", tags("Radiohead", "OK Computer", "Airbag", 1, None)),
            track(staging.path(), "02.flac", tags("Radiohead", "OK Computer", "Paranoid Android", 2, None)),
        ];
        let cover = staging.path().join("folder.jpg");
        fs::write(&cover, "jpg").unwrap();
        let plan = plan(
            &tracks,
            std::slice::from_ref(&cover),
            &ReleaseContext::default(),
            &template(),
            &NamingOptions::default(),
        );
        let destinations: Vec<_> = plan.tracks.iter().map(|t| t.destination.as_str()).collect();
        assert_eq!(
            destinations,
            [
                "Radiohead/1997 - OK Computer/01 - Airbag.flac",
                "Radiohead/1997 - OK Computer/02 - Paranoid Android.flac"
            ]
        );
        assert_eq!(plan.cover, Some((cover, "Radiohead/1997 - OK Computer/cover.jpg".into())));
        assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
    }

    #[test]
    fn untagged_files_fall_back_to_context_and_names() {
        let staging = tempfile::tempdir().unwrap();
        let tracks = [
            track(staging.path(), "A1. Sixtyniner.flac", Tags::default()),
            track(staging.path(), "03 - Iced Cooly.flac", Tags::default()),
        ];
        let context = ReleaseContext {
            artist: Some("Boards of Canada".into()),
            album: "Twoism".into(),
            source: "Soulseek".into(),
            ..ReleaseContext::default()
        };
        let t = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let plan = plan(&tracks, &[], &context, &t, &NamingOptions::default());
        let destinations: Vec<_> = plan.tracks.iter().map(|t| t.destination.as_str()).collect();
        assert_eq!(
            destinations,
            ["Boards of Canada/Twoism/01 - Sixtyniner.flac", "Boards of Canada/Twoism/03 - Iced Cooly.flac"]
        );
        assert_eq!(plan.warnings.len(), 1, "missing titles are reported");
    }

    #[test]
    fn gaps_fill_the_existing_album_and_follow_its_new_order() {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let album_dir = root.path().join("Fred again..").join("USB");
        fs::create_dir_all(&album_dir).unwrap();
        // In the library: "Kyle" was 1 and "Jungle" 2; the artist has since put a new track first
        // and swapped those two.
        fs::write(album_dir.join("01 - Kyle.flac"), "kyle").unwrap();
        fs::write(album_dir.join("02 - Jungle.flac"), "jungle").unwrap();
        let existing = merge::find_existing(
            root.path(),
            &Template::parse("{album_artist}/{album}/{track} - {title}").unwrap(),
            &NamingOptions::default(),
            "Fred again..",
            "USB",
            None,
            None,
        )
        .unwrap();
        let tracklist = ["Lights Burn Dimmer", "Kyle", "Jungle"]
            .iter()
            .enumerate()
            .map(|(i, t)| ListedTrack { position: u32::try_from(i + 1).unwrap(), title: (*t).into() })
            .rev()
            .collect::<Vec<_>>();
        // Swap the listing so Jungle is 2 and Kyle 3.
        let tracklist: Vec<ListedTrack> = tracklist
            .into_iter()
            .map(|t| match t.title.as_str() {
                "Kyle" => ListedTrack { position: 3, ..t },
                "Jungle" => ListedTrack { position: 2, ..t },
                _ => t,
            })
            .collect();
        // The download is tagged differently: another album name, and its own numbering.
        let tracks = [track(
            staging.path(),
            "07 Lights Burn Dimmer.flac",
            tags("Fred again", "USB (2022)", "Lights Burn Dimmer", 7, None),
        )];
        let context = ReleaseContext {
            artist: Some("Fred again".into()),
            album: "USB (2022)".into(),
            source: "Soulseek".into(),
            existing: Some(existing),
            tracklist,
            target: false,
            after: false,
        };
        let t = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let plan = plan(&tracks, &[], &context, &t, &NamingOptions::default());
        assert_eq!(plan.tracks[0].destination, "Fred again../USB/01 - Lights Burn Dimmer.flac");
        assert_eq!(plan.tracks[0].fields.album, "USB");
        assert_eq!(plan.tracks[0].fields.album_artist, "Fred again..");
        assert!(plan.retag);
        let moves: Vec<(&str, &str)> = plan.renumber.iter().map(|r| (r.from.as_str(), r.to.as_str())).collect();
        assert_eq!(
            moves,
            [("Fred again../USB/01 - Kyle.flac", "Fred again../USB/03 - Kyle.flac")],
            "Jungle keeps number 2; only Kyle moves"
        );

        // The new track takes 01, which Kyle is leaving.
        assert!(conflicts(&plan, root.path()).unwrap().is_empty());
        execute(&plan, root.path()).unwrap();
        let mut names: Vec<String> =
            fs::read_dir(&album_dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["01 - Lights Burn Dimmer.flac", "02 - Jungle.flac", "03 - Kyle.flac"]);
        assert_eq!(fs::read_to_string(album_dir.join("03 - Kyle.flac")).unwrap(), "kyle");
    }

    #[test]
    fn swapped_numbers_rename_cleanly_and_failures_put_everything_back() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("A/B");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("01 - One.flac"), "one").unwrap();
        fs::write(dir.join("02 - Two.flac"), "two").unwrap();
        let swap = |from: &str, to: &str, track| Renumber {
            from: format!("A/B/{from}"),
            to: format!("A/B/{to}"),
            track,
            old_track: None,
        };
        let mut plan = Plan {
            tracks: vec![],
            cover: None,
            warnings: vec![],
            renumber: vec![swap("01 - One.flac", "02 - One.flac", 2), swap("02 - Two.flac", "01 - Two.flac", 1)],
            retag: true,
            joins_target: false,
            crowded: false,
            track_total: None,
        };
        assert!(conflicts(&plan, root.path()).unwrap().is_empty(), "swaps don't conflict with themselves");
        execute(&plan, root.path()).unwrap();
        assert_eq!(fs::read_to_string(dir.join("02 - One.flac")).unwrap(), "one");
        assert_eq!(fs::read_to_string(dir.join("01 - Two.flac")).unwrap(), "two");

        // A new track whose source is missing fails the import; the renames are undone.
        plan.renumber = vec![swap("02 - One.flac", "03 - One.flac", 3)];
        plan.tracks = vec![PlannedFile {
            source: root.path().join("missing.flac"),
            destination: "A/B/02 - New.flac".into(),
            fields: TrackFields::default(),
            replaces: None,
            skip: false,
        }];
        assert!(execute(&plan, root.path()).is_err());
        assert_eq!(fs::read_to_string(dir.join("02 - One.flac")).unwrap(), "one", "put back");
        assert!(!dir.join("03 - One.flac").exists());

        // Taking a name another track is moving to is a conflict.
        plan.tracks[0].destination = "A/B/03 - One.flac".into();
        assert_eq!(conflicts(&plan, root.path()).unwrap().len(), 1);
    }

    #[test]
    fn album_names_lose_rip_details() {
        assert_eq!(clean_album("[1995] Twoism [96khz vinyl rip]"), "Twoism");
        assert_eq!(clean_album("OK Computer (Collector's Edition)"), "OK Computer (Collector's Edition)");
        assert_eq!(clean_album("Kid A (2000) [FLAC 24-96]"), "Kid A");
        assert_eq!(clean_album("[FLAC]"), "[FLAC]");
        assert_eq!(clean_album("Kid A [CD2]"), "Kid A [CD2]");
        assert_eq!(clean_album("Kid A (CD 1 of 2) [FLAC]"), "Kid A (CD 1 of 2)");
    }

    /// The album tag a download names is the album's name: a disc or a note at its end is
    /// never cut off on import, and a title that only ends like one keeps it whole.
    #[test]
    fn import_keeps_the_album_name_it_was_given() {
        let staging = tempfile::tempdir().unwrap();
        let t = Template::parse("{album}/{track}").unwrap();
        for album in [
            "Magnum Opus",
            "The Disc Two",
            "CHARLOTTE'S WEB",
            "Live at Studio 24-96",
            "Chiptunes 8bit",
            "Glass Hours CD2",
            "Glass Hours FLAC",
        ] {
            let tracks = [track(staging.path(), &format!("{album}.flac"), tags("A", album, "One", 1, None))];
            let plan = plan(&tracks, &[], &ReleaseContext::default(), &t, &NamingOptions::default());
            assert_eq!(plan.tracks[0].fields.album, album);
        }
    }

    /// The disc an album's name says counts only where no tag says more than disc 1, and
    /// never puts two tracks at one place.
    #[test]
    fn a_disc_in_the_album_name_never_overrides_disc_tags() {
        let staging = tempfile::tempdir().unwrap();
        let t = Template::parse("{track}").unwrap();
        let discs = |specs: &[(&str, u32, Option<u32>)]| {
            let tracks: Vec<StagedTrack> = specs
                .iter()
                .enumerate()
                .map(|(i, (album, n, disc))| {
                    track(staging.path(), &format!("{i}.flac"), tags("A", album, &format!("Song {i}"), *n, *disc))
                })
                .collect();
            plan(&tracks, &[], &ReleaseContext::default(), &t, &NamingOptions::default())
                .tracks
                .iter()
                .map(|p| p.fields.disc)
                .collect::<Vec<_>>()
        };
        // Tagged right, named for disc 1: the tags stand.
        let tagged = [
            ("Glass Hours CD1", 1, Some(1)),
            ("Glass Hours CD1", 2, Some(1)),
            ("Glass Hours CD1", 1, Some(2)),
            ("Glass Hours CD1", 2, Some(2)),
        ];
        assert_eq!(discs(&tagged), [1, 1, 2, 2]);
        let named_two = tagged.map(|(_, n, d)| ("Glass Hours CD2", n, d));
        assert_eq!(discs(&named_two), [1, 1, 2, 2]);
        // Each disc of a rip tagged disc 1, or not at all: the name says which.
        assert_eq!(discs(&[("Glass Hours CD2", 1, Some(1)), ("Glass Hours CD2", 2, None)]), [2, 2]);
        assert_eq!(discs(&[("Glass Hours CD1", 1, None), ("Glass Hours CD2", 1, None)]), [1, 2]);
        // Two songs would take one place: the tags stand.
        assert_eq!(discs(&[("Glass Hours CD2", 1, None), ("Glass Hours CD2", 1, None)]), [1, 1]);
        assert_eq!(discs(&[("Glass Hours", 1, None), ("Glass Hours CD2", 1, None)]), [1, 2]);
    }

    #[test]
    fn multi_disc_numbering() {
        let staging = tempfile::tempdir().unwrap();
        let tracks = [
            track(staging.path(), "1.flac", tags("A", "B", "One", 1, Some(1))),
            track(staging.path(), "2.flac", tags("A", "B", "Two", 2, Some(1))),
            track(staging.path(), "3.flac", tags("A", "B", "Three", 1, Some(2))),
        ];
        let t = Template::parse("{track}").unwrap();
        let continuous = NamingOptions { multi_disc: crate::naming::MultiDisc::Continuous, ..NamingOptions::default() };
        let names = |options: &NamingOptions| {
            plan(&tracks, &[], &ReleaseContext::default(), &t, options)
                .tracks
                .into_iter()
                .map(|p| p.destination)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&NamingOptions::default()), ["1-01.flac", "1-02.flac", "2-01.flac"]);
        assert_eq!(names(&continuous), ["01.flac", "02.flac", "03.flac"]);
    }

    #[test]
    fn duplicate_names_are_kept_apart() {
        let staging = tempfile::tempdir().unwrap();
        let tracks = [
            track(staging.path(), "a.flac", tags("A", "B", "Same", 1, None)),
            track(staging.path(), "b.flac", tags("A", "B", "Same", 1, None)),
        ];
        let plan = plan(
            &tracks,
            &[],
            &ReleaseContext::default(),
            &Template::parse("{title}").unwrap(),
            &NamingOptions::default(),
        );
        assert_eq!(plan.tracks[1].destination, "Same (2).flac");
        assert!(plan.warnings.iter().any(|w| w.contains("same name")));
    }

    #[test]
    fn execute_moves_files_and_refuses_conflicts() {
        let staging = tempfile::tempdir().unwrap();
        let library = tempfile::tempdir().unwrap();
        let tracks = [track(staging.path(), "01.flac", tags("A", "B", "One", 1, None))];
        let plan = plan(&tracks, &[], &ReleaseContext::default(), &template(), &NamingOptions::default());

        let imported = execute(&plan, library.path()).unwrap();
        assert_eq!(imported, [library.path().join("A/1997 - B/01 - One.flac")]);
        assert_eq!(fs::read_to_string(&imported[0]).unwrap(), "01.flac");
        assert!(!tracks[0].path.exists(), "moved, not copied");

        // Same plan again: the destination exists now, so nothing may move.
        fs::write(&tracks[0].path, "again").unwrap();
        assert!(matches!(execute(&plan, library.path()), Err(ImportError::Conflicts(c)) if c.len() == 1));
        assert!(tracks[0].path.exists());
    }

    #[test]
    fn files_an_undo_cant_put_back_are_named_and_listed_to_undo() {
        let staging = tempfile::tempdir().unwrap();
        let library = tempfile::tempdir().unwrap();
        // Its staging folder is gone, a file in its place: it can't go back.
        fs::write(staging.path().join("rest"), "not a folder").unwrap();
        let destination = library.path().join("A/B/01.flac");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, "one").unwrap();
        let planned = PlannedFile {
            source: staging.path().join("rest/01.flac"),
            destination: "A/B/01.flac".into(),
            fields: TrackFields::default(),
            replaces: None,
            skip: false,
        };
        let left = put_back(library.path(), &[(&planned, destination.clone(), crate::extras::AlbumTags::default())]);
        assert_eq!(left, ["A/B/01.flac"]);
        assert!(destination.exists());
        let error = failed(ImportError::Album("These tracks are another edition".into()), left);
        assert!(matches!(&error, ImportError::HalfDone { left, .. } if left == &["A/B/01.flac"]));
        assert!(error.to_string().contains("A/B/01.flac"), "{error}");
        let batches = crate::trash::batches(library.path());
        assert!(
            batches
                .iter()
                .any(|b| b.label.as_deref() == Some("Part of an import that couldn't be put back")
                    && !b.changes.is_empty()),
            "{batches:?}"
        );
    }

    #[test]
    fn a_failed_import_puts_back_what_moved() {
        let staging = tempfile::tempdir().unwrap();
        let library = tempfile::tempdir().unwrap();
        let first = staging.path().join("01.flac");
        fs::write(&first, "one").unwrap();
        let file = |source: PathBuf, destination: &str| PlannedFile {
            source,
            destination: destination.into(),
            fields: TrackFields::default(),
            replaces: None,
            skip: false,
        };
        let plan = Plan {
            tracks: vec![
                file(first.clone(), "A/B/01.flac"),
                // Vanished from staging: this move fails after the first succeeded.
                file(staging.path().join("02.flac"), "A/B/02.flac"),
            ],
            cover: None,
            warnings: vec![],
            renumber: vec![],
            retag: false,
            joins_target: false,
            crowded: false,
            track_total: None,
        };
        assert!(matches!(execute(&plan, library.path()), Err(ImportError::Io { .. })));
        assert_eq!(fs::read_to_string(&first).unwrap(), "one", "the first track is back in staging");
        assert!(!library.path().join("A/B/01.flac").exists());
    }

    #[test]
    fn refuses_destinations_outside_the_library() {
        let library = tempfile::tempdir().unwrap();
        let evil = Plan {
            tracks: vec![PlannedFile {
                source: PathBuf::from("x"),
                destination: "../escape.flac".into(),
                fields: TrackFields::default(),
                replaces: None,
                skip: false,
            }],
            cover: None,
            warnings: vec![],
            renumber: vec![],
            retag: false,
            joins_target: false,
            crowded: false,
            track_total: None,
        };
        assert!(matches!(execute(&evil, library.path()), Err(ImportError::UnsafeDestination(_))));
        let absolute =
            Plan { tracks: vec![PlannedFile { destination: "/etc/passwd".into(), ..evil.tracks[0].clone() }], ..evil };
        assert!(matches!(execute(&absolute, library.path()), Err(ImportError::UnsafeDestination(_))));
    }

    /// A real (silent) FLAC in staging, tagged as given, ready to plan.
    fn staged_flac(dir: &Path, name: &str, comments: &[(&str, &str)]) -> StagedTrack {
        let path = dir.join(name);
        crate::album_tags::tests::flac(&path, comments);
        StagedTrack { path: path.clone(), info: crate::inspect::inspect(&path).unwrap() }
    }

    /// One downloaded copy whose tracks disagree on year, date, MusicBrainz id and album
    /// artist goes in as one album with one set of album tags.
    #[test]
    fn a_disagreeing_download_goes_in_as_one_album() {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let album = ("ALBUM", "Wish You Were Here 50 [Explicit]");
        let tracks = [
            staged_flac(
                staging.path(),
                "01.flac",
                &[
                    album,
                    ("TITLE", "Shine On"),
                    ("TRACKNUMBER", "1"),
                    ("ALBUMARTIST", "Pink Floyd"),
                    ("DATE", "2025"),
                    ("YEAR", "2025"),
                ],
            ),
            staged_flac(
                staging.path(),
                "02.flac",
                &[
                    album,
                    ("TITLE", "Welcome to the Machine"),
                    ("TRACKNUMBER", "2"),
                    ("ALBUMARTIST", "Pink Floyd"),
                    ("DATE", "2025"),
                    ("YEAR", "2025"),
                ],
            ),
            staged_flac(
                staging.path(),
                "03.flac",
                &[
                    album,
                    ("TITLE", "Have a Cigar"),
                    ("TRACKNUMBER", "3"),
                    ("ALBUMARTIST", "Pink Floyd"),
                    ("DATE", "2011"),
                    ("YEAR", "2011"),
                    ("MUSICBRAINZ_ALBUMID", "x"),
                ],
            ),
            staged_flac(
                staging.path(),
                "04.flac",
                &[
                    album,
                    ("TITLE", "Wish You Were Here"),
                    ("TRACKNUMBER", "4"),
                    ("ALBUMARTIST", "Pink Floyd; Roger Waters"),
                    ("DATE", "2025"),
                ],
            ),
        ];
        let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let plan = plan(&tracks, &[], &ReleaseContext::default(), &template, &NamingOptions::default());
        let imported = execute(&plan, root.path()).unwrap();
        assert_eq!(imported.len(), 4);
        let dir = imported[0].parent().unwrap();
        assert_eq!(crate::album_tags::albums_in(dir).len(), 1, "one album in Navidrome");
        let read = crate::album_tags::read(&imported[2]).unwrap();
        assert_eq!(read.values[&crate::album_tags::Field::Year], ["2025"]);
        assert!(!read.values.contains_key(&crate::album_tags::Field::ReleaseId));
        assert_eq!(read.values[&crate::album_tags::Field::DiscTotal], ["1"]);
    }

    /// Tracks meant for a new album never land in a folder that holds another one.
    #[test]
    fn an_import_into_another_albums_folder_is_refused_and_undone() {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let there = root.path().join("Pink Floyd/Wish You Were Here");
        crate::album_tags::tests::flac(
            &there.join("01 - Shine On.flac"),
            &[
                ("ALBUM", "Wish You Were Here"),
                ("ALBUMARTIST", "Pink Floyd"),
                ("DATE", "2011"),
                ("MUSICBRAINZ_ALBUMID", "a2011"),
            ],
        );
        let tracks = [staged_flac(
            staging.path(),
            "02.flac",
            &[
                ("ALBUM", "Wish You Were Here"),
                ("ALBUMARTIST", "Pink Floyd"),
                ("TITLE", "Welcome to the Machine"),
                ("TRACKNUMBER", "2"),
                ("DATE", "2025"),
                ("MUSICBRAINZ_ALBUMID", "b2025"),
            ],
        )];
        let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let plan = plan(&tracks, &[], &ReleaseContext::default(), &template, &NamingOptions::default());
        let error = execute(&plan, root.path()).unwrap_err();
        assert!(
            matches!(&error, ImportError::Album(reason) if reason.contains("already holds another album")),
            "{error}"
        );
        assert!(staging.path().join("02.flac").exists(), "the track went back to staging");
        assert_eq!(crate::album_tags::audio_in(&there).len(), 1);
    }

    #[test]
    fn better_copies_replace_old_ones_and_others_stay_out() {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let album_dir = root.path().join("Fred again..").join("USB");
        fs::create_dir_all(&album_dir).unwrap();
        fs::write(album_dir.join("01 - Kyle.mp3"), "old kyle").unwrap();
        fs::write(album_dir.join("01 - Kyle.lrc"), "lyrics").unwrap();
        fs::write(album_dir.join("02 - Jungle.flac"), "good jungle").unwrap();
        let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let mut existing =
            merge::find_existing(root.path(), &template, &NamingOptions::default(), "Fred again..", "USB", None, None)
                .unwrap();
        // inspect() can't read these stand-in files; give them their qualities.
        for t in &mut existing.tracks {
            t.quality = Some(if Path::new(&t.file).extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3")) {
                Quality::lossy(Codec::Mp3, 320)
            } else {
                Quality::lossless(Codec::Flac, 24, 96_000)
            });
        }
        let tracks = [
            track(staging.path(), "01 Kyle.flac", tags("Fred again..", "USB", "Kyle", 1, None)),
            track(staging.path(), "02 Jungle.flac", tags("Fred again..", "USB", "Jungle", 2, None)),
        ];
        let context = ReleaseContext {
            artist: Some("Fred again..".into()),
            album: "USB".into(),
            source: "Soulseek".into(),
            existing: Some(existing),
            tracklist: Vec::new(),
            target: false,
            after: false,
        };
        let plan = plan(&tracks, &[], &context, &template, &NamingOptions::default());
        assert_eq!(plan.tracks[0].replaces.as_ref().map(|r| r.file.as_str()), Some("Fred again../USB/01 - Kyle.mp3"));
        assert!(!plan.tracks[0].skip);
        assert!(plan.tracks[1].skip, "the library's copy is as good");
        assert!(
            conflicts(&plan, root.path()).unwrap().is_empty(),
            "the skipped track's name is taken, but it doesn't matter"
        );

        let imported = execute(&plan, root.path()).unwrap();
        assert_eq!(imported, [root.path().join("Fred again../USB/01 - Kyle.flac")]);
        assert!(!album_dir.join("01 - Kyle.mp3").exists() && !album_dir.join("01 - Kyle.lrc").exists());
        assert_eq!(fs::read_to_string(album_dir.join("02 - Jungle.flac")).unwrap(), "good jungle");
        let trash = root.path().join(crate::trash::DIR);
        let batch = fs::read_dir(&trash).unwrap().flatten().find(|e| e.path().is_dir()).unwrap().file_name();
        let mut kept = crate::trash::contents(root.path(), &batch.to_string_lossy());
        kept.sort();
        assert_eq!(kept, ["Fred again../USB/01 - Kyle.lrc", "Fred again../USB/01 - Kyle.mp3"]);
        assert!(tracks[1].path.exists(), "a skipped file stays in staging");
    }

    /// The library's "Dizzy Up the Girl": six tracks, one set of album tags.
    fn dizzy_in_library(root: &Path) -> PathBuf {
        let dir = root.join("Goo Goo Dolls/Dizzy Up the Girl");
        for (n, title) in
            ["Dizzy", "Slide", "Broadway", "January Friend", "Black Balloon", "Bullet Proof"].iter().enumerate()
        {
            crate::album_tags::tests::flac(
                &dir.join(format!("0{} - {title}.flac", n + 1)),
                &[
                    ("ALBUM", "Dizzy Up the Girl"),
                    ("ALBUMARTIST", "Goo Goo Dolls"),
                    ("ARTIST", "Goo Goo Dolls"),
                    ("TITLE", title),
                    ("TRACKNUMBER", &(n + 1).to_string()),
                    ("DATE", "1998"),
                    ("YEAR", "1998"),
                    ("MUSICBRAINZ_ALBUMID", "11111111-aaaa-4aaa-8aaa-111111111111"),
                ],
            );
        }
        dir
    }

    /// The release's tracklist, which numbers the songs that fill it in.
    fn dizzy_tracklist() -> Vec<ListedTrack> {
        [
            "Dizzy",
            "Slide",
            "Broadway",
            "January Friend",
            "Black Balloon",
            "Bullet Proof",
            "Amigone",
            "All Eyes on Me",
            "Full Forever",
            "Acoustic #3",
            "Iris",
            "Extra Pale",
            "Hate This Place",
        ]
        .iter()
        .zip(1..)
        .map(|(title, position)| ListedTrack { position, title: (*title).into() })
        .collect()
    }

    /// The songs that were missing, as another copy tags them: `(album, album artist,
    /// date, release id)` differ from the library's in the way the case says.
    fn dizzy_missing(staging: &Path, album: Copy) -> Vec<StagedTrack> {
        let (name, album_artist, date, release) = album;
        [("Amigone", 7), ("Iris", 11)]
            .iter()
            .map(|(title, number)| {
                let mut tags = vec![
                    ("ALBUM", name),
                    ("ALBUMARTIST", album_artist),
                    ("ARTIST", "The Goo Goo Dolls"),
                    ("TITLE", *title),
                    ("DATE", date),
                    ("YEAR", &date[..4]),
                ];
                let number = number.to_string();
                // Their own numbers are off: the tracklist's win.
                tags.push(("TRACKNUMBER", if *title == "Iris" { "3" } else { &number }));
                if let Some(release) = release {
                    tags.push(("MUSICBRAINZ_ALBUMID", release));
                }
                staged_flac(staging, &format!("{title}.flac"), &tags)
            })
            .collect()
    }

    /// The edition the staged tracks name, as the server reads it.
    fn staged_edition(tracks: &[StagedTrack]) -> merge::Edition {
        let reads: Vec<crate::album_tags::Read> =
            tracks.iter().map(|t| crate::album_tags::read(&t.path).unwrap()).collect();
        merge::Edition::of(&crate::album_tags::reference(&reads), None).unwrap()
    }

    /// A copy's album, album artist, date and release id.
    type Copy = (&'static str, &'static str, &'static str, Option<&'static str>);

    /// Each way another copy of the album differs from the library's.
    const DIZZY_COPIES: [(&str, Copy); 4] = [
        ("another year", ("Dizzy Up the Girl", "Goo Goo Dolls", "2008-04-01", None)),
        (
            "another release id",
            ("Dizzy Up the Girl", "Goo Goo Dolls", "1998-09-22", Some("22222222-bbbb-4bbb-8bbb-222222222222")),
        ),
        ("other punctuation", ("Dizzy Up The Girl!", "Goo Goo Dolls", "1998", None)),
        ("\"The\" in the artist", ("Dizzy Up the Girl", "The Goo Goo Dolls", "1998", None)),
    ];

    /// What Aidan saw: songs added to "Dizzy Up the Girl" from a copy that names
    /// another edition didn't find the library's album, so they'd start a second one.
    #[test]
    fn missing_songs_from_another_edition_dont_find_the_album_by_their_own_tags() {
        for (case, copy) in DIZZY_COPIES {
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            dizzy_in_library(root.path());
            let tracks = dizzy_missing(staging.path(), copy);
            let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
            let found = merge::find_existing(
                root.path(),
                &template,
                &NamingOptions::default(),
                "Goo Goo Dolls",
                "Dizzy Up the Girl",
                Some(1998),
                Some(&staged_edition(&tracks)),
            );
            // Punctuation and "The" alone make no new edition; another year or release
            // id does, so only a target joins those.
            let edition = case.starts_with("another");
            assert_eq!(found.is_none(), edition, "{case}");
        }
    }

    /// Aimed at the library's album, the missing songs join it: one folder, one set of
    /// album tags, so one album in Navidrome, numbered by the tracklist. Each keeps its
    /// own title and track artist.
    #[test]
    fn missing_songs_aimed_at_an_album_join_it_whatever_edition_they_name() {
        use crate::album_tags::Field;
        for (case, copy) in DIZZY_COPIES {
            let root = tempfile::tempdir().unwrap();
            let staging = tempfile::tempdir().unwrap();
            let dir = dizzy_in_library(root.path());
            let tracks = dizzy_missing(staging.path(), copy);
            let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
            // The target: found by the library's own names, no edition asked for.
            let existing = merge::find_existing(
                root.path(),
                &template,
                &NamingOptions::default(),
                "Goo Goo Dolls",
                "Dizzy Up the Girl",
                Some(1998),
                None,
            )
            .unwrap();
            let context = ReleaseContext {
                artist: Some("The Goo Goo Dolls".into()),
                album: "Dizzy Up the Girl".into(),
                source: "Soulseek".into(),
                existing: Some(existing),
                tracklist: dizzy_tracklist(),
                target: true,
                after: false,
            };
            let plan = plan(&tracks, &[], &context, &template, &NamingOptions::default());
            assert!(plan.joins_target, "{case}");
            let imported = execute(&plan, root.path()).unwrap_or_else(|e| panic!("{case}: {e}"));
            assert_eq!(
                imported,
                [dir.join("07 - Amigone.flac"), dir.join("11 - Iris.flac")],
                "{case}: into the album's folder, numbered by the tracklist"
            );
            assert_eq!(crate::album_tags::albums_in(&dir).len(), 1, "{case}: one album in Navidrome");
            assert_eq!(crate::album_tags::audio_in(&dir).len(), 8, "{case}");
            let old = crate::album_tags::read(&dir.join("01 - Dizzy.flac")).unwrap();
            for file in &imported {
                let new = crate::album_tags::read(file).unwrap();
                for field in [Field::Album, Field::AlbumArtist, Field::Date, Field::Year, Field::ReleaseId] {
                    assert_eq!(new.values.get(&field), old.values.get(&field), "{case}: {field:?}");
                }
                let info = crate::inspect::inspect(file).unwrap();
                assert_eq!(info.tags.artist.as_deref(), Some("The Goo Goo Dolls"), "{case}: its own track artist");
                let title = file.file_stem().unwrap().to_str().unwrap().split_once(" - ").unwrap().1.to_owned();
                assert_eq!(info.tags.title.as_deref(), Some(title.as_str()), "{case}: its own title");
            }
        }
    }

    /// A remaster nobody aimed at the library's album stays an album of its own.
    #[test]
    fn an_untargeted_remaster_stays_separate() {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let dir = dizzy_in_library(root.path());
        let remaster = (
            "Dizzy Up the Girl (20th Anniversary Edition)",
            "Goo Goo Dolls",
            "2018",
            Some("33333333-cccc-4ccc-8ccc-3"),
        );
        let tracks = dizzy_missing(staging.path(), remaster);
        let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let found = merge::find_existing(
            root.path(),
            &template,
            &NamingOptions::default(),
            "Goo Goo Dolls",
            "Dizzy Up the Girl",
            Some(1998),
            Some(&staged_edition(&tracks)),
        );
        assert!(found.is_none(), "another edition doesn't join");
        let plan = plan(&tracks, &[], &ReleaseContext::default(), &template, &NamingOptions::default());
        assert!(!plan.joins_target);
        let imported = execute(&plan, root.path()).unwrap();
        let other = imported[0].parent().unwrap();
        assert_ne!(other, dir, "a folder of its own");
        assert_eq!(crate::album_tags::audio_in(&dir).len(), 6, "the library's album is untouched");
        let read = crate::album_tags::read(&imported[0]).unwrap();
        assert_eq!(read.values[&crate::album_tags::Field::ReleaseId], ["33333333-cccc-4ccc-8ccc-3"]);
    }

    /// Joining an album nobody aimed at still refuses tracks of another release.
    #[test]
    fn an_untargeted_join_still_refuses_another_release() {
        let root = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        dizzy_in_library(root.path());
        let copy = ("Dizzy Up the Girl", "Goo Goo Dolls", "1998", Some("22222222-bbbb-4bbb-8bbb-222222222222"));
        let tracks = dizzy_missing(staging.path(), copy);
        let template = Template::parse("{album_artist}/{album}/{track} - {title}").unwrap();
        let existing = merge::find_existing(
            root.path(),
            &template,
            &NamingOptions::default(),
            "Goo Goo Dolls",
            "Dizzy Up the Girl",
            None,
            None,
        );
        let context = ReleaseContext { existing, tracklist: dizzy_tracklist(), ..ReleaseContext::default() };
        let plan = plan(&tracks, &[], &context, &template, &NamingOptions::default());
        assert!(plan.retag && !plan.joins_target);
        let error = execute(&plan, root.path()).unwrap_err();
        assert!(matches!(&error, ImportError::Album(reason) if reason.contains("another edition")), "{error}");
    }
}
