//! Types shared by the HTTP API and its clients (TUI, web via generated TypeScript).
//!
//! Anything here is part of the public API contract: renaming a field is a
//! breaking change for every client.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::{EntityKind, Provider, Quality};

/// `GET /api/v1/health`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Health {
    pub name: String,
    pub version: String,
    /// The git commit the server was deployed from, when it knows.
    pub commit: Option<String>,
    pub status: HealthStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    Ok,
    Degraded,
}

/// `GET /api/v1/soulseek`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoulseekStatus {
    pub state: SoulseekState,
    /// The account delune logs in with, when configured.
    pub username: Option<String>,
    /// Human-readable detail for anything other than `online`.
    pub message: Option<String>,
    /// The address the Soulseek server sees delune at.
    #[serde(default)]
    pub public_ip: Option<String>,
    /// The port other users connect to, when delune is listening.
    #[serde(default)]
    pub listen_port: Option<u16>,
    /// Someone on the internet has connected to that port, so it's open.
    #[serde(default)]
    pub reachable: bool,
    #[serde(default = "PortMapping::off")]
    pub port_mapping: PortMapping,
}

/// Forwarding the Soulseek port on the router with UPnP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PortMapping {
    pub state: PortMappingState,
    /// The router's public address, once mapped.
    pub external_ip: Option<String>,
    /// Why it failed.
    pub message: Option<String>,
}

impl PortMapping {
    #[must_use]
    pub const fn off() -> Self {
        Self { state: PortMappingState::Off, external_ip: None, message: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum PortMappingState {
    Off,
    Mapped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SoulseekState {
    /// No Soulseek account configured.
    NotConfigured,
    Connecting,
    Online,
    Reconnecting,
    /// Won't reconnect without a restart (bad password, logged in elsewhere).
    Stopped,
}

/// Error body returned by every failing API route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApiError {
    /// Stable machine-readable code, e.g. `soulseek-not-configured`.
    pub code: String,
    /// What happened and what to do about it, written for the end user.
    pub message: String,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

/// One file inside a [`Candidate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CandidateFile {
    /// Full path as the peer shares it; what a download request names.
    pub path: String,
    pub name: String,
    pub size: u64,
    pub audio: bool,
    pub quality: Option<Quality>,
    pub quality_label: Option<String>,
    pub duration_secs: Option<u32>,
}

/// How downloads from one Soulseek user have gone before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PeerHistory {
    pub files_done: u32,
    pub files_failed: u32,
    pub bytes: u64,
    /// Bytes per second, over everything downloaded from them.
    pub average_speed: u64,
    /// Unix seconds.
    pub last_seen: u64,
}

/// A folder shared by one peer that looks like a release: the unit users choose
/// between in search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Candidate {
    /// Stable within a search: `username` + folder path.
    pub id: String,
    pub username: String,
    /// Full folder path as the peer shares it.
    pub folder: String,
    /// Display title, usually the album folder name.
    pub title: String,
    /// The folder above, usually the artist.
    pub parent: Option<String>,
    pub files: Vec<CandidateFile>,
    pub audio_files: u32,
    pub total_bytes: u64,
    /// Sum of audio durations, when every audio file reports one.
    pub duration_secs: Option<u32>,
    /// The *lowest* quality among the audio files: what you're guaranteed to get.
    pub quality: Option<Quality>,
    pub quality_label: Option<String>,
    /// [`Quality::rank`] of `quality`; 0 when unknown.
    pub quality_rank: u32,
    /// Audio files differ in codec, depth or rate.
    pub mixed_quality: bool,
    pub has_cover: bool,
    pub free_slot: bool,
    /// Bytes per second.
    pub avg_speed: u32,
    pub queue_length: u32,
    /// How downloading from this user has gone before, if delune has.
    #[serde(default)]
    pub peer: Option<PeerHistory>,
}

/// Broad quality band: hi-res, CD-quality lossless, lossy or unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum QualityTier {
    Unknown,
    Lossy,
    Lossless,
    HiRes,
}

impl QualityTier {
    #[must_use]
    pub fn of(quality: Option<Quality>) -> Self {
        match quality {
            None => Self::Unknown,
            Some(q) if !q.codec.is_lossless() => Self::Lossy,
            Some(q) if q.bit_depth.unwrap_or(16) > 16 || q.sample_rate.unwrap_or(44_100) > 48_000 => Self::HiRes,
            Some(_) => Self::Lossless,
        }
    }
}

/// What a full copy of the release looks like, for [`Candidate::compare_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullRelease {
    /// The release's own track count, from its tracklist (Deezer, MusicBrainz or a
    /// hunt). A copy is complete when it has at least that many tracks.
    Tracklist(u32),
    /// No tracklist: the median track count of the search. A copy is complete when it
    /// has about that many (60%), since the median itself is only a guess.
    Typical(u32),
}

impl FullRelease {
    /// The release's tracklist when it's known, otherwise the median of `results`.
    #[must_use]
    pub fn of(results: &[Candidate], release_tracks: Option<u32>) -> Self {
        match release_tracks.filter(|&n| n > 0) {
            Some(n) => Self::Tracklist(n),
            None => Self::Typical(Candidate::typical_tracks(results)),
        }
    }

    /// Tracks a full copy has.
    #[must_use]
    pub fn tracks(self) -> u32 {
        match self {
            Self::Tracklist(n) | Self::Typical(n) => n.max(1),
        }
    }

    /// Fewest tracks a copy needs to count as complete.
    #[must_use]
    pub fn needed(self) -> u32 {
        match self {
            Self::Tracklist(n) => n.max(1),
            Self::Typical(n) => (n * 6 / 10).max(1).min(n.max(1)),
        }
    }
}

impl Candidate {
    /// Whether this folder has about as many tracks as a full release in these
    /// results. `typical_tracks` is the median audio file count of the search; a
    /// folder with a single track from a ten-track album is a fragment.
    #[must_use]
    pub fn looks_complete(&self, typical_tracks: u32) -> bool {
        self.is_complete(FullRelease::Typical(typical_tracks))
    }

    /// Whether this folder has every track of `full` (bonus tracks are fine).
    #[must_use]
    pub fn is_complete(&self, full: FullRelease) -> bool {
        self.audio_files >= full.needed()
    }

    /// How many of a full release's tracks this folder has, capped at `typical_tracks`
    /// so a bonus-track edition doesn't outrank the standard one on count alone.
    #[must_use]
    pub fn coverage(&self, typical_tracks: u32) -> u32 {
        self.audio_files.min(typical_tracks.max(1))
    }

    /// [`Candidate::compare_with`] against the search's median track count, for when
    /// the release's tracklist isn't known.
    #[must_use]
    pub fn compare_in(a: &Self, b: &Self, typical_tracks: u32) -> Ordering {
        Self::compare_with(a, b, FullRelease::Typical(typical_tracks))
    }

    /// Default ordering within one search, the same everywhere results are ranked
    /// (server, web `compareBest`, iOS `SearchModel.comparator`, the TUI): full albums
    /// first, then the highest quality.
    ///
    /// 1. Complete folders over fragments, whatever their quality: a full 16-bit
    ///    FLAC album beats a 24-bit FLAC with 3 of its 12 tracks. Complete is judged
    ///    against the release's tracklist when it's known ([`FullRelease`]).
    /// 2. More of the release's tracks over fewer ([`Candidate::coverage`]).
    /// 3. Higher [`Quality::rank`]: hi-res over CD quality, then exact resolution;
    ///    any lossless over any lossy; unknown last.
    /// 4. Consistent quality over mixed.
    /// 5. People downloads have gone well from before, over strangers, over people
    ///    whose downloads mostly failed.
    /// 6. Whoever can start sending soonest and fastest.
    ///
    /// Ranking doesn't filter: hunts and auto-downloads still only take lossless
    /// ([`MinQuality::at_least_lossless`]).
    #[must_use]
    pub fn compare_with(a: &Self, b: &Self, full: FullRelease) -> Ordering {
        let tracks = full.tracks();
        b.is_complete(full)
            .cmp(&a.is_complete(full))
            .then(b.coverage(tracks).cmp(&a.coverage(tracks)))
            .then(b.quality_rank.cmp(&a.quality_rank))
            .then(a.mixed_quality.cmp(&b.mixed_quality))
            .then(b.track_record().cmp(&a.track_record()))
            .then(b.free_slot.cmp(&a.free_slot))
            .then(a.queue_length.cmp(&b.queue_length))
            .then(b.avg_speed.cmp(&a.avg_speed))
            .then(a.id.cmp(&b.id))
    }

    /// 2 for someone whose downloads have gone well, 0 for someone whose mostly
    /// failed, 1 otherwise (including strangers).
    fn track_record(&self) -> u8 {
        match &self.peer {
            Some(p) if p.files_failed > p.files_done => 0,
            Some(p) if p.files_done >= 3 && p.files_failed.saturating_mul(5) <= p.files_done => 2,
            _ => 1,
        }
    }

    /// Ordering without search context: every folder counts as complete.
    #[must_use]
    pub fn compare(a: &Self, b: &Self) -> Ordering {
        Self::compare_in(a, b, 1)
    }

    /// Median number of audio files across `results`, for [`Candidate::compare_in`].
    #[must_use]
    pub fn typical_tracks(results: &[Self]) -> u32 {
        let mut counts: Vec<u32> = results.iter().map(|c| c.audio_files).collect();
        if counts.is_empty() {
            return 1;
        }
        counts.sort_unstable();
        counts[counts.len() / 2].max(1)
    }

    /// Sort `results` best-first using the search's own typical track count.
    pub fn rank(results: &mut [Self]) {
        Self::rank_for(results, None);
    }

    /// Sort `results` best-first, judging completeness against the release's track
    /// count when it's known ([`ResolvedLink::release_tracks`]), else the median.
    pub fn rank_for(results: &mut [Self], release_tracks: Option<u32>) {
        let full = FullRelease::of(results, release_tracks);
        results.sort_by(|a, b| Self::compare_with(a, b, full));
    }
}

/// A file to download, as listed in a [`Candidate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestedFile {
    pub path: String,
    pub size: u64,
}

/// `POST /api/v1/downloads`: fetch these files from one folder of one peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DownloadJobRequest {
    pub username: String,
    pub folder: String,
    pub title: String,
    pub parent: Option<String>,
    pub files: Vec<RequestedFile>,
    /// The library album these files fill in (see [`TargetAlbum`]).
    #[serde(default)]
    pub target_album: Option<TargetAlbum>,
}

/// A library album a download adds songs to. Its new tracks join that album (its folder,
/// its album tags, its numbering) whatever edition their own tags name. Without one, a
/// download only joins an album that is the very same edition.
///
/// The server checks it when the download starts: the album must be in the library, and
/// only people who may download can aim at one. It then holds the library's own names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TargetAlbum {
    pub artist: String,
    pub album: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum JobStatus {
    /// Waiting for an earlier file or for the peer.
    Queued,
    Downloading,
    /// Every file arrived; waiting in the review inbox.
    Ready,
    /// Some files couldn't be downloaded. The rest are kept.
    Failed,
    Cancelled,
    /// Approved and moved into the library.
    Imported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ReviewState {
    /// Waiting for the download to finish.
    Waiting,
    /// Decoding and analysing the files.
    Checking,
    Ready,
    Failed,
}

/// One track as the review screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReviewTrack {
    pub file: String,
    /// Where it will go, relative to the library.
    pub destination: String,
    pub title: String,
    pub artist: String,
    pub track: u32,
    pub disc: u32,
    pub quality: Option<Quality>,
    pub quality_label: Option<String>,
    pub duration_secs: Option<u32>,
    /// Highest frequency with real content, for lossless files.
    pub cutoff_hz: Option<u32>,
    pub suspect_transcode: bool,
    /// What's wrong with this file, if anything, in plain language.
    pub problem: Option<String>,
    /// The quality of the library's copy this track replaces (which goes to the
    /// library's trash).
    #[serde(default)]
    pub replaces: Option<String>,
    /// The library already has this track at least as good; it won't be imported.
    #[serde(default)]
    pub skipped: bool,
}

/// `GET /api/v1/downloads/{id}/review`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReviewReport {
    pub album_artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub tracks: Vec<ReviewTrack>,
    /// Destination of the cover image, if one will be imported.
    pub cover: Option<String>,
    pub warnings: Vec<String>,
    /// Destinations that already exist in the library.
    pub conflicts: Vec<String>,
    /// The library folder delune imports into, when configured.
    pub library_dir: Option<String>,
    /// Why importing isn't possible right now, if it isn't.
    pub blocked_reason: Option<String>,
    /// What's wrong with it as an album, against the release's tracklist: missing
    /// tracks, tracks of the wrong length, mixed quality, files that won't play.
    /// Importing waits until someone accepts them.
    #[serde(default)]
    pub faults: Vec<String>,
    /// The library folder holding part of an album by this name these may be the rest
    /// of: joining them to it is someone's call (`POST /api/v1/downloads/{id}/join`).
    #[serde(default)]
    pub maybe_rest_of: Option<String>,
    /// Joining the album in `folder` would put two songs at one track, and nothing shows
    /// which come first: putting these after it numbers them `first` to `last`
    /// (`POST /api/v1/downloads/{id}/put-after`).
    #[serde(default)]
    pub put_after: Option<PutAfter>,
}

/// Where these tracks go when put after an album the library has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PutAfter {
    pub folder: String,
    pub first: u32,
    pub last: u32,
}

/// `POST /api/v1/downloads/{id}/import`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ImportResult {
    pub imported: u32,
    pub folder: String,
    pub scan_started: bool,
    /// Answered `202`: nothing is in yet. A library fix holds the library, and the
    /// download goes in once it's done (the job's `import_queued`).
    #[serde(default)]
    pub queued: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum FileStatus {
    Waiting,
    Connecting,
    /// In the peer's upload queue.
    Queued,
    Starting,
    Transferring,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct JobFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub status: FileStatus,
    pub bytes: u64,
    pub place_in_queue: Option<u32>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DownloadJob {
    pub id: String,
    pub username: String,
    pub folder: String,
    pub title: String,
    pub parent: Option<String>,
    /// Unix time in seconds.
    pub created_at: u64,
    pub status: JobStatus,
    pub files: Vec<JobFile>,
    pub bytes: u64,
    pub total_bytes: u64,
    pub review: ReviewState,
    /// Who started it. Jobs saved before accounts existed have none.
    #[serde(default)]
    pub requested_by: Option<String>,
    /// Once imported: the folder it went to (relative to the library) and when.
    #[serde(default)]
    pub imported_to: Option<String>,
    #[serde(default)]
    pub imported_at: Option<u64>,
    /// Jobs with a higher priority start first when only a few may download at once.
    #[serde(default)]
    pub priority: u64,
    /// While held back by the limit on downloads at once: its place in line, from 1.
    #[serde(default)]
    pub waiting_for_slot: Option<u32>,
    /// Why the job failed, when the files can't say (a fetch command that got nothing).
    #[serde(default)]
    pub error: Option<String>,
    /// The album hunt that started it, if one did.
    #[serde(default)]
    pub hunt_id: Option<String>,
    /// Someone looked at its album faults and wants it anyway.
    #[serde(default)]
    pub faults_accepted: bool,
    /// Someone said these songs are the rest of the album in this library folder.
    #[serde(default)]
    pub join_to: Option<String>,
    /// Someone said these songs go after the album in this library folder, numbered on
    /// from its last track.
    #[serde(default)]
    pub put_after: Option<String>,
    /// Someone asked for another copy and delune is searching for one in the
    /// background. If none turns up, this clears and `error` says why.
    #[serde(default)]
    pub finding_another: bool,
    /// The line the outside downloader said why in, when its fetch got nothing: the
    /// latest that reads like an error, never a timing or progress line, with anything
    /// secret hidden. `error` says what that means in plain words.
    #[serde(default)]
    pub last_line: Option<String>,
    /// The library album its tracks join, when it was started to fill one in.
    #[serde(default)]
    pub target_album: Option<TargetAlbum>,
    /// Someone asked to import it while a library fix held the library: it goes in as
    /// soon as the fix is done. Still `ready` until then.
    #[serde(default)]
    pub import_queued: bool,
    /// Why the last import that waited for a library fix didn't go in, until someone
    /// taps Import again.
    #[serde(default)]
    pub import_error: Option<String>,
}

impl DownloadJob {
    /// Recompute `status` and byte totals from the files. A fetch that's still running has
    /// none yet, and keeps its status.
    pub fn refresh(&mut self) {
        self.bytes = self.files.iter().map(|f| f.bytes).sum();
        self.total_bytes = self.files.iter().map(|f| f.size).sum();
        if matches!(self.status, JobStatus::Cancelled | JobStatus::Imported) || self.files.is_empty() {
            return;
        }
        let all = |pred: fn(FileStatus) -> bool| self.files.iter().all(|f| pred(f.status));
        let any = |pred: fn(FileStatus) -> bool| self.files.iter().any(|f| pred(f.status));
        self.status = if all(|s| s == FileStatus::Done) {
            JobStatus::Ready
        } else if all(|s| matches!(s, FileStatus::Done | FileStatus::Failed)) {
            JobStatus::Failed
        } else if any(|s| matches!(s, FileStatus::Transferring | FileStatus::Starting | FileStatus::Done)) {
            JobStatus::Downloading
        } else {
            JobStatus::Queued
        };
    }
}

/// What someone may do in delune. Admins (Navidrome admins) can do everything.
///
/// Older clients and stored records only know `manage`, which used to cover approving,
/// deleting, people and settings at once. It is still sent, as `settings || people`, and
/// a record that has only `manage: true` reads as every permission (see
/// [`PermissionsWire`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[allow(clippy::struct_excessive_bools, reason = "independent switches, shown as toggles")]
pub struct Permissions {
    /// Search Soulseek and open releases.
    pub search: bool,
    /// Start downloads. Everything downloaded still waits for review.
    pub download: bool,
    /// Import their own downloads even when imports need an admin's approval.
    pub skip_approval: bool,
    /// Ask for albums; someone who may approve them decides. Matters for people who
    /// can't download themselves.
    pub request: bool,
    /// Approve or decline requests, import or reject other people's downloads, and see
    /// everyone's downloads, hunts and requests.
    pub approve: bool,
    /// Delete or trash albums and tracks in the library, and cancel other people's
    /// downloads, hunts and wishlist items.
    pub delete: bool,
    /// Change other members' permissions and quotas and sign them out.
    pub people: bool,
    /// Change server settings: sharing, transfers, automation, naming, import options,
    /// connections, the external downloader and diagnostics.
    pub settings: bool,
    /// Use delune's Soulseek account directly: chat and the uploads view.
    pub soulseek: bool,
    /// Old clients' view: `settings || people`. Ignored when sent with the new fields.
    pub manage: bool,
}

/// [`Permissions`] as they arrive, before old records are read the new way.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[allow(clippy::struct_excessive_bools, reason = "mirrors Permissions")]
pub struct PermissionsWire {
    #[serde(default)]
    pub search: bool,
    #[serde(default)]
    pub download: bool,
    #[serde(default)]
    pub skip_approval: bool,
    #[serde(default = "yes")]
    pub request: bool,
    #[serde(default)]
    pub manage: bool,
    #[serde(default)]
    pub approve: Option<bool>,
    #[serde(default)]
    pub delete: Option<bool>,
    #[serde(default)]
    pub people: Option<bool>,
    #[serde(default)]
    pub settings: Option<bool>,
    #[serde(default)]
    pub soulseek: Option<bool>,
}

impl From<PermissionsWire> for Permissions {
    fn from(w: PermissionsWire) -> Self {
        let new_fields = [w.approve, w.delete, w.people, w.settings, w.soulseek];
        // A record from before the split: `manage` meant all of them.
        let old = new_fields.iter().all(Option::is_none);
        let all = old && w.manage;
        Self {
            search: w.search,
            download: w.download,
            skip_approval: w.skip_approval,
            request: w.request,
            approve: all || w.approve.unwrap_or(false),
            delete: all || w.delete.unwrap_or(false),
            people: all || w.people.unwrap_or(false),
            settings: all || w.settings.unwrap_or(false),
            soulseek: all || w.soulseek.unwrap_or(false),
            manage: false,
        }
        .normalised()
    }
}

impl<'de> Deserialize<'de> for Permissions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        PermissionsWire::deserialize(deserializer).map(Self::from)
    }
}

