//! Per-person download limits: new albums in any 24 hours, and albums on the way at once.
//!
//! Usage is counted from the download jobs and album hunts delune keeps, so there's no
//! second ledger to drift out of step. An album hunt and the downloads it starts count
//! as one album; a failed or cancelled download doesn't count towards the day (trying
//! it again does). Admins have no limits.
//!
//! Limits apply to whoever's account starts something: their own downloads, hunts,
//! Bandcamp downloads and fetches, and the wishlist downloading for them in the
//! background (which waits for room rather than failing). Approving someone's request
//! doesn't count against the person approving it.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, DownloadJob, Hunt, HuntStatus, JobStatus, Quota, TargetAlbum};

use crate::AppState;

/// The rolling window `albums_per_day` counts over.
pub const DAY: u64 = 24 * 60 * 60;

/// How much of their quota someone has used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Albums started in the last 24 hours.
    pub albums_today: u32,
    /// Albums downloading or being looked for now.
    pub active: u32,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Files someone uploaded themselves: not a download, so never counted.
fn is_upload(job: &DownloadJob) -> bool {
    job.folder.is_empty() && job.username == "upload"
}

fn target_key(target: &TargetAlbum) -> String {
    format!("t:{}|{}", target.artist, target.album)
}

/// Hunts for the songs one library album lacks are that one album, like fetches of them.
fn hunt_key(hunt: &Hunt) -> String {
    match &hunt.target_album {
        Some(target) if hunt.only_missing => target_key(target),
        _ => format!("h:{}", hunt.id),
    }
}

/// `username`'s usage at `now`, from these jobs and hunts.
#[must_use]
pub fn usage_at(jobs: &[DownloadJob], hunts: &[Hunt], username: &str, now: u64) -> Usage {
    let (albums, active) = counted(jobs, hunts, username, now);
    Usage { albums_today: u32::try_from(albums.len()).unwrap_or(u32::MAX), active }
}

/// Whether songs for the library's `target` already count as one of `username`'s albums today.
#[must_use]
pub fn had_today(app: &AppState, username: &str, target: &TargetAlbum) -> bool {
    counted(&app.downloads.list(), &app.hunts.snapshot(), username, now()).0.contains(&target_key(target))
}

/// The albums `username` started in the last day, by key, and how many are on the way.
fn counted(jobs: &[DownloadJob], hunts: &[Hunt], username: &str, now: u64) -> (HashSet<String>, u32) {
    let since = now.saturating_sub(DAY);
    let mut albums: HashSet<String> = HashSet::new();
    let mut active = 0u32;
    for hunt in hunts.iter().filter(|h| h.requested_by == username) {
        // A hunt that ended because the library had the album got nothing.
        let had_it = hunt.status == HuntStatus::Done
            && hunt.attempts.is_empty()
            && hunt.message.as_deref() == Some(crate::hunts::prep::IN_LIBRARY);
        if hunt.created_at >= since && hunt.status != HuntStatus::Cancelled && !had_it {
            albums.insert(hunt_key(hunt));
        }
        if matches!(hunt.status, HuntStatus::Searching | HuntStatus::Downloading | HuntStatus::Checking) {
            active += 1;
        }
    }
    for job in jobs.iter().filter(|j| j.requested_by.as_deref() == Some(username) && !is_upload(j)) {
        let live = !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled);
        if job.created_at >= since && live {
            // A hunt's download is the hunt's album, even once the hunt is gone. Songs fetched
            // one by one for the same library album are that one album.
            albums.insert(match (&job.hunt_id, &job.target_album) {
                (Some(id), _) => hunts.iter().find(|h| &h.id == id).map_or_else(|| format!("h:{id}"), hunt_key),
                (None, Some(target)) => target_key(target),
                (None, None) => format!("j:{}", job.id),
            });
        }
        if job.hunt_id.is_none() && matches!(job.status, JobStatus::Queued | JobStatus::Downloading) {
            active += 1;
        }
    }
    (albums, active)
}

/// What starting something would break, as the message to show. `new_album` is false
/// for things already counted today, such as picking a copy for a hunt.
#[must_use]
pub fn check(quota: &Quota, usage: Usage, new_album: bool) -> Option<String> {
    if new_album
        && let Some(limit) = quota.albums_per_day
        && usage.albums_today >= limit
    {
        return Some(format!(
            "You've had {} new {} today.",
            usage.albums_today,
            if usage.albums_today == 1 { "album" } else { "albums" }
        ));
    }
    if let Some(limit) = quota.at_once
        && usage.active >= limit
    {
        return Some(format!("{} already on the way.", usage.active));
    }
    None
}

/// `username`'s usage now.
#[must_use]
pub fn usage(app: &AppState, username: &str) -> Usage {
    usage_at(&app.downloads.list(), &app.hunts.snapshot(), username, now())
}

/// Why `username` can't start something now, using hunts the caller already holds.
#[must_use]
pub fn refusal_with(
    app: &AppState,
    username: &str,
    jobs: &[DownloadJob],
    hunts: &[Hunt],
    new_album: bool,
) -> Option<String> {
    let quota = app.accounts.quota_of(username)?;
    check(&quota, usage_at(jobs, hunts, username, now()), new_album)
}

/// Why `username` can't start something now, if they can't.
#[must_use]
pub fn refusal(app: &AppState, username: &str, new_album: bool) -> Option<String> {
    let quota = app.accounts.quota_of(username)?;
    check(&quota, usage(app, username), new_album)
}