impl Permissions {
    pub const ALL: Self = Self {
        search: true,
        download: true,
        skip_approval: true,
        request: true,
        approve: true,
        delete: true,
        people: true,
        settings: true,
        soulseek: true,
        manage: true,
    };
    pub const NONE: Self = Self {
        search: false,
        download: false,
        skip_approval: false,
        request: false,
        approve: false,
        delete: false,
        people: false,
        settings: false,
        soulseek: false,
        manage: false,
    };
    /// What someone signing in for the first time gets, unless the server's member
    /// defaults say otherwise.
    pub const MEMBER: Self = Self { search: true, download: true, request: true, ..Self::NONE };

    /// The same permissions with `manage` worked out from the others.
    #[must_use]
    pub const fn normalised(mut self) -> Self {
        self.manage = self.settings || self.people;
        self
    }

    /// Each switch by name, in a fixed order, without `manage`.
    #[must_use]
    pub const fn flags(&self) -> [(&'static str, bool); 9] {
        [
            ("search", self.search),
            ("download", self.download),
            ("skip_approval", self.skip_approval),
            ("request", self.request),
            ("approve", self.approve),
            ("delete", self.delete),
            ("people", self.people),
            ("settings", self.settings),
            ("soulseek", self.soulseek),
        ]
    }

    /// Whether these hold every permission `other` holds (ignoring `manage`).
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        self.flags().iter().zip(other.flags()).all(|((_, mine), (_, theirs))| *mine || !theirs)
    }
}

/// A named set of permissions. Picking one sets the switches; any other combination
/// reads as [`Role::Custom`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// A Navidrome admin: everything, and only Navidrome changes it.
    Admin,
    /// Everything but server settings.
    Manager,
    /// Search, download and request.
    Member,
    /// Request only.
    Listener,
    Custom,
}

impl Role {
    /// The permissions a preset sets. `None` for [`Role::Custom`].
    #[must_use]
    pub const fn permissions(self) -> Option<Permissions> {
        match self {
            Self::Admin => Some(Permissions::ALL),
            Self::Manager => Some(
                Permissions {
                    search: true,
                    download: true,
                    skip_approval: true,
                    request: true,
                    approve: true,
                    delete: true,
                    people: true,
                    settings: false,
                    soulseek: true,
                    manage: false,
                }
                .normalised(),
            ),
            Self::Member => Some(Permissions::MEMBER),
            Self::Listener => Some(Permissions { request: true, ..Permissions::NONE }),
            Self::Custom => None,
        }
    }

    /// The role someone has, from whether they're an admin and what they may do.
    #[must_use]
    pub fn of(admin: bool, permissions: &Permissions) -> Self {
        if admin {
            return Self::Admin;
        }
        [Self::Manager, Self::Member, Self::Listener]
            .into_iter()
            .find(|role| role.permissions().is_some_and(|p| p.flags() == permissions.flags()))
            .unwrap_or(Self::Custom)
    }
}

/// How much one person may download. `None` means no limit; admins have none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Quota {
    /// New albums started in any 24 hours.
    #[serde(default)]
    pub albums_per_day: Option<u32>,
    /// Albums downloading or being looked for at once.
    #[serde(default)]
    pub at_once: Option<u32>,
}

/// `PUT /api/v1/users/{username}/role`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoleUpdate {
    pub role: Role,
}

/// `PUT /api/v1/users/{username}/quota`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct QuotaUpdate {
    pub quota: Quota,
}

/// `GET /api/v1/users/defaults`: what someone new gets the first time delune hears of
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MemberDefaults {
    /// Worked out from `permissions` on the way out; ignored on the way in.
    #[serde(default = "custom_role")]
    pub role: Role,
    pub permissions: Permissions,
    #[serde(default)]
    pub quota: Quota,
}

const fn custom_role() -> Role {
    Role::Custom
}

impl Quota {
    /// New members' limit unless the server's member defaults say otherwise.
    pub const MEMBER: Self = Self { albums_per_day: Some(5), at_once: None };
}

impl Default for MemberDefaults {
    fn default() -> Self {
        Self { role: Role::Member, permissions: Permissions::MEMBER, quota: Quota::MEMBER }
    }
}

/// `PUT /api/v1/users/defaults`. A preset `role` wins over `permissions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MemberDefaultsUpdate {
    #[serde(default)]
    pub role: Option<Role>,
    #[serde(default)]
    pub permissions: Option<Permissions>,
    #[serde(default)]
    pub quota: Quota,
}

/// `POST /api/v1/users`: make a Navidrome account for someone. The password goes
/// straight to Navidrome; delune never keeps or logs it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Invite {
    pub username: String,
    /// The name Navidrome shows.
    #[serde(default)]
    pub name: Option<String>,
    /// At least 8 characters.
    pub password: String,
    #[serde(default)]
    pub email: Option<String>,
}

impl std::fmt::Debug for Invite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invite")
            .field("username", &self.username)
            .field("name", &self.name)
            .field("password", &"<hidden>")
            .field("email", &self.email)
            .finish()
    }
}

/// `POST /api/v1/users/{username}/password`: give someone a new Navidrome password.
/// Leave `password` out and delune makes one up.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasswordReset {
    /// At least 8 characters.
    #[serde(default)]
    pub password: Option<String>,
}

impl std::fmt::Debug for PasswordReset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordReset").field("password", &self.password.as_ref().map(|_| "<hidden>")).finish()
    }
}

/// The new password, shown once. delune keeps no copy.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NewPassword {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for NewPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewPassword").field("username", &self.username).field("password", &"<hidden>").finish()
    }
}

/// `GET /api/v1/settings/server`: where people reach things, and how long the trash
/// keeps files. Enough to write someone an invite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServerSettings {
    /// delune's address from anywhere, like `https://delune.example.ts.net`.
    pub public_url: Option<String>,
    /// Set by `DELUNE_PUBLIC_URL`, which wins over the saved setting.
    pub public_url_locked: bool,
    /// What people type into a Navidrome app.
    pub navidrome_url: Option<String>,
    /// Where to get the iPhone app.
    pub ios_app_url: Option<String>,
    /// Days files wait in the library's trash.
    pub trash_days: u32,
}

/// `PUT /api/v1/settings/server`. Left out: unchanged. An empty address clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServerSettingsUpdate {
    #[serde(default)]
    pub public_url: Option<String>,
    #[serde(default)]
    pub navidrome_url: Option<String>,
    #[serde(default)]
    pub ios_app_url: Option<String>,
    #[serde(default)]
    pub trash_days: Option<u32>,
}

/// `PUT /api/v1/users/{username}/navidrome-admin`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NavidromeAdminUpdate {
    pub admin: bool,
}

/// Where a request for an album has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum RequestStatus {
    /// Waiting for someone who manages delune.
    Pending,
    Declined,
    /// Approved; on the wishlist until a good enough copy turns up.
    Searching,
    Downloading,
    /// Downloaded and waiting in review.
    Review,
    /// In the library.
    Available,
    /// The download failed; it can be retried from Downloads.
    Failed,
}

/// Someone asking for an album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MusicRequest {
    pub id: String,
    pub requested_by: String,
    /// Unix seconds.
    pub requested_at: u64,
    pub title: String,
    pub artist: Option<String>,
    /// What to search Soulseek for.
    pub query: String,
    /// The link it was found from, if any.
    pub link: Option<String>,
    /// A particular copy the requester chose; otherwise the wishlist finds one.
    pub download: Option<DownloadJobRequest>,
    /// That copy's quality, for display.
    pub quality_label: Option<String>,
    pub note: Option<String>,
    pub status: RequestStatus,
    pub decided_by: Option<String>,
    pub decided_at: Option<u64>,
    /// Why it was declined.
    pub reason: Option<String>,
    pub download_id: Option<String>,
    pub wishlist_id: Option<String>,
    /// Same-origin address of the album's cover. Always set in responses: the
    /// requester's Deezer cover when they had one, else one the server looks up.
    #[serde(default)]
    pub cover: Option<String>,
}

/// `POST /api/v1/requests`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NewRequest {
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    pub query: String,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub download: Option<DownloadJobRequest>,
    #[serde(default)]
    pub quality_label: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// The album's cover, when the client already has it (a Deezer result).
    #[serde(default)]
    pub cover: Option<String>,
}

/// `POST /api/v1/requests/{id}/decision`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestDecision {
    pub approve: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum NotificationKind {
    RequestNew,
    RequestApproved,
    RequestDeclined,
    ReviewReady,
    DownloadFailed,
    Imported,
    /// A followed artist released something.
    NewRelease,
    /// Album hunts found no complete copy and need someone to choose one.
    PickACopy,
    /// Something about delune itself needs an admin, such as Soulseek staying offline.
    ServerProblem,
    /// Every album hunt from a playlist has finished: how many are ready, need a pick or
    /// couldn't be found.
    PlaylistDone,
    /// An album hunt found the album free and lossless outside Soulseek.
    FreeFlac,
    /// An artist someone plays announced a concert near the city they set.
    Concert,
    /// An album was logged in someone's diary for them, to rate.
    DiaryAdded,
    /// A better copy of a library album turned up on Soulseek, ready to upgrade to.
    UpgradeFound,
}

/// Something that happened that someone should know about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Notification {
    pub id: String,
    pub kind: NotificationKind,
    /// Unix seconds.
    pub at: u64,
    pub title: String,
    pub detail: Option<String>,
    /// Where in the web UI to go, such as `/review`.
    pub link: Option<String>,
    pub read: bool,
    /// The album it's about, so a client can show its cover.
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    /// The album's cover address, when it was known.
    #[serde(default)]
    pub cover: Option<String>,
    /// Who did it (asked for, approved, added), so a client can show their picture.
    #[serde(default)]
    pub actor: Option<String>,
    /// The version of `actor`'s picture (as in `Me.avatar`); none when they have none.
    /// Filled in when the inbox is read, never stored.
    #[serde(default)]
    pub actor_avatar: Option<u64>,
    /// The album hunt it's about, so a client can act on it from the inbox.
    #[serde(default)]
    pub hunt: Option<String>,
    /// The Explore pick it's about (`release:302127`), so clients can offer Get best copy
    /// through `POST /api/v1/explore/picks/{id}/get`.
    #[serde(default)]
    pub pick: Option<String>,
}

/// `GET /api/v1/notifications`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Notifications {
    pub unread: u32,
    pub items: Vec<Notification>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum AuthMode {
    /// Accounts come from Navidrome; everyone signs in.
    Navidrome,
    /// No Navidrome configured: whoever can reach delune is the admin.
    Open,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    /// Night or blue hour, following the device.
    #[default]
    System,
    Night,
    BlueHour,
    /// Night on true black, for OLED screens.
    Midnight,
    /// A deep green night.
    Forest,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    #[default]
    Moon,
    Aurora,
    Dusk,
    Ember,
    Tide,
    Fern,
}

/// How delune looks for one person, saved to their account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Appearance {
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub accent: Accent,
}

/// How delune behaves for one person, saved to their account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Preferences {
    /// Make a pasted playlist into a Navidrome playlist without asking.
    #[serde(default)]
    pub auto_playlists: bool,
    /// The quality they'd rather have.
    #[serde(default)]
    pub quality: MinQuality,
    /// Where to look, in order. Each source the server knows appears once.
    #[serde(default = "SourceChoice::defaults")]
    pub sources: Vec<SourceChoice>,
    /// Let others on this server see what they play: on Explore's Friends shelf, and
    /// counted in what's most played here. Off until they turn it on.
    #[serde(default)]
    pub share_listening: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            auto_playlists: false,
            quality: MinQuality::default(),
            sources: SourceChoice::defaults(),
            share_listening: false,
        }
    }
}

/// One source in someone's order, and whether it's on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SourceChoice {
    pub source: Provider,
    pub enabled: bool,
}

impl SourceChoice {
    /// The sources someone can put in order: the ones delune downloads from.
    pub const KNOWN: [Provider; 3] = [Provider::Soulseek, Provider::Bandcamp, Provider::SoundCloud];

    /// Every known source, on, in delune's order.
    #[must_use]
    pub fn defaults() -> Vec<Self> {
        Self::KNOWN.iter().map(|&source| Self { source, enabled: true }).collect()
    }

    /// `choices` with unknown sources and repeats dropped and any known source they
    /// left out added on the end, switched on. `None` when every source is off.
    #[must_use]
    pub fn normalised(choices: &[Self]) -> Option<Vec<Self>> {
        let mut out: Vec<Self> = Vec::new();
        for choice in choices {
            if Self::KNOWN.contains(&choice.source) && !out.iter().any(|c| c.source == choice.source) {
                out.push(*choice);
            }
        }
        for source in Self::KNOWN {
            if !out.iter().any(|c| c.source == source) {
                out.push(Self { source, enabled: true });
            }
        }
        out.iter().any(|c| c.enabled).then_some(out)
    }
}

/// `PUT /api/v1/session/preferences` and `PUT /api/v1/users/{username}/preferences`:
/// what to change. Anything left out stays as it was.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PreferencesUpdate {
    #[serde(default)]
    pub auto_playlists: Option<bool>,
    #[serde(default)]
    pub quality: Option<MinQuality>,
    #[serde(default)]
    pub sources: Option<Vec<SourceChoice>>,
    #[serde(default)]
    pub share_listening: Option<bool>,
}

/// `GET /api/v1/session`: who is signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Me {
    pub username: String,
    pub admin: bool,
    /// Effective permissions (all of them for admins).
    pub permissions: Permissions,
    pub role: Role,
    /// Limits on what they download; none for admins.
    #[serde(default)]
    pub quota: Quota,
    /// New albums started in the last 24 hours.
    #[serde(default)]
    pub albums_today: u32,
    /// Albums downloading or being looked for now.
    #[serde(default)]
    pub active: u32,
    /// Whether this person can import their own downloads right now.
    pub can_import: bool,
    pub mode: AuthMode,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub preferences: Preferences,
    /// Changes whenever their profile picture does; none without one.
    #[serde(default)]
    pub avatar: Option<u64>,
    /// Only returned to clients that asked for one, such as the TUI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The outside downloader, for people who may fetch with it
    /// (`POST /api/v1/hunts/{id}/external`); none for everyone else or when none is set up.
    #[serde(default)]
    pub external: Option<ExternalDownloader>,
    /// Integrations switched on and connected, in the order hunts try them, for people
    /// who may fetch with them (`POST /api/v1/hunts/{id}/integrations/{provider}`).
    #[serde(default)]
    pub integrations: Vec<IntegrationDownloader>,
}

/// The outside downloader as `/session` shows it to people who may use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExternalDownloader {
    /// What to call it, as in "Fetch with {name}".
    pub name: String,
    /// Switched on, set up, and sign-in is on: a fetch can start now.
    pub ready: bool,
}

/// `POST /api/v1/session`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    /// Return a bearer token in the response instead of relying on the cookie.
    #[serde(default)]
    pub token: bool,
}

/// One person in `GET /api/v1/users`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Person {
    pub username: String,
    /// Their name in Navidrome, when it has one.
    #[serde(default)]
    pub name: Option<String>,
    pub admin: bool,
    pub permissions: Permissions,
    pub role: Role,
    #[serde(default)]
    pub quota: Quota,
    /// New albums started in the last 24 hours.
    #[serde(default)]
    pub albums_today: u32,
    /// Albums downloading or being looked for now.
    #[serde(default)]
    pub active: u32,
    /// Unix seconds; 0 for someone in Navidrome who hasn't signed in to delune yet.
    pub last_login: u64,
    #[serde(default)]
    pub avatar: Option<u64>,
    /// Devices they're signed in on.
    #[serde(default)]
    pub sessions: u32,
}

/// One place someone is signed in, in `GET /api/v1/session/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessionInfo {
    /// Opaque; not the token.
    pub id: String,
    /// What signed in, such as "Firefox on Linux".
    pub device: String,
    /// Unix seconds.
    pub created_at: u64,
    pub last_seen: u64,
    /// The session making this request.
    pub current: bool,
}

/// `GET /api/v1/users`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct People {
    /// Imports wait for an admin unless the person may skip approval.
    pub require_approval: bool,
    pub people: Vec<Person>,
    /// What someone new gets.
    #[serde(default)]
    pub defaults: MemberDefaults,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Presence {
    Online,
    Away,
    Offline,
}

/// `GET /api/v1/soulseek/users/{username}`: another Soulseek user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoulseekUser {
    pub username: String,
    /// False when no account has that name.
    pub exists: bool,
    pub presence: Presence,
    /// Upload speed in bytes per second, as the server measured it.
    pub avg_speed: u32,
    pub files: u32,
    pub folders: u32,
    pub country: Option<String>,
    /// From the user themselves; absent when they couldn't be reached.
    pub profile: Option<SoulseekProfile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoulseekProfile {
    pub description: String,
    pub has_picture: bool,
    pub queue_size: u32,
    pub slots_free: bool,
    pub total_uploads: u32,
}

/// One folder in `GET /api/v1/soulseek/users/{username}/shares`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShareFolder {
    /// Virtual path, `\`-separated.
    pub path: String,
    pub files: u32,
    pub audio_files: u32,
    pub bytes: u64,
    /// Quality of the folder's weakest audio file.
    pub quality_label: Option<String>,
    pub quality_rank: u32,
}

/// `GET /api/v1/soulseek/users/{username}/shares`: every folder a user shares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShareTree {
    pub username: String,
    pub folders: Vec<ShareFolder>,
    /// Folders only their buddies can download from.
    pub private_folders: u32,
    /// Set when this is delune's saved copy of a favourite's shares (Unix seconds it
    /// was fetched); a fresh list is on its way.
    pub saved_at: Option<u64>,
}

/// `GET /api/v1/bandcamp/release`: an album on Bandcamp, to buy there or fetch again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BandcampOffer {
    /// The album's page on Bandcamp, where it's bought.
    pub url: String,
    pub title: String,
    pub artist: String,
    /// The digital price; name-your-price albums give their minimum.
    pub price: Option<f64>,
    pub currency: Option<String>,
    pub name_your_price: bool,
    /// The signed-in person's linked account has bought it.
    pub owned: bool,
    /// Their purchase, when owned, for downloading it again.
    pub purchase: Option<String>,
}

/// `GET /api/v1/bandcamp/account`: someone's linked Bandcamp account. The login
/// itself is never sent back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BandcampAccount {
    pub linked: bool,
    pub username: Option<String>,
    pub name: Option<String>,
    pub purchases: u32,
    /// When purchases were last fetched (Unix seconds).
    pub synced_at: Option<u64>,
    pub syncing: bool,
    /// Why the last sync failed, such as an expired login.
    pub problem: Option<String>,
}

/// `PUT /api/v1/bandcamp/account`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LinkBandcamp {
    /// The `identity` cookie, a whole `Cookie:` header, or a cookies.txt file.
    pub cookie: String,
}

/// `GET /api/v1/bandcamp/purchases`: something bought on Bandcamp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BandcampPurchase {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub purchased_at: Option<u64>,
    pub art: Option<String>,
    pub url: Option<String>,
    /// Bandcamp offers the files again.
    pub downloadable: bool,
    /// The download job fetching it, once one was started.
    pub job: Option<String>,
}

/// `POST /api/v1/bandcamp/purchases/{id}/download`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BandcampDownload {
    /// `flac` (the default), `mp3-320`, `mp3-v0`, `alac`, `aac-hi`, `vorbis`, `wav` or `aiff-lossless`.
    pub format: Option<String>,
}

/// `GET /api/v1/soundcloud/artist`: an artist's SoundCloud, with what they put out lately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoundcloudArtist {
    pub id: u64,
    pub name: String,
    pub permalink: String,
    pub url: String,
    pub avatar: Option<String>,
    pub followers: u64,
    pub tracks: u64,
    pub verified: bool,
    /// New tracks from them go onto the wishlist.
    pub following: bool,
    pub recent: Vec<SoundcloudTrack>,
}

/// A track from an artist's SoundCloud feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoundcloudTrack {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub published_at: Option<u64>,
    pub duration_secs: Option<u32>,
    pub artwork: Option<String>,
}

/// `GET /api/v1/soundcloud/track`: one track, and whether its artist gives it away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoundcloudTrackDetail {
    pub title: String,
    pub artist: String,
    pub url: String,
    pub artwork: Option<String>,
    pub duration_secs: Option<u32>,
    pub album: Option<String>,
    /// Where the artist offers it for free: their own link, or the track page when
    /// SoundCloud's download button is on. None when it isn't given away.
    pub free_download: Option<String>,
}

/// `GET /api/v1/soundcloud/follows`: a SoundCloud artist whose new tracks are wished for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoundcloudFollow {
    pub id: u64,
    pub name: String,
    pub permalink: String,
    pub avatar: Option<String>,
    pub added_by: String,
    pub since: u64,
    pub last_checked: Option<u64>,
    /// Tracks already seen, so only newer ones are wished for.
    #[serde(default)]
    pub seen: Vec<u64>,
}

/// `GET /api/v1/soulseek/favourites`: a Soulseek user someone starred, so their
/// shares are kept to hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FavouriteUser {
    pub username: String,
    /// When they were starred (Unix seconds).
    pub since: u64,
    /// When their share list was last saved, if it has been.
    pub saved_at: Option<u64>,
    /// Folders and files in that saved list.
    pub folders: u32,
    pub files: u32,
}

/// One line of chat, private or in a room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChatMessage {
    pub id: u64,
    /// Unix seconds.
    pub at: u64,
    pub from: String,
    pub text: String,
    /// Sent by this delune's Soulseek account.
    pub outgoing: bool,
}

/// A private conversation, as listed in `GET /api/v1/soulseek/chat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ConversationSummary {
    pub username: String,
    pub last: Option<ChatMessage>,
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoomSummary {
    pub name: String,
    pub members: u32,
    pub joined: bool,
    pub unread: u32,
}

/// `GET /api/v1/soulseek/chat`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChatOverview {
    pub conversations: Vec<ConversationSummary>,
    /// Rooms we're in first, then the busiest public rooms.
    pub rooms: Vec<RoomSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoomPerson {
    pub username: String,
    pub presence: Presence,
    pub files: u32,
    pub avg_speed: u32,
    pub country: Option<String>,
}

/// `GET /api/v1/soulseek/chat/rooms/{room}`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoomView {
    pub name: String,
    pub joined: bool,
    pub members: Vec<RoomPerson>,
    pub messages: Vec<ChatMessage>,
}

/// Streamed from `GET /api/v1/soulseek/chat/events` so pages can refresh what changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ChatUpdate {
    Conversation { username: String, message: ChatMessage },
    Room { room: String, message: Option<ChatMessage> },
    Rooms,
}

/// How delune shares the library on Soulseek. Off until someone turns it on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[allow(clippy::struct_excessive_bools, reason = "each is its own switch in settings")]
pub struct SharingSettings {
    pub enabled: bool,
    /// The top folder other people see, instead of where the library really is.
    pub share_name: String,
    /// Uploads at once.
    pub slots: u32,
    /// Files one person may have waiting.
    pub queue_per_user: u32,
    /// Upload speed cap in KiB/s; none means no cap.
    pub speed_limit_kib: Option<u32>,
    /// Download speed cap in KiB/s, shared by every download; none means no cap.
    #[serde(default)]
    pub download_limit_kib: Option<u32>,
    /// Refuse uploads to people who share nothing themselves.
    #[serde(default)]
    pub refuse_leechers: bool,
    /// Albums downloading at once; the rest wait their turn. None means no limit.
    #[serde(default)]
    pub downloads_at_once: Option<u32>,
    /// Ask the router to forward the Soulseek port (UPnP).
    #[serde(default)]
    pub upnp: bool,
    /// Other clients delune may pass searches on to in the distributed network;
    /// 0 keeps it a leaf.
    #[serde(default)]
    pub distributed_children: u32,
    /// People who can't download from us.
    pub banned: Vec<String>,
    /// Different speed limits for part of each day.
    #[serde(default)]
    pub schedule: Option<SpeedSchedule>,
    /// What other Soulseek users read on our profile.
    #[serde(default)]
    pub description: Option<String>,
    /// Show as away to other people instead of online.
    #[serde(default)]
    pub away: bool,
    /// Sign back in on our own when the connection drops.
    #[serde(default = "yes")]
    pub auto_reconnect: bool,
}

/// Speed limits that replace the usual ones between two times of day, for
/// example keeping transfers slow while people are home in the evening.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SpeedSchedule {
    /// Minutes after midnight the window opens, in `time_zone`.
    pub start_minute: u16,
    /// Minutes after midnight it closes; before `start_minute` means it runs past midnight.
    pub end_minute: u16,
    /// Upload cap in KiB/s during the window; none means no cap.
    pub upload_limit_kib: Option<u32>,
    /// Download cap in KiB/s during the window; none means no cap.
    pub download_limit_kib: Option<u32>,
    /// IANA time zone the times are in, such as `Europe/London`.
    pub time_zone: String,
}

impl SpeedSchedule {
    /// Whether `minute` (after local midnight) falls inside the window.
    #[must_use]
    pub fn covers(&self, minute: u16) -> bool {
        if self.start_minute <= self.end_minute {
            (self.start_minute..self.end_minute).contains(&minute)
        } else {
            minute >= self.start_minute || minute < self.end_minute
        }
    }
}

impl Default for SharingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            share_name: "Music".into(),
            slots: 3,
            queue_per_user: 200,
            speed_limit_kib: None,
            download_limit_kib: None,
            refuse_leechers: false,
            downloads_at_once: None,
            upnp: false,
            distributed_children: 0,
            banned: Vec::new(),
            schedule: None,
            description: None,
            away: false,
            auto_reconnect: true,
        }
    }
}

/// `GET /api/v1/soulseek/stats`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SoulseekStats {
    pub shared_files: u32,
    pub shared_folders: u32,
    pub uploads_running: u32,
    pub uploads_waiting: u32,
    pub downloads_running: u32,
    /// Bytes, ever (since delune started keeping count).
    pub downloaded_bytes: u64,
    pub uploaded_bytes: u64,
    pub uploads_completed: u32,
    /// Clients delune passes distributed searches on to right now.
    #[serde(default)]
    pub distributed_children: u32,
}

/// `GET /api/v1/sharing`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SharingStatus {
    pub settings: SharingSettings,
    /// The folder being shared, when a library is configured.
    pub library_dir: Option<String>,
    pub scanning: bool,
    pub files: u32,
    pub folders: u32,
    /// Unix seconds.
    pub last_scan: Option<u64>,
    pub error: Option<String>,
    /// Whether the speed schedule's limits are in force right now.
    #[serde(default)]
    pub scheduled: bool,
    /// The port other people reach us on now; none when not listening.
    #[serde(default)]
    pub listen_port: Option<u16>,
    /// Set by a flag or environment variable, so it can't be changed here.
    #[serde(default)]
    pub port_locked: bool,
}

/// `PUT /api/v1/sharing/port`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ListenPort {
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum UploadStatus {
    Queued,
    Connecting,
    Transferring,
    Completed,
    Failed,
    Cancelled,
}

/// One upload in `GET /api/v1/soulseek/uploads`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Upload {
    pub id: u64,
    pub username: String,
    /// The shared path they asked for.
    pub filename: String,
    pub size: u64,
    pub bytes: u64,
    pub status: UploadStatus,
    pub reason: Option<String>,
    /// Unix seconds.
    pub queued_at: u64,
    /// Bytes per second.
    pub speed: u64,
}

/// `GET /api/v1/soulseek/uploads/history`: what went out, to whom, and the balance
/// with what came in, over a period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TransferHistory {
    /// Start of the period, Unix seconds; none for all time.
    pub since: Option<u64>,
    /// Over the period.
    pub uploaded_bytes: u64,
    pub downloaded_bytes: u64,
    /// Since delune started keeping count.
    pub all_time_uploaded_bytes: u64,
    pub all_time_downloaded_bytes: u64,
    /// Files sent in full over the period, and how many people got them.
    pub files_sent: u32,
    pub people: u32,
    /// Bytes per hour, oldest first, for charts (at most the last 90 days).
    pub hours: Vec<TransferHour>,
    /// Who took the most, most first.
    pub top_people: Vec<UploadPerson>,
    /// The folders taken most, most first.
    pub top_albums: Vec<UploadAlbum>,
    /// Finished uploads, newest first.
    pub recent: Vec<UploadRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TransferHour {
    /// Unix seconds at the start of the hour.
    pub hour: u64,
    pub uploaded_bytes: u64,
    pub downloaded_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadPerson {
    pub username: String,
    pub files: u32,
    pub bytes: u64,
    /// Unix seconds.
    pub last_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadAlbum {
    /// The shared folder, as peers see it.
    pub folder: String,
    /// The folder's name, and the one above it (usually the artist).
    pub title: String,
    pub parent: Option<String>,
    pub files: u32,
    pub bytes: u64,
    pub people: u32,
    /// Unix seconds.
    pub last_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadRecord {
    pub username: String,
    /// The shared path they asked for.
    pub filename: String,
    pub size: u64,
    pub bytes: u64,
    pub status: UploadStatus,
    pub reason: Option<String>,
    /// Bytes per second.
    pub speed: u64,
    /// Unix seconds.
    pub finished_at: u64,
}

/// `GET /api/v1/stats`: the library at a glance.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryStats {
    /// Unix seconds.
    pub computed_at: u64,
    pub albums: u32,
    pub songs: u32,
    pub artists: u32,
    pub bytes: u64,
    pub seconds: u64,
    /// Songs by quality, best first.
    pub qualities: Vec<StatShare>,
    /// Artists with the most albums.
    pub top_artists: Vec<StatShare>,
    /// Albums by decade of release, oldest first; `label` is like "1990s".
    pub decades: Vec<StatShare>,
    pub genres: Vec<StatShare>,
    /// Albums delune imported, by month ("2026-09"), oldest first.
    pub imports: Vec<StatShare>,
    /// Who imported the most, through delune.
    pub importers: Vec<StatShare>,
    /// The Soulseek users delune has downloaded most from; `count` is files.
    pub top_peers: Vec<StatShare>,
    /// Albums with at least one hi-res song.
    #[serde(default)]
    pub hires_albums: u32,
    /// What Navidrome says its version is, when it says.
    #[serde(default)]
    pub navidrome_version: Option<String>,
}

/// One slice of a statistic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StatShare {
    pub label: String,
    pub count: u32,
    /// Bytes, where that means something.
    pub bytes: u64,
    /// For qualities: `hires`, `lossless` or `lossy`.
    pub tier: Option<String>,
}

/// An album recently added to the library, for the home screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RecentAlbum {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    /// Same-origin address of its cover, when it has one.
    pub cover: Option<String>,
    /// Unix seconds.
    pub added_at: Option<u64>,
}