/// The 403 for a refusal.
#[must_use]
pub fn response(message: &str) -> Response {
    (StatusCode::FORBIDDEN, Json(ApiError::new("quota", message))).into_response()
}

/// A 403 if `username` can't start something now.
#[must_use]
pub fn refuse(app: &AppState, username: &str, new_album: bool) -> Option<Response> {
    refusal(app, username, new_album).map(|message| response(&message))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use delune_core::api::{MinQuality, ReviewState};

    const HOUR: u64 = 60 * 60;
    const NOW: u64 = 100 * DAY;

    pub(crate) fn job(id: &str, owner: &str, at: u64, status: JobStatus, hunt: Option<&str>) -> DownloadJob {
        DownloadJob {
            id: id.into(),
            username: "peer".into(),
            folder: "Music\\Album".into(),
            title: "Album".into(),
            parent: None,
            created_at: at,
            status,
            files: vec![],
            bytes: 0,
            total_bytes: 0,
            review: ReviewState::Waiting,
            requested_by: Some(owner.into()),
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: hunt.map(str::to_owned),
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        }
    }

    pub(crate) fn hunt(id: &str, owner: &str, at: u64, status: HuntStatus) -> Hunt {
        Hunt {
            id: id.into(),
            artist: "Burial".into(),
            album: id.into(),
            year: None,
            cover: None,
            tracks: vec![],
            requested_by: owner.into(),
            created_at: at,
            status,
            min_quality: MinQuality::default(),
            attempts: vec![],
            options: vec![],
            download_id: None,
            playlist: None,
            message: None,
            last_searched: None,
            no_flac: false,
            deezer_id: None,
            tracks_guessed: false,
            free_offer: None,
            free_declined: Vec::new(),
            looking_up: false,
            fallback_tried: false,
            integrations_tried: false,
            integrations_waiting: Vec::new(),
            kept_options: Vec::new(),
            target_album: None,
            only_missing: false,
        }
    }

    #[test]
    fn counts_a_rolling_day() {
        let jobs = [
            job("old", "sam", NOW - 25 * HOUR, JobStatus::Imported, None),
            job("edge", "sam", NOW - DAY, JobStatus::Imported, None),
            job("new", "sam", NOW - HOUR, JobStatus::Downloading, None),
            job("failed", "sam", NOW - HOUR, JobStatus::Failed, None),
            job("ann", "ann", NOW - HOUR, JobStatus::Queued, None),
        ];
        let usage = usage_at(&jobs, &[], "sam", NOW);
        assert_eq!(usage, Usage { albums_today: 2, active: 1 });
        assert_eq!(usage_at(&jobs, &[], "sam", NOW + 2 * HOUR).albums_today, 1, "the window moves on");
    }

    #[test]
    fn a_hunt_and_its_downloads_are_one_album() {
        let hunts =
            [hunt("h1", "sam", NOW - DAY, HuntStatus::Downloading), hunt("h2", "sam", NOW, HuntStatus::NeedsPick)];
        let jobs = [
            job("a", "sam", NOW - HOUR, JobStatus::Failed, Some("h1")),
            job("b", "sam", NOW - HOUR, JobStatus::Downloading, Some("h1")),
            // The hunt was removed but its copy stayed: still an album.
            job("c", "sam", NOW - HOUR, JobStatus::Ready, Some("gone")),
        ];
        assert_eq!(usage_at(&jobs, &hunts, "sam", NOW), Usage { albums_today: 3, active: 1 });
    }

    #[test]
    fn an_albums_missing_songs_are_one_album_however_often_they_are_asked_for() {
        let target = TargetAlbum { artist: "Pell Ottoway".into(), album: "Kitchen Radio".into() };
        let missing = |id: &str, status| Hunt {
            target_album: Some(target.clone()),
            only_missing: true,
            ..hunt(id, "sam", NOW - HOUR, status)
        };
        let hunts = [missing("h1", HuntStatus::Review), missing("h2", HuntStatus::Watching)];
        let mut fetched = job("b", "sam", NOW - HOUR, JobStatus::Ready, None);
        fetched.target_album = Some(target.clone());
        let jobs = [job("a", "sam", NOW - HOUR, JobStatus::Ready, Some("h1")), fetched];
        assert_eq!(usage_at(&jobs, &hunts, "sam", NOW).albums_today, 1);
    }

    #[test]
    fn uploads_dont_count() {
        let mut upload = job("u", "sam", NOW, JobStatus::Downloading, None);
        upload.folder = String::new();
        upload.username = "upload".into();
        assert_eq!(usage_at(&[upload], &[], "sam", NOW), Usage::default());
    }

    #[test]
    fn refuses_with_what_was_used() {
        let quota = Quota { albums_per_day: Some(10), at_once: Some(3) };
        assert_eq!(check(&quota, Usage { albums_today: 9, active: 2 }, true), None);
        assert_eq!(
            check(&quota, Usage { albums_today: 10, active: 0 }, true).as_deref(),
            Some("You've had 10 new albums today.")
        );
        assert_eq!(check(&quota, Usage { albums_today: 10, active: 0 }, false), None, "already counted");
        assert_eq!(
            check(&quota, Usage { albums_today: 0, active: 3 }, false).as_deref(),
            Some("3 already on the way.")
        );
        assert_eq!(check(&Quota::default(), Usage { albums_today: 999, active: 999 }, true), None);
    }
}