/// `GET /api/v1/notifications/settings`: where someone's notifications go besides delune.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlertSettings {
    /// An ntfy topic address, like `https://ntfy.sh/my-delune`.
    pub ntfy: Option<String>,
    /// A Discord webhook address.
    pub discord: Option<String>,
    /// Kinds of notification that stay in delune only.
    pub muted: Vec<NotificationKind>,
    /// Browsers and phones that get push notifications.
    pub devices: Vec<AlertDevice>,
    /// The key browsers subscribe to push with.
    pub push_key: Option<String>,
    /// ntfy messages open the delune app (`delune://open/...`) instead of the web UI.
    #[serde(default)]
    pub app_links: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlertDevice {
    pub id: String,
    pub label: String,
    /// Unix seconds.
    pub added_at: u64,
}

/// `PUT /api/v1/notifications/settings`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlertSettingsUpdate {
    #[serde(default)]
    pub ntfy: Option<String>,
    #[serde(default)]
    pub discord: Option<String>,
    #[serde(default)]
    pub muted: Vec<NotificationKind>,
    /// Open the delune app from ntfy messages; left out, the current choice stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_links: Option<bool>,
}

/// `POST /api/v1/notifications/devices`: what `PushManager.subscribe` returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PushDevice {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    /// What to call this device, like "Firefox on Linux".
    pub label: String,
}

/// `POST /api/v1/notifications/test`: how a test message fared on each channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlertTestResult {
    pub channel: String,
    pub ok: bool,
    pub message: String,
}

/// `GET /api/v1/diagnostics`: how each part of delune is doing, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Diagnostics {
    /// Unix seconds.
    pub checked_at: u64,
    pub version: String,
    /// The git commit the server was deployed from, when it knows.
    pub commit: Option<String>,
    pub checks: Vec<DiagnosticCheck>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DiagnosticCheck {
    pub id: String,
    /// The part of delune it's about: `soulseek`, `sharing`, `library`, `downloads`, `services`.
    pub area: String,
    pub title: String,
    pub state: CheckState,
    pub summary: String,
    /// What to do about it, when something's wrong.
    pub fix: Option<String>,
    /// Where in the app to do it.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum CheckState {
    Problem,
    Warning,
    Ok,
    Info,
}

/// `POST /api/v1/reports`: what an app saw just before something went wrong. Codes, times and
/// path patterns only; `note` is the one place for words, and only the person writes there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NewReport {
    /// When it happened, in Unix seconds.
    pub at: u64,
    pub trigger: ReportTrigger,
    pub app: ReportApp,
    /// The screen that was open, like `downloads/history`.
    #[serde(default)]
    pub screen: Option<String>,
    /// What the person wrote, as they wrote it.
    #[serde(default)]
    pub note: Option<String>,
    /// The last things that happened in the app, oldest first.
    #[serde(default)]
    pub events: Vec<ReportEvent>,
    /// The last crash or hang the phone told the app about since the report before.
    #[serde(default)]
    pub crash: Option<ReportCrash>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ReportTrigger {
    /// They took a screenshot, which is how `TestFlight` feedback starts.
    Screenshot,
    /// They pressed Report a problem.
    Button,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportApp {
    #[serde(default)]
    pub version: String,
    /// The build number, the same one `TestFlight` feedback names.
    #[serde(default)]
    pub build: String,
    /// Like `iOS 26.1`.
    #[serde(default)]
    pub system: String,
    /// Like `iPhone17,1`.
    #[serde(default)]
    pub device: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ReportEventKind {
    /// A screen opened.
    Screen,
    /// A request to the server, finished or still waiting (no `status` and no `code`).
    Request,
    /// An error was shown; `name` is where in the app's code.
    Error,
    /// The app came to the front or went away.
    Phase,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportEvent {
    /// Unix milliseconds.
    pub at_ms: u64,
    pub kind: ReportEventKind,
    /// The screen, the path pattern (`/downloads/{id}/review`), the place in the code, or the phase.
    pub name: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub status: Option<u16>,
    /// How long a request took, or has been waiting.
    #[serde(default)]
    pub ms: Option<u32>,
    /// An error's code, like `offline`.
    #[serde(default)]
    pub code: Option<String>,
    /// How many times in a row, when more than once.
    #[serde(default)]
    pub count: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ReportCrashKind {
    Crash,
    Hang,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportCrash {
    pub kind: ReportCrashKind,
    /// When the phone reported it, in Unix seconds.
    pub at: u64,
    /// The build it happened in.
    #[serde(default)]
    pub build: String,
    /// Exception and signal numbers, or how long it hung.
    #[serde(default)]
    pub reason: String,
    /// The app binary's UUID, for turning `frames` into function names.
    #[serde(default)]
    pub image: Option<String>,
    /// The thread it happened on, as the phone lists it: `binary+offset`.
    #[serde(default)]
    pub frames: Vec<String>,
}

/// `GET /api/v1/reports/{id}`: a report with the server's side of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProblemReport {
    pub id: String,
    /// Who sent it.
    pub from: String,
    /// When the server got it, in Unix seconds. Later than `at` when the phone was offline.
    pub received_at: u64,
    pub server_version: String,
    /// The git commit the server was deployed from, when it knows.
    pub server_commit: Option<String>,
    pub report: NewReport,
    /// What the server logged in the minutes around `report.at`, oldest first.
    pub server_log: Vec<ServerLogLine>,
}

/// One line of the server's log, without the values of anything private.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServerLogLine {
    /// Unix milliseconds.
    pub at_ms: u64,
    pub level: String,
    /// Where in the server's code it was written, like `delune-server/src/hunts.rs:657`; empty for a request.
    pub place: String,
    pub text: String,
}

/// `GET /api/v1/reports`: enough to pick one, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportSummary {
    pub id: String,
    pub from: String,
    /// When it happened, in Unix seconds.
    pub at: u64,
    pub trigger: ReportTrigger,
    pub version: String,
    pub build: String,
    pub screen: Option<String>,
    pub note: Option<String>,
    /// Errors shown and requests that failed.
    pub errors: u32,
    pub crash: Option<ReportCrashKind>,
}

/// `POST /api/v1/reports` answers with the new report's id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportReceived {
    pub id: String,
}

/// `GET /api/v1/services`: one outside service delune uses, and how it's doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServiceStatus {
    /// `navidrome`, `soulseek`, `musicbrainz`, `deezer`, `lastfm`, `listenbrainz`,
    /// `bandcamp`, `soundcloud`, `ntfy`, `discord`, `apns`, `ticketmaster` or `external`.
    pub id: String,
    pub name: String,
    pub state: ServiceState,
    /// One short line: why it's failing, or what a test found. Never an address or a key.
    pub reason: Option<String>,
    /// Unix seconds; `None` until it's been checked.
    pub checked_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ServiceState {
    Connected,
    NotSetUp,
    Failing,
}

/// The least a wishlist match must be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum MinQuality {
    Any,
    #[default]
    Lossless,
    HiRes,
}

impl MinQuality {
    /// Album hunts get lossless or better, whatever was asked for.
    #[must_use]
    pub const fn at_least_lossless(self) -> Self {
        match self {
            Self::Any => Self::Lossless,
            other => other,
        }
    }

    #[must_use]
    pub fn accepts(self, tier: QualityTier) -> bool {
        match self {
            Self::Any => true,
            Self::Lossless => matches!(tier, QualityTier::Lossless | QualityTier::HiRes),
            Self::HiRes => tier == QualityTier::HiRes,
        }
    }
}

/// Something to keep looking for. `GET /api/v1/wishlist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WishlistItem {
    pub id: String,
    pub query: String,
    /// For a single song: its title, matched against file names. Its download is
    /// just that file.
    #[serde(default)]
    pub track: Option<String>,
    /// The playlist it came from, if any.
    #[serde(default)]
    pub playlist: Option<String>,
    pub added_by: String,
    /// Unix seconds.
    pub added_at: u64,
    /// Start a download (for review) as soon as a good enough copy turns up.
    pub auto_download: bool,
    pub min_quality: MinQuality,
    pub paused: bool,
    pub last_searched: Option<u64>,
    /// Good enough copies found by the last search.
    pub last_matches: u32,
    /// The best of them.
    pub best: Option<Candidate>,
    /// The download started for this item, once one has been.
    pub download_id: Option<String>,
    /// Same-origin address of the album's cover. Always set in responses: the
    /// cover it was added with, else one the server looks up from the query.
    #[serde(default)]
    pub cover: Option<String>,
    /// The album's artist, when it's known apart from the query.
    #[serde(default)]
    pub artist: Option<String>,
    /// The album's title, when it's known apart from the query.
    #[serde(default)]
    pub album: Option<String>,
}

/// `POST /api/v1/wishlist`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WishlistRequest {
    pub query: String,
    #[serde(default)]
    pub track: Option<String>,
    #[serde(default)]
    pub playlist: Option<String>,
    #[serde(default = "yes")]
    pub auto_download: bool,
    #[serde(default)]
    pub min_quality: MinQuality,
    /// The album's cover, when the client already has it (a Deezer result).
    #[serde(default)]
    pub cover: Option<String>,
    /// The album's artist and title apart, when the client has them (a Deezer
    /// result), so the list can show the album over its artist.
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
}

const fn yes() -> bool {
    true
}

/// How delune hands a link to an outside downloader.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ExternalMode {
    /// Run a program on the server, with no shell.
    #[default]
    Command,
    /// POST the link to a web address and wait for its signed callback.
    Webhook,
}

/// `GET /api/v1/external`: an outside downloader delune may hand a link to, for
/// sources it has no lawful downloader of its own for. The webhook secret is never
/// sent back; `secret_set` says whether there is one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExternalSource {
    pub enabled: bool,
    #[serde(default)]
    pub mode: ExternalMode,
    /// The program to run, such as `yt-dlp`.
    pub program: String,
    /// Its arguments. `{url}` and `{output}` are replaced; nothing else is.
    pub arguments: Vec<String>,
    /// Arguments for the Test button's dry run, such as `--version`. Empty: Test only
    /// looks for the program.
    #[serde(default)]
    pub check_arguments: Vec<String>,
    /// Where webhook mode POSTs: https, or http to this machine or the local network.
    #[serde(default)]
    pub webhook_url: String,
    /// Whether a webhook secret is saved.
    #[serde(default)]
    pub secret_set: bool,
    /// What to call it in the apps: `custom_name`, or else the program's file name
    /// or the webhook's host. Never a path.
    #[serde(default)]
    pub name: String,
    /// The name someone gave it, empty when none.
    #[serde(default)]
    pub custom_name: String,
    /// Fetch an album with it, once, when a hunt finds no usable copy. Off by default.
    #[serde(default)]
    pub fallback: bool,
    /// Fallback fetches allowed a day, across everyone.
    #[serde(default = "default_fallback_per_day")]
    pub fallback_per_day: u32,
}

/// Fallback fetches a day, unless set otherwise.
pub const DEFAULT_FALLBACK_PER_DAY: u32 = 5;
/// The most fallback fetches a day can be set to.
pub const MAX_FALLBACK_PER_DAY: u32 = 50;

const fn default_fallback_per_day() -> u32 {
    DEFAULT_FALLBACK_PER_DAY
}

/// `PUT /api/v1/external`: the settings to save. `secret` is write-only: leave it out
/// to keep the saved one, send `""` to remove it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExternalSourceUpdate {
    pub enabled: bool,
    #[serde(default)]
    pub mode: ExternalMode,
    #[serde(default)]
    pub program: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub check_arguments: Vec<String>,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default)]
    pub secret: Option<String>,
    /// What to call it in the apps; empty or left out uses the program's or host's name.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub fallback: bool,
    /// Left out keeps the saved limit.
    #[serde(default)]
    pub fallback_per_day: Option<u32>,
}

/// Leaves the secret out, so it can't end up in a log.
impl std::fmt::Debug for ExternalSourceUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalSourceUpdate")
            .field("enabled", &self.enabled)
            .field("mode", &self.mode)
            .field("program", &self.program)
            .field("webhook_url", &self.webhook_url)
            .field("secret", &self.secret.as_ref().map(|_| "<hidden>"))
            .field("name", &self.name)
            .field("fallback", &self.fallback)
            .finish_non_exhaustive()
    }
}

/// `POST /api/v1/external/test`: how the saved downloader answered, in one line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExternalTest {
    pub ok: bool,
    /// Such as `200 in 84 ms`, or `yt-dlp 2026.11.02`.
    pub line: String,
}

/// Where an integration's login stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum IntegrationState {
    /// No login saved, or one saved that hasn't passed a check yet.
    #[default]
    NotConnected,
    /// The last check passed: hunts may use it.
    Connected,
    /// The service refused the saved login (the downloader exited 77).
    NeedsReconnect,
}

/// How the login is given in the apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum CredentialKind {
    /// One line, such as Deezer's `arl` cookie or Qobuz's `user_id:token`.
    Line,
    /// Many lines, such as a cookies.txt export.
    Lines,
    /// "Sign in with …" through the downloader's `login` (a link and a code), or a pasted line.
    SignIn,
}

/// The account the downloader's last check found, as it said it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IntegrationAccount {
    /// What the service calls the account.
    pub account: String,
    /// Such as "Premium"; none when the downloader didn't say.
    #[serde(default)]
    pub plan: Option<String>,
    /// Whether the plan streams lossless; none when the downloader didn't say.
    #[serde(default)]
    pub lossless: Option<bool>,
}

/// An integration's downloader arguments per action. Each may hold the placeholders
/// of the outside downloader plus `{provider}`; the login itself never goes in one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IntegrationArgs {
    pub check: Vec<String>,
    pub fetch: Vec<String>,
    /// Empty for services without a "Sign in with" flow.
    #[serde(default)]
    pub login: Vec<String>,
}

/// One streaming service delune fetches from through the downloader program, with
/// the admin's own account. The login is never sent back; `connected` and `state`
/// say what's known about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Integration {
    pub provider: Provider,
    /// Such as "Deezer".
    pub name: String,
    /// Switched on when an admin connects it, or turns it back on. Off by default, and
    /// off again once disconnected.
    pub enabled: bool,
    pub state: IntegrationState,
    /// A login is saved (and still opens).
    pub credential_set: bool,
    /// Who the last check found.
    pub account: Option<IntegrationAccount>,
    /// Unix seconds of the last check.
    pub checked_at: Option<u64>,
    /// What went wrong last, in a line: a failed check, a refused login.
    pub last_error: Option<String>,
    pub credential_kind: CredentialKind,
    /// The downloader program.
    pub program: String,
    pub args: IntegrationArgs,
    /// Fetches allowed a day for this service, across everyone.
    pub per_day: u32,
    /// Fetches started today.
    pub used_today: u32,
    /// Its place among the integrations, from 1. Soulseek always comes before them all.
    pub position: usize,
    /// Enabled and connected: hunts use it, in `position` order.
    pub in_use: bool,
}

/// Fetches a day for one integration, unless set otherwise.
pub const DEFAULT_INTEGRATION_PER_DAY: u32 = 20;
/// The most fetches a day an integration can be set to.
pub const MAX_INTEGRATION_PER_DAY: u32 = 200;

/// `PUT /api/v1/integrations/{provider}`: what to change; anything left out stays.
/// `credential` is write-only: a new one is sealed and checked straight away, and
/// switches the service on once it checks out (unless `enabled` is `false`); `""`
/// removes it and switches the service off. `enabled: true` needs a login.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IntegrationUpdate {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub args: Option<IntegrationArgs>,
    #[serde(default)]
    pub per_day: Option<u32>,
    #[serde(default)]
    pub credential: Option<String>,
}

impl std::fmt::Debug for IntegrationUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the login itself.
        f.debug_struct("IntegrationUpdate")
            .field("enabled", &self.enabled)
            .field("program", &self.program)
            .field("args", &self.args)
            .field("per_day", &self.per_day)
            .field("credential", &self.credential.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

/// `PUT /api/v1/integrations/order`: the integrations in the order hunts try them.
/// Soulseek is always first and isn't listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IntegrationOrder {
    pub order: Vec<Provider>,
}

/// Where a "Sign in with …" stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum LoginState {
    /// Nothing started.
    Idle,
    /// Waiting for the person to open the link and enter the code.
    Waiting,
    /// Signed in; the login is saved and was checked.
    Done,
    Failed,
}

/// `POST`/`GET /api/v1/integrations/{provider}/login`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IntegrationLogin {
    pub state: LoginState,
    /// The page to open, from the service.
    pub open: Option<String>,
    /// The code to enter there.
    pub code: Option<String>,
    pub error: Option<String>,
}

/// An integration as `/session` shows it to people who may fetch with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IntegrationDownloader {
    pub provider: Provider,
    /// As in "Fetch with {name}".
    pub name: String,
}

/// `GET /api/v1/automation`: what delune does on its own.
///
/// Following an artist is its own switch — new releases from anyone followed always
/// reach the wishlist — so what's left here is off by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AutomationSettings {
    /// Look for better copies of lossy albums in the library.
    pub quality_upgrades: bool,
    /// What an upgrade must be.
    pub upgrade_to: MinQuality,
    /// Download what automation finds (for review), or just list it.
    pub auto_download: bool,
    /// What album hunts aim for when several complete copies are on offer.
    #[serde(default)]
    pub preferred_quality: PreferredQuality,
}

impl Default for AutomationSettings {
    fn default() -> Self {
        Self {
            quality_upgrades: false,
            upgrade_to: MinQuality::Lossless,
            auto_download: true,
            preferred_quality: PreferredQuality::Highest,
        }
    }
}

/// `GET/PUT /api/v1/library/options`: how the library looks after itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryOptions {
    /// Split albums delune's imports made join, and blank tags fill in, without asking.
    /// Off (the default, also when nothing was ever saved): they're only flagged.
    #[serde(default)]
    pub auto_fix: bool,
}

/// Which complete copy album hunts take first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum PreferredQuality {
    /// Hi-res over CD over lossy.
    #[default]
    Highest,
    /// CD quality over hi-res (smaller files, the same to most ears), then hi-res,
    /// then lossy.
    Cd,
}

impl PreferredQuality {
    /// How much this preference wants a tier: higher is better.
    #[must_use]
    pub const fn score(self, tier: QualityTier) -> u8 {
        match (self, tier) {
            (_, QualityTier::Unknown) => 0,
            (_, QualityTier::Lossy) => 1,
            (Self::Highest, QualityTier::Lossless) | (Self::Cd, QualityTier::HiRes) => 2,
            (Self::Highest, QualityTier::HiRes) | (Self::Cd, QualityTier::Lossless) => 3,
        }
    }
}

/// One track of the album a hunt is after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HuntTrack {
    pub disc: u32,
    pub position: u32,
    pub title: String,
    pub duration_secs: Option<u32>,
}

/// Where an album hunt has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum HuntStatus {
    /// Looking up the tracklist and searching Soulseek.
    Searching,
    /// A complete copy is downloading.
    Downloading,
    /// Downloaded; checking it's the whole album.
    Checking,
    /// A clean copy is waiting in Review.
    Review,
    /// Nobody has a complete copy at one quality. Someone can pick the closest, and
    /// delune keeps looking meanwhile.
    NeedsPick,
    /// Every source tried failed; looking again on the wishlist's schedule.
    Watching,
    /// In the library.
    Done,
    Cancelled,
}

/// How one source in a hunt went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum AttemptOutcome {
    Running,
    /// A file couldn't be downloaded, or the person went away.
    Failed,
    /// Nothing arrived for half an hour.
    Stalled,
    /// It arrived, but wasn't the whole album at one quality.
    Faulty,
    /// It arrived whole and went to Review.
    Ready,
}

/// One source a hunt tried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HuntAttempt {
    pub username: String,
    pub folder: String,
    pub quality_label: Option<String>,
    pub job_id: String,
    pub outcome: AttemptOutcome,
    /// What went wrong, in plain words.
    pub reason: Option<String>,
    /// Someone chose this copy themselves.
    #[serde(default)]
    pub picked: bool,
    /// Unix seconds.
    pub started_at: u64,
    /// Fetched from a free source instead of Soulseek.
    #[serde(default)]
    pub free: Option<FreeSource>,
    /// Fetched with the outside downloader, as a fallback: its name.
    #[serde(default)]
    pub external: Option<String>,
}

/// A copy someone can pick when there's no complete one, and what's wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HuntOption {
    pub candidate: Candidate,
    /// Tracks of the album it has.
    pub matched: u32,
    pub expected: u32,
    pub problems: Vec<String>,
}

/// An album delune is getting the best copy of: `GET /api/v1/hunts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[allow(clippy::struct_excessive_bools, reason = "independent facts about a hunt, each saved")]
pub struct Hunt {
    pub id: String,
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    /// The release's tracklist every copy is checked against.
    pub tracks: Vec<HuntTrack>,
    pub requested_by: String,
    /// Unix seconds.
    pub created_at: u64,
    pub status: HuntStatus,
    /// The least a copy may be.
    pub min_quality: MinQuality,
    /// Every source tried, oldest first.
    pub attempts: Vec<HuntAttempt>,
    /// The closest copies, when there's no complete one.
    pub options: Vec<HuntOption>,
    /// The download in progress or in Review.
    pub download_id: Option<String>,
    /// The playlist it came from, if any.
    pub playlist: Option<String>,
    /// Something worth knowing about how it's going.
    pub message: Option<String>,
    /// Unix seconds.
    pub last_searched: Option<u64>,
    /// Copies turned up, but none lossless. `options` then holds the best lossy
    /// ones, which are only ever got when someone picks one.
    #[serde(default)]
    pub no_flac: bool,
    /// The album on Deezer, once found, so its tracklist can be asked for again when
    /// it couldn't be read.
    #[serde(default)]
    pub deezer_id: Option<u64>,
    /// `tracks` is only a guess from the copies on offer; Deezer's tracklist replaces
    /// it once found.
    #[serde(default)]
    pub tracks_guessed: bool,
    /// A free, legal lossless copy found outside Soulseek. Nothing is fetched until
    /// someone asks (`POST /api/v1/hunts/{id}/free`).
    #[serde(default)]
    pub free_offer: Option<FreeOffer>,
    /// Sources someone said "not now" to; they aren't offered for this album again.
    #[serde(default)]
    pub free_declined: Vec<FreeSource>,
    /// Just asked for: its tracklist and whether the library has it are being looked
    /// up in the background, before the search starts. `status` is `searching`
    /// meanwhile. An album the library already has ends `done`, with a `message`.
    #[serde(default)]
    pub looking_up: bool,
    /// The outside downloader was tried (or refused) for this hunt: it's only ever
    /// tried once.
    #[serde(default)]
    pub fallback_tried: bool,
    /// The integrations were handed this hunt by themselves (or by hand): each service
    /// only once.
    #[serde(default)]
    pub integrations_tried: bool,
    /// Services that haven't really had this hunt yet: over today's limit when it was
    /// handed over, skipped or refused by their turn, or cut off by a restart. The hunt
    /// keeps waiting and goes to them once they're usable again.
    #[serde(default)]
    pub integrations_waiting: Vec<Provider>,
    /// The copies that were on offer when the outside downloader took over. They go
    /// back to `options` (and the hunt back to `needs-pick`) if its fetch fails.
    #[serde(default)]
    pub kept_options: Vec<HuntOption>,
    /// The library album the copy joins, when the hunt was started from one.
    #[serde(default)]
    pub target_album: Option<TargetAlbum>,
    /// `tracks` is only what `target_album` lacks, and nothing else is downloaded.
    #[serde(default)]
    pub only_missing: bool,
}

/// Where a free, legal lossless copy of an album was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum FreeSource {
    /// The Internet Archive's netlabel and live-music collections. delune can fetch it.
    InternetArchive,
    /// Free or name-your-price on Bandcamp. Only ever opened there, never fetched.
    Bandcamp,
}

/// A hunt's album, whole and lossless, free from somewhere other than Soulseek.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FreeOffer {
    pub source: FreeSource,
    /// Its page there.
    pub url: String,
    /// Unix seconds.
    pub found_at: u64,
}

/// `POST /api/v1/hunts`: get the best complete copy of an album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HuntRequest {
    pub artist: String,
    pub album: String,
    #[serde(default)]
    pub year: Option<u16>,
    #[serde(default)]
    pub cover: Option<String>,
    /// The album on Deezer, when the client knows it; its tracklist is used.
    #[serde(default)]
    pub deezer_id: Option<u64>,
    /// The tracklist, when the client already has it. Otherwise it's looked up.
    #[serde(default)]
    pub tracks: Vec<HuntTrack>,
    /// Never below lossless for a hunt.
    #[serde(default)]
    pub min_quality: MinQuality,
    #[serde(default)]
    pub playlist: Option<String>,
    /// Get it even though the library already has every track.
    #[serde(default)]
    pub again: bool,
    /// Where to get it: Soulseek, or straight from the outside downloader (which
    /// needs the settings permission and a downloader that's ready).
    #[serde(default)]
    pub via: HuntVia,
    /// The library album to fill in, when started from one (see [`TargetAlbum`]).
    #[serde(default)]
    pub target_album: Option<TargetAlbum>,
}

/// Where a new hunt gets its copy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum HuntVia {
    /// Search Soulseek for the best complete copy.
    #[default]
    Soulseek,
    /// Hand the album to the outside downloader straight away.
    External,
}

/// `POST /api/v1/hunts/{id}/pick`: take one of the options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HuntPick {
    /// The option's [`Candidate::id`].
    pub candidate_id: String,
}

/// `POST /api/v1/hunts/batch`: how many hunts started and how many were already going.
/// Each new hunt is `looking_up` at first; one for an album the library already has
/// whole ends `done`, saying so in its `message`. `in_library` counts albums skipped
/// before a hunt started, which the batch endpoint no longer does: it's 0 there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HuntBatch {
    pub started: u32,
    pub already: u32,
    #[serde(default)]
    pub in_library: u32,
}

/// `GET /api/v1/playlists/albums?url=…`: a playlist as the albums its songs are on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PlaylistAlbums {
    pub provider: Provider,
    pub title: String,
    /// Each album once, in the order its first song appears.
    pub albums: Vec<PlaylistAlbum>,
    /// Songs whose album couldn't be found.
    pub unmatched: Vec<ResolvedTrack>,
    /// Songs in the playlist.
    pub songs: u32,
}

/// `POST /api/v1/playlists/navidrome`: make a pasted playlist into a Navidrome
/// playlist, or bring the one made from it before up to date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NavidromePlaylistRequest {
    /// A Spotify, Deezer or Apple Music playlist link.
    pub url: String,
}

/// The Navidrome playlist made from a pasted one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NavidromePlaylist {
    /// Navidrome's id for it.
    pub id: String,
    pub name: String,
    /// Songs on it, in the original's order.
    pub added: u32,
    /// The original's songs the library doesn't have (yet).
    pub missing: u32,
}

/// An album some of a playlist's songs are on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PlaylistAlbum {
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub deezer_id: Option<u64>,
    pub track_count: Option<u32>,
    /// The playlist's songs on it.
    pub songs: Vec<String>,
    /// The library has every track already.
    pub in_library: bool,
    /// How many of its tracks the library has, when it has some.
    #[serde(default)]
    pub owned_tracks: u32,
}

/// `POST /api/v1/playlists/saved`: keep a pasted playlist, with the albums its songs
/// were found on (what `GET /api/v1/playlists/albums` answered).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavePlaylistRequest {
    /// A Spotify, Deezer or Apple Music playlist link.
    pub url: String,
    pub albums: Vec<PlaylistAlbum>,
}

/// What's to be done about an album some of a saved playlist's songs are missing from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum MissingState {
    /// Nobody is getting it yet.
    NotStarted,
    /// Free FLAC on the Internet Archive, fetched when someone asks.
    FreeFlac,
    /// Free or name-your-price on Bandcamp: only ever opened there.
    Bandcamp,
    /// Looking for a FLAC copy.
    Looking,
    /// Downloading, or being checked.
    Downloading,
    /// Waiting in Review.
    Review,
    /// Only lossy copies turned up. One is got only if someone picks it.
    NoFlac,
    /// No complete copy at one quality; someone can pick the closest.
    NoFullCopy,
    /// Nothing found yet. delune keeps looking.
    NotFound,
}

impl MissingState {
    /// Whether "Get all" gets it: never a lossy copy, never Bandcamp.
    #[must_use]
    pub const fn in_get_all(self) -> bool {
        matches!(self, Self::NotStarted | Self::FreeFlac)
    }
}

/// One song of a saved playlist, in the original's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavedSong {
    pub title: String,
    pub artist: Option<String>,
    pub duration_secs: Option<u32>,
    /// Its album in [`SavedPlaylist::albums`], when one was found.
    pub album: Option<u32>,
    pub in_library: bool,
}

/// An album some of a saved playlist's songs are on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavedAlbum {
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub deezer_id: Option<u64>,
    /// The playlist's songs on it the library doesn't have.
    pub missing: u32,
    /// What's happening about them; none when nothing is missing.
    pub state: Option<MissingState>,
    /// The album hunt getting it, if any.
    pub hunt_id: Option<String>,
    /// Downloaded so far, 0 to 100, while downloading.
    pub progress: Option<u8>,
    /// The free copy's page, for Bandcamp and the Internet Archive.
    pub free_url: Option<String>,
}

/// A pasted playlist someone kept: `GET /api/v1/playlists/saved/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavedPlaylist {
    pub id: String,
    pub owner: String,
    pub title: String,
    pub provider: Option<Provider>,
    /// The link as last pasted.
    pub url: String,
    /// Unix seconds.
    pub created_at: u64,
    pub songs: Vec<SavedSong>,
    pub albums: Vec<SavedAlbum>,
    /// Songs the library doesn't have.
    pub missing: u32,
    /// The Navidrome playlist made from it, if any.
    pub navidrome_id: Option<String>,
    /// That playlist in Navidrome's web app, when its address is set.
    pub navidrome_link: Option<String>,
}

/// One of your saved playlists: `GET /api/v1/playlists/saved`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavedPlaylistSummary {
    pub id: String,
    pub title: String,
    pub provider: Option<Provider>,
    pub songs: u32,
    pub missing: u32,
    /// Up to four album covers, for a mosaic.
    pub covers: Vec<String>,
    /// Unix seconds.
    pub created_at: u64,
}

/// `POST /api/v1/playlists/saved/{id}/get`: get these missing albums. Empty gets
/// every one "Get all" covers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavedPlaylistGet {
    /// Indexes into [`SavedPlaylist::albums`].
    #[serde(default)]
    pub albums: Vec<u32>,
}

/// An artist someone follows. `GET /api/v1/follows`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Follow {
    pub artist: String,
    pub deezer_id: u64,
    pub picture: Option<String>,
    pub added_by: String,
    /// Unix seconds. Releases from before this aren't fetched.
    pub since: u64,
    pub last_checked: Option<u64>,
    /// Releases already put on the wishlist.
    #[serde(default)]
    pub seen: Vec<u64>,
}

/// An album someone follows: tracks missing from the library, and any the artist adds
/// later, go on the wishlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumFollow {
    /// The album's Deezer id.
    pub id: u64,
    pub artist: String,
    pub title: String,
    pub cover: Option<String>,
    pub added_by: String,
    /// Unix seconds.
    pub since: u64,
    pub last_checked: Option<u64>,
    /// Tracks on the album when last checked.
    #[serde(default)]
    pub tracks: u32,
    /// Tracks already put on the wishlist (as comparison keys), so each is asked for once.
    #[serde(default)]
    pub queued: Vec<String>,
}

/// `POST /api/v1/follows/albums`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FollowAlbumRequest {
    pub artist: String,
    pub album: String,
}

/// What a library check can find.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum HealthKind {
    /// One album in several folders.
    SplitAlbum,
    /// The same track more than once in one folder.
    DuplicateTracks,
    /// Tracks in one folder that players show as several albums, or that belong to
    /// another album.
    MixedAlbum,
    /// The same album whole in more than one folder: the best copy has every track the
    /// others have, at least as good.
    DuplicateAlbum,
    /// One folder whose tracks aren't all one quality (format and bitrate band, or bit
    /// depth and sample rate). Only flagged: a fix refuses it.
    MixedQuality,
}

/// One copy of an album the library holds twice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HealthCopy {
    /// Library-relative.
    pub folder: String,
    /// Its worst track's quality.
    pub quality: Option<Quality>,
    pub quality_label: Option<String>,
    pub tracks: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HealthFinding {
    /// Changes whenever the files involved do; a fix needs the current one.
    pub id: String,
    /// Stays the same for the same folders; ignoring a finding uses this.
    pub key: String,
    pub kind: HealthKind,
    /// Library-relative folders; for a split album, the one kept comes first.
    pub folders: Vec<String>,
    /// For duplicate tracks: the copies of each track, library-relative.
    pub duplicates: Vec<Vec<String>>,
    /// How many audio files a fix moves, retags or puts in the trash.
    pub files: u32,
    /// For a mixed album: the album every track will say it's on.
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub album_artist: Option<String>,
    /// For a mixed album: how many tracks get their album tags corrected.
    #[serde(default)]
    pub retag: u32,
    /// For a mixed album: tracks of other albums, which move to those albums' folders.
    #[serde(default)]
    pub strays: Vec<String>,
    /// For a duplicate album: each copy, the one kept first. For mixed quality: each
    /// quality its tracks are at, the most tracks first.
    #[serde(default)]
    pub copies: Vec<HealthCopy>,
}

/// A set of files a fix or an import took out of the library, which can be put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TrashBatch {
    pub id: String,
    /// Unix seconds.
    pub created_at: u64,
    /// What it was, e.g. "Merged 2 folders into Fred again../USB".
    pub label: Option<String>,
    pub changes: Vec<TrashChange>,
    /// Whether the person asking may undo it: what it needs is what its fix needed.
    #[serde(default)]
    pub may_undo: bool,
}

/// One thing a fix or import changed, which putting the batch back undoes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TrashChange {
    /// `removed` (now in the trash), `moved` or `retagged`.
    pub kind: String,
    /// Library-relative.
    pub path: String,
    /// Where a moved file went.
    pub to: Option<String>,
}

/// How far a running library check has got: `done` of `total` albums or tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CheckProgress {
    pub done: u64,
    pub total: u64,
}

/// `GET /api/v1/library/health`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryHealth {
    pub albums: u32,
    pub tracks: u32,
    pub findings: Vec<HealthFinding>,
    pub trash: Vec<TrashBatch>,
    /// Batches in the trash are emptied after this many days.
    pub trash_days: u32,
    /// Findings left out because someone chose to ignore them.
    pub ignored: u32,
    /// A newer check is running; clients hear `library` changed when it's done.
    #[serde(default)]
    pub checking: bool,
    /// When these findings were checked, in seconds since 1970; none before the first.
    #[serde(default)]
    pub checked_at: Option<u64>,
    /// Why the last check failed, when it did; what's shown is from the one before.
    #[serde(default)]
    pub error: Option<String>,
    /// How far the running check has got.
    #[serde(default)]
    pub progress: Option<CheckProgress>,
    /// While the first check runs: what it has found so far, albums held twice first.
    #[serde(default)]
    pub partial: Vec<HealthFinding>,
}

/// How one library check stands, without its list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryCheck {
    /// How many its page lists. Until the first check is done, how many it has found so far.
    pub found: u32,
    pub checking: bool,
    /// How far the running check has got.
    pub progress: Option<CheckProgress>,
    /// When a check last finished, in seconds since 1970. None before that, so `found` 0 isn't "nothing to fix".
    pub checked_at: Option<u64>,
    /// Why the last check failed, when it did; `found` is from the one before.
    pub error: Option<String>,
}

/// A trash batch without its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RecentChange {
    /// `POST /library/trash/{id}/restore` undoes it.
    pub id: String,
    /// Seconds since 1970.
    pub created_at: u64,
    pub label: Option<String>,
    /// Whether the person asking may undo it: what it needs is what its fix needed.
    #[serde(default)]
    pub may_undo: bool,
}

/// `GET /api/v1/library/checks`: Settings > Library at a glance, from the last checks. What someone may not see, or
/// isn't known yet, is null.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryChecks {
    pub albums: Option<u32>,
    pub duplicates: Option<LibraryCheck>,
    pub split_albums: Option<LibraryCheck>,
    pub mixed_quality: Option<LibraryCheck>,
    pub tags: Option<LibraryCheck>,
    /// What `POST /library/fix-all` would fix now, by finding: one per album, and nothing that's only flagged, can't be
    /// fixed, isn't this person's to fix or is being fixed already.
    pub fixable: Vec<String>,
    /// Albums nobody has played.
    pub unplayed: Option<u32>,
    /// Albums a better copy could replace.
    pub upgrades: Option<u32>,
    pub library_bytes: Option<u64>,
    /// The last few fixes, newest first.
    pub changes: Vec<RecentChange>,
    /// Findings left out because someone chose to ignore them.
    pub ignored: u32,
}

/// `POST /api/v1/library/health/ignore`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HealthIgnoreRequest {
    pub key: String,
}

/// `POST /api/v1/library/health/fix`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HealthFixRequest {
    pub id: String,
}

/// Which downloads `POST /api/v1/downloads/clear` forgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ClearWhich {
    /// Imported into the library.
    Finished,
    /// Failed or stopped.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ClearDownloads {
    pub which: ClearWhich,
}

/// How many downloads a bulk action touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BulkResult {
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HealthFixed {
    pub moved: u32,
    pub trashed: u32,
    pub retagged: u32,
    /// Restore this batch to undo the fix.
    pub batch: String,
}

/// `POST /api/v1/library/trash/{id}/restore`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TrashRestored {
    /// Files that couldn't go back because their place is taken; they stay in the trash.
    pub left: Vec<String>,
}

/// What's wrong with an album's cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum CoverProblem {
    Missing,
    /// Smaller than 500 pixels a side.
    Small,
}

/// Which tag a proposed change sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum TagField {
    Year,
    AlbumArtist,
    Title,
}

/// One tag a fix would change, from what it says now to what MusicBrainz or Deezer say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TagChange {
    pub field: TagField,
    /// For a title: the track's file, library-relative. Album tags change on every track.
    pub file: Option<String>,
    pub from: Option<String>,
    pub to: String,
}

/// An album whose tags or cover a fix would correct. Only what's listed changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TagFinding {
    /// Changes whenever the album's files do; a fix needs the current one.
    pub id: String,
    /// Library-relative.
    pub folder: String,
    pub artist: String,
    pub album: String,
    pub cover_problem: Option<CoverProblem>,
    /// The cover a fix saves, as a same-origin image address.
    pub cover: Option<String>,
    pub changes: Vec<TagChange>,
}

/// `GET /api/v1/library/tags`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryTags {
    pub albums: u32,
    pub findings: Vec<TagFinding>,
    /// Albums with something missing that MusicBrainz and Deezer had nothing for.
    pub unmatched: u32,
    /// A newer check is running; clients hear `library` changed when it's done.
    #[serde(default)]
    pub checking: bool,
    /// When these findings were checked, in seconds since 1970; none before the first.
    #[serde(default)]
    pub checked_at: Option<u64>,
    /// Why the last check failed, when it did; what's shown is from the one before.
    #[serde(default)]
    pub error: Option<String>,
    /// How far the running check has got.
    #[serde(default)]
    pub progress: Option<CheckProgress>,
}

/// `POST /api/v1/library/tags/fix`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TagFixRequest {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TagFixed {
    pub retagged: u32,
    pub cover: bool,
    /// Restore this batch to undo the fix.
    pub batch: String,
}

/// An album-level tag the Split albums check compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum AlbumTag {
    Album,
    AlbumArtist,
    AlbumArtistSort,
    Date,
    ReleaseDate,
    OriginalDate,
    Year,
    ReleaseId,
    ReleaseGroupId,
    ReleaseArtistId,
    ReleaseType,
    Version,
    Label,
    Catalog,
    DiscTotal,
    Advisory,
    /// A track's disc number, set from the disc its album's name says ("… CD2").
    Disc,
    /// A track's number, set where a fix numbers one part on from another.
    Track,
    /// How many tracks a track's disc has, set with its number.
    TrackTotal,
}

/// One tag on one track: what it says now and what the fix makes it. Empty means no tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitTagChange {
    pub tag: AlbumTag,
    pub from: Vec<String>,
    pub to: Vec<String>,
}

/// One track a fix would retag, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitFileChange {
    /// Library-relative.
    pub file: String,
    pub changes: Vec<SplitTagChange>,
}

/// Why a split album can't be fixed from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum SplitBlocked {
    /// Tracks of another album are mixed in: Library check's mixed-album fix sorts it.
    OtherAlbum,
    /// More than one copy of some tracks: Duplicates sorts it.
    Copies,
    /// Too many tracks for one fix.
    TooBig,
    /// No album artist, and guests in the artist: Tags and covers looks it up.
    NoAlbumArtist,
    /// Its parts number different songs the same, and nothing shows which comes first:
    /// as one album, two songs would share a track.
    Crowded,
}

/// An album Navidrome shows as several, because its tracks disagree on album tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitFinding {
    /// Changes whenever one of its tracks does; a fix needs the current one.
    pub id: String,
    pub artist: String,
    pub album: String,
    /// Library-relative, the fullest first: its cover is `folders[0]`'s.
    pub folders: Vec<String>,
    pub tracks: u32,
    /// How many albums Navidrome shows it as.
    pub pieces: u32,
    /// The tags the tracks disagree on.
    pub differs: Vec<AlbumTag>,
    pub blocked: Option<SplitBlocked>,
    /// The fix as a dry run: only the tracks and tags it changes.
    pub changes: Vec<SplitFileChange>,
    /// Why it shows as several albums: tags that disagree, or folders.
    #[serde(default)]
    pub kind: SplitKind,
    /// In several folders: the one the fix moves every track into.
    #[serde(default)]
    pub into: Option<String>,
    /// Songs held in two folders: the worse copies, which the fix puts in the trash.
    #[serde(default)]
    pub extra: Vec<String>,
    /// Maybe one album, maybe two of one name: fixed only when someone picks it.
    #[serde(default)]
    pub asks: bool,
    /// Spelt two ways with nothing to tell which is right: the fix keeps the name
    /// picked from these. `changes` and `into` stay empty; `plans` holds each name's fix.
    #[serde(default)]
    pub spellings: Vec<String>,
    /// With `spellings`, what the fix does for each, in their order.
    #[serde(default)]
    pub plans: Vec<SplitPlan>,
    /// Blocked as `crowded`: the fix that puts each piece after the other, renumbered.
    #[serde(default)]
    pub orders: Vec<SplitOrder>,
}

/// A fix of a crowded album putting the piece `after` after the piece `first`: exactly this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitOrder {
    pub after: String,
    pub first: String,
    /// The name it keeps, where the pieces' names differ: pressing it picks that name too.
    #[serde(default)]
    pub keep: Option<String>,
    /// The folder every track ends up in.
    pub into: Option<String>,
    pub changes: Vec<SplitFileChange>,
}

/// What a fix of an album spelt two ways does when it keeps `spelling`: exactly this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitPlan {
    pub spelling: String,
    /// The folder every track ends up in.
    pub into: Option<String>,
    pub changes: Vec<SplitFileChange>,
}

/// Why an album shows as several in Navidrome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SplitKind {
    /// Its tracks disagree on album tags; the fix retags them.
    #[default]
    Tags,
    /// It's in several folders; the fix moves the tracks into the first.
    Folders,
    /// One folder whose tracks disagree on their album, or hold another album's; the
    /// fix makes them agree and moves strays to their own albums.
    Mixed,
}

/// `GET /api/v1/library/splits`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibrarySplits {
    /// Albums as Navidrome counts them.
    pub albums: u32,
    pub tracks: u32,
    pub findings: Vec<SplitFinding>,
    /// A newer check is running; clients hear `library` changed when it's done.
    pub checking: bool,
    /// When these findings were checked, in seconds since 1970; none before the first.
    pub checked_at: Option<u64>,
    /// Why the last check failed, when it did; what's shown is from the one before.
    #[serde(default)]
    pub error: Option<String>,
    /// How far the running check has got.
    #[serde(default)]
    pub progress: Option<CheckProgress>,
}

/// `POST /api/v1/library/splits/fix`: retag one split album exactly as its dry run says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitFixRequest {
    pub id: String,
    /// Must be `true`: the fix rewrites tags in the library's files.
    #[serde(default)]
    pub confirm: bool,
    /// One of the finding's `spellings`, when it has them: the name it keeps.
    #[serde(default)]
    pub keep: Option<String>,
    /// One of the finding's `orders`, by its `after`: the piece put after the other.
    #[serde(default)]
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SplitFixed {
    pub retagged: u32,
    /// Restore this batch to put the old tags back.
    pub batch: String,
    /// Where the old tags were saved, library-relative.
    pub backup: String,
}

/// What a library job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum LibraryJobKind {
    HealthFix,
    HealthFixAll,
    SplitFix,
    SplitFixAll,
    /// Every duplicate and split album at once.
    Tidy,
    /// Everything the library checks can fix at once.
    FixAll,
    TagFix,
    UnplayedRemove,
    UnplayedUndo,
    TrashRestore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum LibraryJobState {
    Running,
    Done,
    Failed,
}

/// A library fix running in the background. Fixes answer `202` with this at once;
/// clients hear `library` changed as it goes and when it ends, and read it again at
/// `GET /api/v1/library/jobs/{id}`. Only the person who started it can see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryJob {
    pub id: String,
    pub kind: LibraryJobKind,
    pub state: LibraryJobState,
    /// What it does, in a few words: "Kept the best copy of Kid A by Radiohead".
    pub label: String,
    /// The findings, album or batch it acts on, so their rows can show it's fixing.
    pub items: Vec<String>,
    /// How many of `items` it has done, while it runs.
    pub progress: Option<CheckProgress>,
    /// Items fixed.
    pub fixed: u32,
    /// Items left alone because they changed since the check (they come up again).
    pub skipped: u32,
    /// Restore this trash batch to undo the whole job.
    pub batch: Option<String>,
    /// After a restore: files that couldn't go back because their place is taken.
    pub left: Vec<String>,
    /// Why it failed.
    pub error: Option<String>,
    /// The error's code: `changed`, `blocked`, `fix-failed`, `no-cover`, `not-found`.
    pub code: Option<String>,
    /// Seconds since 1970.
    pub started_at: u64,
    pub finished_at: Option<u64>,
}

/// `GET /api/v1/library/jobs`: your library jobs from the last hour, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryJobs {
    pub jobs: Vec<LibraryJob>,
}

/// `POST /api/v1/library/health/fix-all`, `/library/splits/fix-all`, `/library/tidy` and `/library/fix-all`:
/// fix these findings from the last checks (none named: every one listed, except for
/// `/library/fix-all`, where none is none) as one job with one trash batch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FixAllRequest {
    #[serde(default)]
    pub ids: Vec<String>,
    /// Must be `true`: one confirmation covers the whole job.
    #[serde(default)]
    pub confirm: bool,
}

/// How much of the library came in through one person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PersonStorage {
    pub username: String,
    pub bytes: u64,
    pub albums: u32,
}

/// An album and its size on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumSize {
    /// Library-relative.
    pub folder: String,
    pub artist: String,
    pub album: String,
    pub bytes: u64,
}

/// `GET /api/v1/library/storage`: what the library takes on disk, and whose requests
/// brought it. People who don't manage others see only their own row and no totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryStorage {
    /// The whole library, for people who manage others.
    pub library_bytes: Option<u64>,
    /// The disk the library is on.
    pub disk_bytes: Option<u64>,
    pub disk_free_bytes: Option<u64>,
    /// Biggest first.
    pub people: Vec<PersonStorage>,
    /// The biggest albums, for people who manage others.
    pub biggest: Vec<AlbumSize>,
    /// Unix seconds when it was measured.
    pub measured_at: u64,
}

/// An album in the library that nobody has played, as far as delune can see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnplayedAlbum {
    /// Navidrome's album id.
    pub id: String,
    /// Library-relative.
    pub folder: String,
    pub artist: String,
    pub album: String,
    pub bytes: u64,
    /// Unix seconds when Navidrome first saw it.
    pub added_at: Option<u64>,
    /// `/api/v1/library/cover/...`.
    pub cover: Option<String>,
    /// Whose request brought it in, when delune imported it.
    pub owner: Option<String>,
}

/// `GET /api/v1/library/unplayed`: albums nobody has played, biggest first. Only the
/// ones you may remove: everyone's with the delete permission, else your own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnplayedAlbums {
    pub albums: Vec<UnplayedAlbum>,
    /// Unix seconds when it was worked out.
    pub measured_at: u64,
}

/// `DELETE /api/v1/library/unplayed/{id}`: the album went to the trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnplayedRemoved {
    /// `POST /api/v1/library/unplayed/undo/{batch}` puts it back.
    pub batch: String,
}

/// `GET /api/v1/session/listenbrainz`: the ListenBrainz account whose listens feed
/// your Explore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ListenBrainzAccount {
    pub username: Option<String>,
}

/// `PUT /api/v1/session/listenbrainz`: the user token from
/// listenbrainz.org/settings, used once to learn whose account it is. It isn't kept.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LinkListenBrainz {
    pub token: String,
}

/// Leaves the token out, so it can't end up in a log.
impl std::fmt::Debug for LinkListenBrainz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkListenBrainz").finish_non_exhaustive()
    }
}

/// `POST /api/v1/uploads/sessions`: an upload sent in pieces, so no single request is
/// large (proxies such as Cloudflare refuse big bodies, and time out slow ones).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadSession {
    pub id: String,
    /// The largest piece one request may carry, in bytes.
    pub max_chunk: u64,
}

/// How much of one file in an upload session has arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadReceived {
    pub received: u64,
}

/// `POST /api/v1/uploads/sessions/{id}/finish`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FinishUpload {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    /// Keep the album complete from now on.
    #[serde(default)]
    pub follow: bool,
    /// The library album these tracks fill in (see [`TargetAlbum`]).
    #[serde(default)]
    pub target_album: Option<TargetAlbum>,
    /// Each file's size, by index, as the sender has it. When given, an upload missing any of
    /// it isn't finished: the answer is a 409 with what has arrived ([`UploadIncomplete`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<u64>>,
}

/// A finish refused because some file hasn't all arrived: how much of each has, by index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadIncomplete {
    pub code: String,
    pub received: Vec<u64>,
}

/// A release from an artist someone follows, for the radar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools, reason = "independent facts shown as badges")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RadarRelease {
    /// Deezer's album id.
    pub id: u64,
    pub artist: String,
    pub title: String,
    /// `album`, `ep` or `single`.
    pub kind: String,
    /// `YYYY-MM-DD`.
    pub release_date: String,
    /// Not out yet.
    pub upcoming: bool,
    pub cover: Option<String>,
    pub in_library: bool,
    /// On the wishlist.
    pub wished: bool,
    /// A copy is downloading or waiting for review.
    pub downloading: bool,
}

/// `PATCH /api/v1/wishlist/{id}`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WishlistUpdate {
    pub auto_download: Option<bool>,
    pub min_quality: Option<MinQuality>,
    pub paused: Option<bool>,
}

/// A link someone pasted, resolved to the release or track it points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResolvedLink {
    pub provider: Provider,
    pub kind: EntityKind,
    /// The album, track, artist or playlist name.
    pub title: String,
    pub artist: Option<String>,
    /// For a track: the album it's from, when the service says.
    pub album: Option<String>,
    pub year: Option<u16>,
    /// The tracklist, for albums and playlists whose service lists one.
    pub tracks: Vec<ResolvedTrack>,
    /// What delune searches Soulseek for.
    pub query: String,
    /// The album's barcode, when the service gives it.
    #[serde(default)]
    pub upc: Option<String>,
    /// The track's ISRC, when the service gives it.
    #[serde(default)]
    pub isrc: Option<String>,
    /// The same release on MusicBrainz, when it could be matched.
    #[serde(default)]
    pub musicbrainz: Option<MusicBrainzMatch>,
}

impl ResolvedLink {
    /// How many tracks the album has, when this is an album with a tracklist: what
    /// search results are judged complete against.
    #[must_use]
    pub fn release_tracks(&self) -> Option<u32> {
        (self.kind == EntityKind::Album && !self.tracks.is_empty())
            .then(|| u32::try_from(self.tracks.len()).unwrap_or(u32::MAX))
    }
}

/// A release found on MusicBrainz for a link from another service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MusicBrainzMatch {
    /// The exact release, when matched by barcode or ISRC.
    pub release_id: Option<String>,
    pub release_group_id: String,
    pub title: String,
    pub artist: Option<String>,
    /// When the release first came out, whichever edition the link is.
    pub original_year: Option<u16>,
    pub matched_by: MatchedBy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum MatchedBy {
    Barcode,
    Isrc,
    /// Title and artist, when both matched exactly.
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResolvedTrack {
    pub title: String,
    pub artist: Option<String>,
    /// The album it's on, for playlists whose service says.
    #[serde(default)]
    pub album: Option<String>,
    pub duration_secs: Option<u32>,
}

/// `GET /api/v1/music/artist`: an artist, their releases and what the library has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ArtistInfo {
    pub name: String,
    pub picture: Option<String>,
    /// How many people follow them on Deezer, as a rough sense of scale.
    pub listeners: Option<u64>,
    /// Their releases, newest first.
    pub albums: Vec<ArtistAlbum>,
    /// What Navidrome already has by them.
    pub in_library: Vec<LibraryAlbum>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ArtistAlbum {
    pub title: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    /// `album`, `ep` or `single`.
    pub kind: String,
    pub in_library: bool,
}

/// An album Navidrome has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryAlbum {
    pub id: String,
    pub title: String,
    pub year: Option<u16>,
    pub track_count: u32,
}

/// `GET /api/v1/music/search`: artists and albums matching what someone is typing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MusicSearch {
    pub artists: Vec<ArtistHit>,
    pub albums: Vec<AlbumHit>,
    /// What was typed, when the results are for it with its typos fixed instead
    /// ("radiohed" finds Radiohead). `None` when the results are for what was typed.
    /// Ask again with `exact=true` to search for it as typed.
    #[serde(default)]
    pub corrected_from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ArtistHit {
    pub name: String,
    pub picture: Option<String>,
    /// Followers on Deezer, as a rough sense of scale.
    pub listeners: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumHit {
    pub title: String,
    pub artist: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub track_count: Option<u32>,
}

/// `GET /api/v1/music/album`: one album, whether you have it or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumInfo {
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub tracks: Vec<AlbumTrack>,
    pub in_library: LibraryMatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumTrack {
    pub position: u32,
    pub title: String,
    pub artist: Option<String>,
    pub duration_secs: Option<u32>,
    /// The song on Deezer, so one song can be fetched on its own.
    #[serde(default)]
    pub deezer_id: Option<u64>,
}

/// `GET /api/v1/library/album`: whether an album is already in Navidrome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryMatch {
    pub state: LibraryState,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub year: Option<u16>,
    /// Tracks the library has, in disc and track order.
    pub tracks: Vec<LibraryTrack>,
    /// Quality of the library copy (the lowest across its tracks).
    pub quality_label: Option<String>,
    /// The same, to compare with a copy about to be downloaded.
    #[serde(default)]
    pub quality: Option<Quality>,
    /// The album's page in Navidrome's web app, to play it there, when its address is known.
    #[serde(default)]
    pub navidrome_link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum LibraryState {
    /// No Navidrome configured, or it couldn't be reached.
    Unknown,
    NotInLibrary,
    InLibrary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryTrack {
    pub title: String,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    #[serde(default)]
    pub duration_secs: Option<u32>,
}

/// `GET /api/v1/library/album/songs`: a library album's whole tracklist, the songs it
/// lacks included, and how getting those is going.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumSongs {
    /// The library's copy. When it isn't `in-library`, there are no `songs`.
    pub library: LibraryMatch,
    pub tracklist: TracklistState,
    /// Every song in order. Only the library's own until `tracklist` is `known`.
    pub songs: Vec<AlbumSong>,
    /// Whether whoever asked may get the missing songs, and there's somewhere to get
    /// them from (`POST /api/v1/library/album/missing`).
    pub can_get: bool,
    /// Missing songs on their way; none when nothing is.
    pub getting: Option<SongsOnTheWay>,
}

/// Whether delune knows an album's real tracklist, to tell what's missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum TracklistState {
    /// Being looked up; ask again in a moment.
    Looking,
    Known,
    /// The catalogue doesn't have this edition, or couldn't be asked. Nothing is missing
    /// as far as anyone can tell.
    Unknown,
}

/// One song of a library album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlbumSong {
    pub disc: u32,
    pub position: u32,
    pub title: String,
    pub artist: Option<String>,
    pub duration_secs: Option<u32>,
    /// The song on Deezer, so it can be fetched on its own.
    pub deezer_id: Option<u64>,
    pub state: SongState,
    /// How much of it has come, while `getting`, when that's known.
    pub percent: Option<u8>,
}

/// Where one song of a library album is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SongState {
    /// In the library.
    Have,
    Missing,
    /// Asked for, and not coming yet.
    Waiting,
    Getting,
    /// Here, and being checked before it joins the album.
    Here,
    /// Joined the album just now.
    Added,
    /// Here, and waiting for someone in Review.
    InReview,
    /// Asked for, and nobody had it. It can be asked for again.
    NotFound,
}

/// How many of the songs asked for are here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SongsOnTheWay {
    pub done: u32,
    pub of: u32,
}

/// Events streamed by `GET /api/v1/search` (Server-Sent Events, JSON data).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum SearchEvent {
    /// A pasted link, understood. Sent before `started`, which then carries the
    /// text delune searches Soulseek for.
    Resolved {
        link: Box<ResolvedLink>,
    },
    Started {
        query: String,
        timeout_secs: u32,
        /// What was typed, when this search is for it with its typos fixed (`query`)
        /// because as typed it found nothing or little. Search again with
        /// `exact=true` for it as typed.
        #[serde(default)]
        corrected_from: Option<String>,
    },
    /// New candidates from one peer. Clients merge and sort.
    Candidates {
        items: Vec<Candidate>,
    },
    Finished {
        peers: u32,
        candidates: u32,
    },
    Failed {
        error: ApiError,
    },
}

// ---------------------------------------------------------------------------------
// Explore: album suggestions built from what each person plays

/// Where someone's Explore has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ExploreStatus {
    /// Picks are ready.
    Ready,
    /// Picks are being worked out; any earlier ones are still shown.
    Building,
    /// delune can't see this person's plays yet. Only older servers send this:
    /// newer ones build from the library instead.
    NeedsPlays,
    /// Signing in again lets delune see their plays. Picks from the library still
    /// come with it.
    NeedsSignIn,
    /// The library is empty, or nothing new turned up.
    NotEnough,
}

/// Why someone's Explore is built from the library, for diagnosis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ExploreReason {
    /// delune has no Navidrome connection.
    NoNavidrome,
    /// Navidrome is older than 0.65, which makes API keys.
    NavidromeTooOld,
    /// Navidrome wouldn't make them a key at their last sign-in.
    KeyCreateFailed,
    /// The key was made but didn't work when tried.
    KeyCheckFailed,
    /// The key worked, then Navidrome turned it down reading their plays.
    KeyRejectedOnRead,
    /// No key yet: they haven't signed in with a password since keys came in.
    NoKey,
    /// Their plays couldn't be read just now.
    PlaysUnreadable,
    /// Their plays can be seen, but there are too few.
    NoPlaysYet,
    /// They're delune's own Navidrome account, which has too few plays.
    OwnAccountNoPlays,
}

/// What a row of picks is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ExploreRowKind {
    /// "Because you play {album}" (or "have", when built from the library):
    /// artists like that album's.
    Because,
    /// More albums by artists the person already plays.
    MoreFrom,
}

/// Where a pick is, once someone acted on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum PickState {
    /// A hunt for it is going.
    Getting,
    /// Asked for, waiting on someone who may approve.
    Requested,
}

/// One of a person's most played albums, which their picks are built from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Seed {
    /// Stable id: the album's id in Navidrome.
    pub key: String,
    pub artist: String,
    pub album: String,
    pub plays: u32,
    /// The album's cover, served by delune.
    pub cover: Option<String>,
    /// The person asked for this album not to shape their picks.
    pub left_out: bool,
}

/// An album suggested to someone. Never one the library has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Pick {
    /// Stable id, like `deezer:302127`.
    pub id: String,
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    /// The album's cover, served by delune.
    pub cover: Option<String>,
    pub deezer_album: Option<u64>,
    /// Titles of the person's albums that led here, most telling first.
    pub because: Vec<String>,
    pub tracks: Option<u32>,
    pub duration_secs: Option<u32>,
    pub state: Option<PickState>,
}

/// A row of picks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExploreRow {
    pub kind: ExploreRowKind,
    /// The album a `because` row is about.
    pub seed: Option<Seed>,
    pub picks: Vec<Pick>,
}

/// `GET /api/v1/explore`: the caller's own album suggestions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Explore {
    pub status: ExploreStatus,
    /// Unix seconds; 0 before the first build.
    pub generated_at: u64,
    pub hero: Option<Pick>,
    pub rows: Vec<ExploreRow>,
    pub seeds: Vec<Seed>,
    /// Built from the library (starred, best rated, then newest albums) because
    /// this person's plays can't be seen or are too few.
    #[serde(default)]
    pub from_library: bool,
    /// Why it's built from the library.
    #[serde(default)]
    pub reason: Option<ExploreReason>,
    /// The step that failed and what Navidrome said, like `ping-failed: (44) ...`.
    /// Never holds a key, password or address. For admins diagnosing.
    #[serde(default)]
    pub reason_detail: Option<String>,
    /// Unix seconds of the last try at making this person a key.
    #[serde(default)]
    pub reason_at: Option<u64>,
    /// New albums and EPs out lately from artists this person follows or plays, newest
    /// first. Their ids (`release:302127`) work with the pick routes like any other.
    #[serde(default)]
    pub new_releases: Vec<Pick>,
    /// Upcoming concerts near `concert_city` by artists this person plays, soonest first.
    #[serde(default)]
    pub concerts: Vec<Concert>,
    /// The city this person set for concerts, when they did.
    #[serde(default)]
    pub concert_city: Option<String>,
    /// More shelves, strongest first: similar artists, sound-alikes, genres, decades,
    /// rediscoveries, friends and the server. Each opens a page that keeps going
    /// (`GET /api/v1/explore/shelf/{id}`).
    #[serde(default)]
    pub shelves: Vec<Shelf>,
}

/// What a shelf on Explore is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ShelfKind {
    /// "Because you play {album}": the row's picks, then albums by artists like its artist.
    Because,
    /// "Similar to {artist}": albums by artists like one the person plays.
    Similar,
    /// "Sounds like {album}": library albums whose songs sound like it (Navidrome's
    /// similar songs, from AudioMuse-AI when it's installed).
    SoundsLike,
    /// A genre the person plays, from Deezer's charts and new releases in it.
    Genre,
    /// A decade the person plays, from the library.
    Decade,
    /// Albums the person loved and hasn't played in months.
    Rediscover,
    /// What people who share their listening are playing.
    Friends,
    /// Most played on this server, counting only people who share their listening.
    Popular,
    /// Newest in the library.
    JustAdded,
    /// Deezer's album chart.
    Chart,
}

/// An album on a shelf: one the library has (play it), or one it doesn't (get it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShelfItem {
    /// `deezer:302127` when the library doesn't have it (the pick routes take it), else
    /// `library:{navidrome album id}`.
    pub id: String,
    pub artist: String,
    pub album: String,
    pub year: Option<u16>,
    /// Served by delune.
    pub cover: Option<String>,
    pub deezer_album: Option<u64>,
    /// Navidrome's id for it, when the library has it.
    pub library_album: Option<String>,
    /// Where it plays in Navidrome, when the library has it and Navidrome's address is set.
    pub navidrome_link: Option<String>,
    /// On Friends: the first name of who is playing it.
    #[serde(default)]
    pub by: Option<String>,
    pub state: Option<PickState>,
}

/// A shelf on Explore, with its first items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Shelf {
    /// Like `similar:1234` or `decade:1990`.
    pub id: String,
    pub kind: ShelfKind,
    /// Like "Similar to Burial" or "1990s".
    pub title: String,
    pub items: Vec<ShelfItem>,
}

/// `GET /api/v1/explore/shelf/{id}`: a page of a shelf. Pass `next` back as `cursor`
/// for the page after; none means the shelf has run out. A shelf never shows the same
/// album twice between a first page and the pages after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShelfPage {
    pub id: String,
    pub kind: ShelfKind,
    pub title: String,
    pub items: Vec<ShelfItem>,
    pub next: Option<String>,
}

/// An upcoming concert by an artist someone plays, near the city they set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Concert {
    /// Stable id, like `tm:G5vYZ9pQx`.
    pub id: String,
    pub artist: String,
    /// The local date, `2027-03-14`.
    pub date: String,
    /// The local start time, `20:00`, when it's known.
    pub time: Option<String>,
    pub venue: Option<String>,
    pub city: Option<String>,
    /// Where to buy tickets: always an `https` address on the ticket seller's site.
    pub tickets: Option<String>,
}

/// `GET /api/v1/concerts`: your concert city and the concerts near it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Concerts {
    /// Whether this server can look concerts up (it was given a Ticketmaster key).
    pub available: bool,
    /// Your city; none means concert alerts are off.
    pub city: Option<String>,
    /// Soonest first.
    pub concerts: Vec<Concert>,
}

/// `PUT /api/v1/concerts/city`: turn concert alerts on for a city, or off with none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ConcertCity {
    pub city: Option<String>,
}

/// A library album that a better copy could replace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UpgradeAlbum {
    /// The album's id in Navidrome.
    pub id: String,
    pub artist: String,
    pub title: String,
    pub year: Option<u16>,
    /// Served by delune.
    pub cover: Option<String>,
    /// What the library has, like `MP3 320` or `FLAC 16/44.1`.
    pub quality: String,
    /// Some of its tracks are lossy (otherwise it's CD quality and hi-res is wanted).
    pub lossy: bool,
    /// What an upgrade hunts for.
    pub target: MinQuality,
    /// A better copy found on Soulseek ahead of time, like `FLAC 24/96`; none until one
    /// turns up. Upgrade then gets it.
    #[serde(default)]
    pub better: Option<String>,
}

/// `GET /api/v1/library/upgrades`: library albums a better copy could replace. Found by a
/// slow daily walk through the library; nothing is replaced until someone imports the
/// new copy from review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Upgrades {
    pub albums: Vec<UpgradeAlbum>,
    /// Unix seconds the last whole walk finished; none before the first.
    pub checked_at: Option<u64>,
    /// How far the first walk has got, while the list only covers part of the library.
    #[serde(default)]
    pub progress: Option<CheckProgress>,
}

/// One song of a pick, from Deezer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PickSong {
    pub title: String,
    pub duration_secs: Option<u32>,
}

/// `GET /api/v1/explore/picks/{id}`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PickDetail {
    pub pick: Pick,
    pub songs: Vec<PickSong>,
}

/// `PUT /api/v1/explore/seeds/{key}`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SeedUpdate {
    pub left_out: bool,
}

/// `POST /api/v1/explore/picks/{id}/get`: the hunt started for the pick, or, for
/// someone who can't download, the request filed for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PickGot {
    pub hunt: Option<Hunt>,
    pub request: Option<MusicRequest>,
}

/// How an album got into someone's diary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "kebab-case")]
pub enum DiarySource {
    /// It arrived in the library for them.
    Imported,
    /// They played most of it through.
    Played,
    /// They added it themselves.
    Added,
}

/// One album logged in someone's diary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DiaryEntry {
    pub id: String,
    /// Navidrome's album id.
    pub album_id: String,
    pub album: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    /// The album's cover, served by delune.
    pub cover: Option<String>,
    /// Unix seconds.
    pub logged_at: u64,
    pub source: DiarySource,
    /// The person's own album rating in Navidrome, 1 to 5, as last seen.
    pub rating: Option<u8>,
    /// With no rating: the average of their song ratings, rounded, to offer. Never
    /// applied by itself.
    pub suggested: Option<u8>,
    pub note: Option<String>,
}

/// `GET /api/v1/diary`: the caller's own diary, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Diary {
    pub entries: Vec<DiaryEntry>,
    /// Whether delune can read and set this person's Navidrome ratings. When not,
    /// signing in again usually fixes it.
    pub can_rate: bool,
    /// Whether ratings in the library's files follow this person's (the library
    /// owner's) Navidrome ratings.
    pub file_sync: bool,
}

/// `POST /api/v1/diary`: log an album by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DiaryAdd {
    /// Navidrome's album id.
    pub album_id: String,
    #[serde(default)]
    pub note: Option<String>,
}

/// `PATCH /api/v1/diary/{id}`: change an entry's note; an empty one removes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DiaryNote {
    pub note: Option<String>,
}

/// `PUT .../rating`: a rating to set, 1 to 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RatingUpdate {
    pub rating: u8,
}

/// A song on a diary album, with the person's own rating.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DiarySong {
    /// Navidrome's song id.
    pub id: String,
    pub title: String,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub duration_secs: Option<u32>,
    pub rating: Option<u8>,
}

/// `GET /api/v1/diary/albums/{id}`: an album with the person's ratings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DiaryAlbum {
    /// Navidrome's album id.
    pub id: String,
    pub album: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub rating: Option<u8>,
    /// With no rating: the average of the song ratings, rounded. Offered, never applied.
    pub suggested: Option<u8>,
    pub songs: Vec<DiarySong>,
    /// The newest diary entry for it, if it's logged.
    pub entry: Option<DiaryEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Codec;

    #[test]
    fn speed_schedules_can_run_past_midnight() {
        let mut schedule = SpeedSchedule {
            start_minute: 18 * 60,
            end_minute: 23 * 60,
            upload_limit_kib: Some(100),
            download_limit_kib: None,
            time_zone: "UTC".into(),
        };
        assert!(schedule.covers(18 * 60));
        assert!(!schedule.covers(23 * 60));
        assert!(!schedule.covers(60));
        schedule.end_minute = 7 * 60;
        assert!(schedule.covers(23 * 60 + 59));
        assert!(schedule.covers(0));
        assert!(!schedule.covers(7 * 60));
        assert!(!schedule.covers(12 * 60));
    }

    fn candidate(id: &str, quality: Option<Quality>) -> Candidate {
        Candidate {
            id: id.into(),
            username: "u".into(),
            folder: String::new(),
            title: String::new(),
            parent: None,
            files: vec![],
            audio_files: 1,
            total_bytes: 0,
            duration_secs: None,
            quality,
            quality_label: None,
            quality_rank: quality.map_or(0, |q| q.rank()),
            mixed_quality: false,
            has_cover: false,
            free_slot: true,
            avg_speed: 0,
            queue_length: 0,
            peer: None,
        }
    }

    #[test]
    fn ordering_prefers_quality_then_availability() {
        let hires = candidate("a", Some(Quality::lossless(Codec::Flac, 24, 96_000)));
        let cd_busy = Candidate {
            free_slot: false,
            queue_length: 50,
            ..candidate("b", Some(Quality::lossless(Codec::Flac, 16, 44_100)))
        };
        let cd_free =
            Candidate { avg_speed: 5_000_000, ..candidate("c", Some(Quality::lossless(Codec::Flac, 16, 44_100))) };
        let cd_mixed = Candidate { mixed_quality: true, ..cd_free.clone() };
        let history = |done, failed| {
            Some(PeerHistory { files_done: done, files_failed: failed, bytes: 0, average_speed: 0, last_seen: 0 })
        };
        let cd_trusted = Candidate { peer: history(20, 1), ..cd_free.clone() };
        let cd_flaky = Candidate { id: "flaky".into(), peer: history(2, 9), ..cd_free.clone() };
        let mut trust = vec![cd_flaky.clone(), cd_free.clone(), cd_trusted.clone()];
        Candidate::rank(&mut trust);
        assert_eq!(trust, [cd_trusted, cd_free.clone(), cd_flaky], "track record breaks ties");
        let mp3 = candidate("d", Some(Quality::lossy(Codec::Mp3, 320)));
        let unknown = candidate("e", None);

        let mut list = [unknown, mp3, cd_busy, cd_mixed, hires, cd_free];
        list.sort_by(Candidate::compare);
        let ids: Vec<_> = list.iter().map(|c| (c.id.as_str(), c.mixed_quality)).collect();
        // A consistent-quality folder beats a mixed one even if it's busier (ADR 0004).
        assert_eq!(ids, [("a", false), ("c", false), ("b", false), ("c", true), ("d", false), ("e", false)]);
    }

    #[test]
    fn complete_albums_beat_hires_fragments() {
        let album = |id: &str, q: Quality, tracks: u32| Candidate { audio_files: tracks, ..candidate(id, Some(q)) };
        let mut results = [
            album("hires-single", Quality::lossless(Codec::Flac, 24, 192_000), 1),
            album("cd-album", Quality::lossless(Codec::Flac, 16, 44_100), 10),
            album("hires-album", Quality::lossless(Codec::Flac, 24, 96_000), 10),
            album("mp3-album", Quality::lossy(Codec::Mp3, 320), 10),
            album("cd-album-2", Quality::lossless(Codec::Flac, 16, 44_100), 11),
        ];
        assert_eq!(Candidate::typical_tracks(&results), 10);
        Candidate::rank(&mut results);
        let ids: Vec<_> = results.iter().map(|c| c.id.as_str()).collect();
        // Full albums first, by quality; the bonus track doesn't lift cd-album-2.
        assert_eq!(ids, ["hires-album", "cd-album", "cd-album-2", "mp3-album", "hires-single"]);
    }

    #[test]
    fn full_cd_flac_beats_a_hires_fragment() {
        let album = |id: &str, q: Quality, tracks: u32| Candidate { audio_files: tracks, ..candidate(id, Some(q)) };
        let full = album("full-16", Quality::lossless(Codec::Flac, 16, 44_100), 12);
        let fragment = album("frag-24", Quality::lossless(Codec::Flac, 24, 96_000), 3);
        assert_eq!(Candidate::compare_in(&full, &fragment, 12), Ordering::Less);
        assert_eq!(Candidate::compare_in(&fragment, &full, 12), Ordering::Greater);
        let mut results =
            vec![fragment.clone(), full.clone(), album("full-16b", Quality::lossless(Codec::Flac, 16, 44_100), 12)];
        Candidate::rank(&mut results);
        assert_eq!(results[0].id, "full-16");
        assert_eq!(results.last().unwrap().id, "frag-24");

        // Both "look complete" (7 of 12 clears the bar), but all 12 tracks win.
        let most = album("most-24", Quality::lossless(Codec::Flac, 24, 96_000), 7);
        assert_eq!(Candidate::compare_in(&full, &most, 12), Ordering::Less);
        // Among fragments, more tracks first.
        assert_eq!(
            Candidate::compare_in(&album("f5", Quality::lossy(Codec::Mp3, 128), 5), &fragment, 12),
            Ordering::Less
        );
    }

    #[test]
    fn complete_copies_rank_by_quality() {
        let album = |id: &str, q: Quality| Candidate { audio_files: 12, ..candidate(id, Some(q)) };
        let mut results = vec![
            album("mp3", Quality::lossy(Codec::Mp3, 320)),
            album("cd", Quality::lossless(Codec::Flac, 16, 44_100)),
            album("hires-192", Quality::lossless(Codec::Flac, 24, 192_000)),
            Candidate { audio_files: 12, ..candidate("unknown", None) },
            album("hires-96", Quality::lossless(Codec::Flac, 24, 96_000)),
        ];
        Candidate::rank(&mut results);
        let ids: Vec<_> = results.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["hires-192", "hires-96", "cd", "mp3", "unknown"]);
    }

    #[test]
    fn a_search_of_fragments_has_no_complete_copy() {
        let album = |id: &str, q: Quality, tracks: u32| Candidate { audio_files: tracks, ..candidate(id, Some(q)) };
        let mut results = vec![
            album("one", Quality::lossless(Codec::Flac, 24, 96_000), 1),
            album("two", Quality::lossless(Codec::Flac, 16, 44_100), 2),
            album("two-mp3", Quality::lossy(Codec::Mp3, 320), 2),
            album("three", Quality::lossy(Codec::Mp3, 128), 3),
        ];
        // The median (2) would call every one of them complete; the tracklist doesn't.
        assert!(results.iter().all(|c| c.looks_complete(Candidate::typical_tracks(&results))));
        let full = FullRelease::of(&results, Some(12));
        assert_eq!(full, FullRelease::Tracklist(12));
        assert!(results.iter().all(|c| !c.is_complete(full)));
        Candidate::rank_for(&mut results, Some(12));
        let ids: Vec<_> = results.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["three", "two", "two-mp3", "one"], "most tracks first, then quality");
    }

    #[test]
    fn every_track_beats_all_but_one() {
        let album = |id: &str, q: Quality, tracks: u32| Candidate { audio_files: tracks, ..candidate(id, Some(q)) };
        let full = album("cd-12", Quality::lossless(Codec::Flac, 16, 44_100), 12);
        let short = album("hires-11", Quality::lossless(Codec::Flac, 24, 192_000), 11);
        let release = FullRelease::Tracklist(12);
        assert!(full.is_complete(release));
        assert!(!short.is_complete(release));
        assert_eq!(Candidate::compare_with(&full, &short, release), Ordering::Less);
        let mut results = vec![short.clone(), short.clone(), full.clone()];
        results[1].id = "hires-11b".into();
        Candidate::rank_for(&mut results, Some(12));
        assert_eq!(results[0].id, "cd-12");
    }

    #[test]
    fn bonus_track_editions_are_complete() {
        let album = |id: &str, q: Quality, tracks: u32| Candidate { audio_files: tracks, ..candidate(id, Some(q)) };
        let release = FullRelease::Tracklist(12);
        let deluxe = album("deluxe-24", Quality::lossless(Codec::Flac, 24, 96_000), 15);
        let standard = album("standard-16", Quality::lossless(Codec::Flac, 16, 44_100), 12);
        assert!(deluxe.is_complete(release));
        // The extra tracks don't count, so quality decides between complete copies.
        assert_eq!(Candidate::compare_with(&deluxe, &standard, release), Ordering::Less);
        let cd_deluxe = album("deluxe-16", Quality::lossless(Codec::Flac, 16, 44_100), 15);
        assert_eq!(Candidate::compare_with(&cd_deluxe, &standard, release), Ordering::Less, "id tie-break only");
        assert_eq!(deluxe.coverage(release.tracks()), standard.coverage(release.tracks()));
    }

    #[test]
    fn only_album_links_carry_a_track_count() {
        let track = |title: &str| ResolvedTrack { title: title.into(), artist: None, album: None, duration_secs: None };
        let mut link = ResolvedLink {
            provider: Provider::Deezer,
            kind: EntityKind::Album,
            title: "A".into(),
            artist: None,
            album: None,
            year: None,
            tracks: vec![track("one"), track("two")],
            query: "a".into(),
            upc: None,
            isrc: None,
            musicbrainz: None,
        };
        assert_eq!(link.release_tracks(), Some(2));
        link.kind = EntityKind::Track;
        assert_eq!(link.release_tracks(), None);
        link.kind = EntityKind::Album;
        link.tracks.clear();
        assert_eq!(link.release_tracks(), None);
        assert_eq!(FullRelease::of(&[], link.release_tracks()), FullRelease::Typical(1));
    }

    #[test]
    fn tiers() {
        assert_eq!(QualityTier::of(Some(Quality::lossless(Codec::Flac, 16, 96_000))), QualityTier::HiRes);
        assert_eq!(QualityTier::of(Some(Quality::lossless(Codec::Alac, 16, 44_100))), QualityTier::Lossless);
        assert_eq!(QualityTier::of(Some(Quality::lossy(Codec::Opus, 256))), QualityTier::Lossy);
        assert_eq!(QualityTier::of(None), QualityTier::Unknown);
    }

    #[test]
    fn job_status_follows_files() {
        let file = |status, bytes| JobFile {
            path: String::new(),
            name: String::new(),
            size: 10,
            status,
            bytes,
            place_in_queue: None,
            error: None,
        };
        let mut job = DownloadJob {
            id: "j".into(),
            username: "u".into(),
            folder: String::new(),
            title: String::new(),
            parent: None,
            created_at: 0,
            status: JobStatus::Queued,
            files: vec![file(FileStatus::Queued, 0), file(FileStatus::Waiting, 0)],
            bytes: 0,
            total_bytes: 0,
            review: ReviewState::Waiting,
            requested_by: None,
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: None,
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        };
        job.refresh();
        assert_eq!((job.status, job.total_bytes), (JobStatus::Queued, 20));
        job.files[0] = file(FileStatus::Transferring, 4);
        job.refresh();
        assert_eq!((job.status, job.bytes), (JobStatus::Downloading, 4));
        job.files = vec![file(FileStatus::Done, 10), file(FileStatus::Failed, 0)];
        job.refresh();
        assert_eq!(job.status, JobStatus::Failed);
        job.files[1] = file(FileStatus::Done, 10);
        job.refresh();
        assert_eq!(job.status, JobStatus::Ready);
    }

    #[test]
    fn search_events_are_tagged() {
        let json = serde_json::to_string(&SearchEvent::Finished { peers: 3, candidates: 5 }).unwrap();
        assert_eq!(json, r#"{"type":"finished","peers":3,"candidates":5}"#);
    }

    #[test]
    fn old_manage_records_read_as_every_new_permission() {
        let old = r#"{"search":true,"download":true,"skip_approval":false,"manage":true,"request":true}"#;
        let read: Permissions = serde_json::from_str(old).unwrap();
        assert!(read.approve && read.delete && read.people && read.settings && read.soulseek && read.manage);
        assert!(!read.skip_approval, "the rest stay as they were");
        let again: Permissions = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(again, read, "round-trips once written the new way");

        let member = r#"{"search":true,"download":true,"skip_approval":false,"manage":false}"#;
        let read: Permissions = serde_json::from_str(member).unwrap();
        assert_eq!(read, Permissions::MEMBER, "request defaults on, nothing new granted");
    }

    #[test]
    fn manage_is_derived_and_ignored_alongside_new_fields() {
        let sent =
            r#"{"search":true,"download":true,"skip_approval":false,"request":true,"manage":true,"approve":true}"#;
        let read: Permissions = serde_json::from_str(sent).unwrap();
        assert!(read.approve && !read.people && !read.settings && !read.manage);
        let value = serde_json::to_value(Permissions { people: true, ..Permissions::NONE }.normalised()).unwrap();
        assert_eq!(value["manage"], true);
    }

    #[test]
    fn roles_follow_the_switches() {
        for role in [Role::Manager, Role::Member, Role::Listener] {
            assert_eq!(Role::of(false, &role.permissions().unwrap()), role);
        }
        assert_eq!(Role::of(true, &Permissions::NONE), Role::Admin);
        assert_eq!(Role::of(false, &Permissions::ALL), Role::Custom);
        assert_eq!(Role::of(false, &Permissions { soulseek: true, ..Permissions::MEMBER }), Role::Custom);
        assert!(!Role::Manager.permissions().unwrap().settings);
        assert!(Permissions::ALL.covers(&Role::Manager.permissions().unwrap()));
        assert!(!Permissions::MEMBER.covers(&Role::Manager.permissions().unwrap()));
    }

    #[test]
    fn invites_never_print_the_password() {
        let invite = Invite { username: "sam".into(), name: None, password: "hunter22".into(), email: None };
        assert!(!format!("{invite:?}").contains("hunter22"));
    }
}
