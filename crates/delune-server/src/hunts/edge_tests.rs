//! Getting an album, at its edges: restarts halfway, retries after failures, a peer
//! going away mid-transfer, a cancel during a download, two people and one album, the
//! fallback going at most once, and the quota. Each table checks where the hunt and its
//! download really end up, not only what the status says: delune must never say an
//! album is done, or still downloading, when it isn't.
//!
//! Every artist, album and person here is made up.

use std::sync::Arc;

use super::*;
use crate::downloads::Downloads;
use delune_core::api::{ExternalMode, ExternalSource, JobFile, MinQuality, Quota};

const ARTIST: &str = "Velvet Lanterns";
const ALBUM: &str = "Paper Harbour";
const OWNER: &str = "robin";

const ACTIVE: [HuntStatus; 6] = [
    HuntStatus::Searching,
    HuntStatus::NeedsPick,
    HuntStatus::Watching,
    HuntStatus::Downloading,
    HuntStatus::Checking,
    HuntStatus::Review,
];
const EVERY: [HuntStatus; 8] = [
    HuntStatus::Searching,
    HuntStatus::NeedsPick,
    HuntStatus::Watching,
    HuntStatus::Downloading,
    HuntStatus::Checking,
    HuntStatus::Review,
    HuntStatus::Done,
    HuntStatus::Cancelled,
];
const JOBS: [JobStatus; 6] = [
    JobStatus::Queued,
    JobStatus::Downloading,
    JobStatus::Ready,
    JobStatus::Imported,
    JobStatus::Failed,
    JobStatus::Cancelled,
];

/// Where a hunt's copy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Via {
    Soulseek,
    Free,
    Outside,
}
const FROM: [Via; 3] = [Via::Soulseek, Via::Free, Via::Outside];

fn tracks(n: usize) -> Vec<HuntTrack> {
    (1..=n)
        .map(|i| HuntTrack {
            disc: 1,
            position: u32::try_from(i).unwrap(),
            title: format!("Harbour Song {i}"),
            duration_secs: Some(180 + u32::try_from(i).unwrap()),
        })
        .collect()
}

fn a_hunt(id: &str, status: HuntStatus) -> Hunt {
    Hunt {
        id: id.into(),
        artist: ARTIST.into(),
        album: ALBUM.into(),
        year: None,
        cover: None,
        tracks: tracks(4),
        requested_by: OWNER.into(),
        created_at: now(),
        status,
        min_quality: MinQuality::Lossless,
        attempts: Vec::new(),
        options: Vec::new(),
        download_id: None,
        playlist: None,
        message: None,
        last_searched: None,
        no_flac: false,
        deezer_id: Some(7),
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

fn an_attempt(from: Via, job_id: &str, outcome: AttemptOutcome) -> HuntAttempt {
    HuntAttempt {
        username: match from {
            Via::Soulseek => "peer-one".into(),
            Via::Free => "Internet Archive".into(),
            Via::Outside => "fetcher".into(),
        },
        folder: if from == Via::Soulseek { "@@share\\Paper Harbour".into() } else { String::new() },
        quality_label: None,
        job_id: job_id.into(),
        outcome,
        reason: None,
        picked: from == Via::Free,
        started_at: now(),
        free: (from == Via::Free).then_some(FreeSource::InternetArchive),
        external: (from == Via::Outside).then(|| "fetcher".to_owned()),
    }
}

/// Hunt `id` downloading job `job` from `from`.
fn downloading(id: &str, job: &str, from: Via) -> Hunt {
    let mut hunt = a_hunt(id, HuntStatus::Downloading);
    hunt.download_id = Some(job.into());
    hunt.attempts.push(an_attempt(from, job, AttemptOutcome::Running));
    hunt
}

fn a_file(name: &str, status: FileStatus) -> JobFile {
    JobFile {
        path: format!("@@share\\Paper Harbour\\{name}"),
        name: name.into(),
        size: 10,
        status,
        bytes: if status == FileStatus::Done { 10 } else { 0 },
        place_in_queue: None,
        error: (status == FileStatus::Failed).then(|| "peer went offline".to_owned()),
    }
}

fn a_job(id: &str, hunt: &str, status: JobStatus, from: Via, files: &[FileStatus]) -> DownloadJob {
    let soulseek = from == Via::Soulseek;
    DownloadJob {
        id: id.into(),
        username: if soulseek { "peer-one".into() } else { "fetcher".into() },
        // Only Soulseek downloads name a folder (see `downloads::is_external`).
        folder: if soulseek { "@@share\\Paper Harbour".into() } else { String::new() },
        title: ALBUM.into(),
        parent: Some(ARTIST.into()),
        created_at: now(),
        status,
        files: files.iter().enumerate().map(|(i, s)| a_file(&format!("0{} - Harbour Song.flac", i + 1), *s)).collect(),
        bytes: 0,
        total_bytes: 10 * files.len() as u64,
        review: ReviewState::Waiting,
        requested_by: Some(OWNER.into()),
        imported_to: None,
        imported_at: None,
        priority: 0,
        waiting_for_slot: None,
        error: None,
        hunt_id: Some(hunt.into()),
        faults_accepted: false,
        finding_another: false,
        last_line: None,
        target_album: None,
        join_to: None,
        put_after: None,
        import_queued: false,
        import_error: None,
    }
}

fn an_option() -> HuntOption {
    HuntOption {
        candidate: Candidate {
            id: "peer-two\u{1f}@@b\\Paper Harbour".into(),
            username: "peer-two".into(),
            folder: "@@b\\Paper Harbour".into(),
            title: ALBUM.into(),
            parent: None,
            audio_files: 3,
            total_bytes: 0,
            duration_secs: None,
            quality: None,
            quality_label: None,
            quality_rank: 0,
            mixed_quality: false,
            has_cover: false,
            free_slot: true,
            avg_speed: 1,
            queue_length: 0,
            peer: None,
            files: Vec::new(),
        },
        matched: 3,
        expected: 4,
        problems: vec!["1 track missing".into()],
    }
}

/// delune after a restart: jobs and hunts as they were saved, loaded afresh, picked back up.
fn restarted(jobs: &[DownloadJob], hunts: &[Hunt]) -> (AppState, Arc<Database>) {
    let db = Arc::new(Database::in_memory());
    db.save("jobs", jobs);
    db.save("hunts", hunts);
    let app = reopened(&db);
    (app, db)
}

fn reopened(db: &Arc<Database>) -> AppState {
    AppState {
        downloads: Arc::new(Downloads::open(db)),
        hunts: Arc::new(Hunts::open(db)),
        db: db.clone(),
        ..AppState::default()
    }
}

// ---------------------------------------------------------------------------------
// A restart halfway

/// A free or fallback fetch can't carry on after a restart: its job comes back failed,
/// and its hunt must not go on saying Downloading. Its copies on offer come back.
#[tokio::test]
async fn a_fetch_cut_off_by_a_restart_never_leaves_the_hunt_downloading() {
    let mut cases = 0;
    for from in [Via::Free, Via::Outside] {
        for at in [JobStatus::Queued, JobStatus::Downloading] {
            for kept in [false, true] {
                for files in [&[][..], &[FileStatus::Transferring][..], &[FileStatus::Done, FileStatus::Waiting][..]] {
                    let mut hunt = downloading("h1", "j1", from);
                    if kept {
                        hunt.kept_options = vec![an_option()];
                    }
                    let (app, db) = restarted(&[a_job("j1", "h1", at, from, files)], &[hunt]);
                    start(&app);
                    let case = format!("{from:?} {at:?} kept={kept} files={files:?}");
                    let after = app.hunts.get("h1").unwrap();
                    assert_ne!(after.status, HuntStatus::Downloading, "{case}");
                    assert_eq!(app.downloads.get("j1").unwrap().status, JobStatus::Failed, "{case}");
                    assert!(after.download_id.is_none(), "{case}");
                    assert_eq!(after.attempts[0].outcome, AttemptOutcome::Failed, "{case}");
                    let wanted =
                        if kept && from == Via::Outside { HuntStatus::NeedsPick } else { HuntStatus::Watching };
                    assert_eq!(after.status, wanted, "{case}");
                    if from == Via::Outside {
                        assert_eq!(after.options.len(), usize::from(kept), "nothing on offer is lost: {case}");
                    }
                    // A second restart finds it as it was left.
                    assert_eq!(reopened(&db).hunts.get("h1").unwrap().status, wanted, "saved: {case}");
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 24);
}

/// A Soulseek copy picks up where it was: the hunt stays Downloading for a job that is
/// really queued again, and nothing it had is lost.
#[tokio::test]
async fn a_soulseek_copy_carries_on_after_a_restart() {
    for at in [JobStatus::Queued, JobStatus::Downloading] {
        for files in [
            &[FileStatus::Transferring][..],
            &[FileStatus::Done, FileStatus::Queued],
            &[FileStatus::Done, FileStatus::Done, FileStatus::Connecting],
        ] {
            let (app, _) =
                restarted(&[a_job("j1", "h1", at, Via::Soulseek, files)], &[downloading("h1", "j1", Via::Soulseek)]);
            start(&app);
            let case = format!("{at:?} {files:?}");
            let after = app.hunts.get("h1").unwrap();
            let job = app.downloads.get("j1").unwrap();
            assert_eq!(after.status, HuntStatus::Downloading, "{case}");
            assert_eq!(after.download_id.as_deref(), Some("j1"), "{case}");
            assert!(matches!(job.status, JobStatus::Queued | JobStatus::Downloading), "{case}: {:?}", job.status);
            let done = files.iter().filter(|s| **s == FileStatus::Done).count();
            assert_eq!(
                job.files.iter().filter(|f| f.status == FileStatus::Done).count(),
                done,
                "whole tracks stay: {case}"
            );
        }
    }
}

/// A download that ended while delune was down, whatever its source, and a hunt that
/// missed hearing it: after the restart the hunt says what really happened.
#[tokio::test]
async fn after_a_restart_every_hunt_agrees_with_its_download() {
    let mut cases = 0;
    for from in FROM {
        for status in [HuntStatus::Downloading, HuntStatus::Checking, HuntStatus::Review] {
            for job_status in [JobStatus::Imported, JobStatus::Cancelled, JobStatus::Failed] {
                // A copy in Review is whole: it can't fail any more.
                if status == HuntStatus::Review && job_status == JobStatus::Failed {
                    continue;
                }
                let mut hunt = downloading("h1", "j1", from);
                hunt.status = status;
                // A fetch that ended without the album keeps no files (see `downloads::finish_fetch`).
                let files: &[FileStatus] =
                    if from != Via::Soulseek && job_status != JobStatus::Imported { &[] } else { &[FileStatus::Done] };
                let (app, _) = restarted(&[a_job("j1", "h1", job_status, from, files)], &[hunt]);
                start(&app);
                let after = app.hunts.get("h1").unwrap();
                let case = format!("{from:?} {status:?} {job_status:?}");
                if job_status == JobStatus::Imported {
                    // In the library: it's done, and it says so.
                    assert_eq!(after.status, HuntStatus::Done, "{case}");
                } else {
                    assert_ne!(after.status, HuntStatus::Done, "never done when it isn't: {case}");
                    assert_ne!(after.status, HuntStatus::Review, "nothing in Review: {case}");
                    if from != Via::Soulseek && status == HuntStatus::Downloading {
                        assert_eq!(after.status, HuntStatus::Watching, "{case}");
                    }
                    if status == HuntStatus::Checking && job_status == JobStatus::Cancelled {
                        assert_eq!(after.status, HuntStatus::Cancelled, "{case}");
                    }
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 24);
}

/// A fetch whose job is gone altogether (forgotten, or removed while delune was down).
#[tokio::test]
async fn a_fetch_whose_download_is_gone_goes_back_to_waiting() {
    for from in [Via::Free, Via::Outside] {
        let (app, _) = restarted(&[], &[downloading("h1", "j1", from)]);
        start(&app);
        let after = app.hunts.get("h1").unwrap();
        assert_eq!(after.status, HuntStatus::Watching, "{from:?}");
        assert!(after.download_id.is_none());
        assert_eq!(after.attempts[0].outcome, AttemptOutcome::Failed);
    }
}

/// Status changes missed while busy (the channel lagged) are caught up the same way.
#[tokio::test]
async fn missed_status_changes_are_caught_up() {
    let app = AppState::default();
    let mut review = downloading("h1", "j1", Via::Soulseek);
    review.status = HuntStatus::Review;
    app.hunts.insert(review);
    app.hunts.insert(downloading("h2", "j2", Via::Outside));
    app.downloads.insert_checked(a_job("j1", "h1", JobStatus::Imported, Via::Soulseek, &[FileStatus::Done]), None);
    app.downloads.insert_checked(a_job("j2", "h2", JobStatus::Failed, Via::Outside, &[]), None);
    reconcile(&app);
    assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Done);
    assert_eq!(app.hunts.get("h2").unwrap().status, HuntStatus::Watching);
    // Catching up again changes nothing.
    reconcile(&app);
    assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Done);
    assert_eq!(app.hunts.get("h2").unwrap().status, HuntStatus::Watching);
}

// ---------------------------------------------------------------------------------
// Every hunt status against every download status

/// What a hunt should say after its download changes, from what the album's page
/// promises: Done only once it's in the library, never Downloading for a fetch that
/// ended, and a copy removed from Review (or while being checked for it) ends the hunt.
fn should_be(status: HuntStatus, job: JobStatus, from: Via, kept: bool) -> HuntStatus {
    let ended = matches!(job, JobStatus::Failed | JobStatus::Cancelled);
    match (status, job) {
        (_, JobStatus::Imported) => HuntStatus::Done,
        (HuntStatus::Downloading, _) if from != Via::Soulseek && ended => {
            if kept && from == Via::Outside {
                HuntStatus::NeedsPick
            } else {
                HuntStatus::Watching
            }
        }
        (HuntStatus::Downloading, JobStatus::Ready) => HuntStatus::Checking,
        (HuntStatus::Review | HuntStatus::Checking, JobStatus::Cancelled) => HuntStatus::Cancelled,
        _ => status,
    }
}

#[tokio::test]
async fn every_hunt_status_meets_every_download_status() {
    let mut cases = 0;
    for status in ACTIVE {
        for job_status in JOBS {
            for from in FROM {
                for kept in [false, true] {
                    let app = AppState::default();
                    let mut hunt = downloading("h1", "j1", from);
                    hunt.status = status;
                    if kept {
                        hunt.kept_options = vec![an_option()];
                    }
                    app.hunts.insert(hunt);
                    let job = a_job("j1", "h1", job_status, from, &[FileStatus::Done]);
                    job_changed(&app, &job);
                    let after = app.hunts.get("h1").unwrap();
                    let case = format!("{status:?} + {job_status:?} from {from:?}, kept={kept}");
                    assert_eq!(after.status, should_be(status, job_status, from, kept), "{case}");
                    if after.status == HuntStatus::Cancelled {
                        // Said as where it was removed from: still being checked, it was in Downloads.
                        let from = if status == HuntStatus::Checking { "Downloads" } else { "Review" };
                        assert_eq!(after.message, Some(format!("Removed from {from}.")), "{case}");
                    }
                    if after.status == HuntStatus::Done {
                        assert_eq!(job_status, JobStatus::Imported, "done only when it's in: {case}");
                    }
                    if matches!(after.status, HuntStatus::Cancelled | HuntStatus::Watching | HuntStatus::NeedsPick)
                        && after.status != status
                    {
                        assert!(after.download_id.is_none(), "no copy left behind to refuse a pick with: {case}");
                    }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 216);
}

// ---------------------------------------------------------------------------------
// A copy as it downloads: stalls, failures, a peer going offline mid-transfer

const FILE_STATES: [FileStatus; 8] = [
    FileStatus::Waiting,
    FileStatus::Connecting,
    FileStatus::Queued,
    FileStatus::Starting,
    FileStatus::Transferring,
    FileStatus::Done,
    FileStatus::Failed,
    FileStatus::Cancelled,
];

/// Every pair of file states, in every job state, fresh and stalled.
#[test]
fn every_downloading_copy_gets_the_right_verdict() {
    let mut cases = 0;
    for job_status in JOBS {
        for a in FILE_STATES {
            for b in FILE_STATES {
                for stalled in [false, true] {
                    let job = a_job("j1", "h1", job_status, Via::Soulseek, &[a, b]);
                    let since = if stalled { Instant::now().checked_sub(STALL).unwrap() } else { Instant::now() };
                    let mut progress = (job.bytes, since);
                    let got = verdict(&job, &mut progress);
                    let case = format!("{job_status:?} [{a:?}, {b:?}] stalled={stalled}");
                    let failed = a == FileStatus::Failed || b == FileStatus::Failed;
                    match job_status {
                        JobStatus::Ready | JobStatus::Imported => assert_eq!(got, Verdict::Arrived, "{case}"),
                        JobStatus::Cancelled => assert_eq!(got, Verdict::Stopped, "{case}"),
                        JobStatus::Failed => {
                            assert!(matches!(got, Verdict::GiveUp(AttemptOutcome::Failed, _)), "{case}");
                        }
                        _ if failed => {
                            // A peer that went offline: this copy won't be whole, so don't wait for the rest.
                            assert_eq!(
                                got,
                                Verdict::GiveUp(AttemptOutcome::Failed, "Peer went offline".into()),
                                "{case}"
                            );
                        }
                        _ if stalled => assert!(matches!(got, Verdict::GiveUp(AttemptOutcome::Stalled, _)), "{case}"),
                        _ => assert_eq!(got, Verdict::Wait, "{case}"),
                    }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 768);
}

/// Waiting for one of delune's own slots is never a stall, however long it takes.
#[test]
fn waiting_for_a_slot_is_never_a_stall() {
    for place in 1..=20 {
        let mut job = a_job("j1", "h1", JobStatus::Queued, Via::Soulseek, &[FileStatus::Waiting]);
        job.waiting_for_slot = Some(place);
        let mut progress = (0, Instant::now().checked_sub(STALL * 2).unwrap());
        assert_eq!(verdict(&job, &mut progress), Verdict::Wait, "place {place}");
    }
}

/// A peer goes offline after some tracks: those that arrived whole are kept (and only
/// they), ready for the next copy to finish; with none whole, nothing is left at all.
#[tokio::test]
async fn a_peer_going_offline_keeps_only_whole_tracks() {
    let mut cases = 0;
    for n in 1..=5usize {
        for mask in 0..(1u32 << n) {
            let dir = tempfile::tempdir().unwrap();
            let app = AppState { data_dir: dir.path().to_owned(), ..AppState::default() };
            let states: Vec<FileStatus> =
                (0..n).map(|i| if mask & (1 << i) != 0 { FileStatus::Done } else { FileStatus::Failed }).collect();
            app.hunts.insert(downloading("h1", "j1", Via::Soulseek));
            let mut job = a_job("j1", "h1", JobStatus::Failed, Via::Soulseek, &states);
            job.files
                .iter_mut()
                .enumerate()
                .for_each(|(i, f)| f.name = format!("0{} - Harbour Song {}.flac", i + 1, i + 1));
            let staging = crate::downloads::staging_dir(dir.path(), "j1");
            std::fs::create_dir_all(&staging).unwrap();
            for file in &job.files {
                let name =
                    if file.status == FileStatus::Done { file.name.clone() } else { format!("{}.part", file.name) };
                std::fs::write(staging.join(name), "bytes").unwrap();
            }
            app.downloads.insert_checked(job.clone(), None);

            // As the watcher does it.
            let keep = job.files.iter().any(|f| f.status == FileStatus::Done);
            give_up(&app, "h1", "j1", AttemptOutcome::Failed, "Peer went offline".into(), !keep).await;

            let case = format!("{states:?}");
            let after = app.hunts.get("h1").unwrap();
            assert!(after.download_id.is_none(), "{case}");
            assert_ne!(after.status, HuntStatus::Downloading, "{case}");
            assert_eq!(after.attempts[0].outcome, AttemptOutcome::Failed, "{case}");
            let mut left: Vec<String> = std::fs::read_dir(&staging)
                .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            left.sort();
            let mut whole: Vec<String> =
                job.files.iter().filter(|f| f.status == FileStatus::Done).map(|f| f.name.clone()).collect();
            whole.sort();
            assert_eq!(left, whole, "only whole tracks: {case}");
            assert_eq!(partial_of(&app, &after).is_some(), keep, "kept to finish: {case}");
            cases += 1;
        }
    }
    assert_eq!(cases, 62);
}

// ---------------------------------------------------------------------------------
// Retries

fn failed_attempts(n: usize, picked: usize, outside: usize) -> Vec<HuntAttempt> {
    let mut out = Vec::new();
    for i in 0..n {
        out.push(HuntAttempt {
            username: format!("peer-{i}"),
            ..an_attempt(Via::Soulseek, &format!("j{i}"), AttemptOutcome::Failed)
        });
    }
    for i in 0..picked {
        out.push(HuntAttempt {
            username: format!("picked-{i}"),
            picked: true,
            ..an_attempt(Via::Soulseek, &format!("p{i}"), AttemptOutcome::Faulty)
        });
    }
    for i in 0..outside {
        out.push(an_attempt(Via::Outside, if i % 2 == 0 { "" } else { "x" }, AttemptOutcome::Failed));
    }
    out
}

/// Only Soulseek copies delune chose count towards giving up: not picks, and not the
/// outside downloader (a refused fallback is no copy at all).
#[test]
fn only_copies_delune_chose_count_as_failures() {
    let mut cases = 0;
    for n in 0..=7 {
        for picked in 0..=3 {
            for outside in 0..=3 {
                let hunt =
                    Hunt { attempts: failed_attempts(n, picked, outside), ..a_hunt("h1", HuntStatus::Searching) };
                assert_eq!(failures(&hunt), n, "{n} failed, {picked} picked, {outside} outside");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 128);
}

/// Searching again from the start gets every try a new hunt gets: after five copies
/// failed, the next failure doesn't give up straight away.
#[tokio::test]
async fn a_retry_after_failures_gets_a_fresh_run() {
    for n in 0..=8 {
        for from_status in [HuntStatus::Watching, HuntStatus::NeedsPick, HuntStatus::Cancelled] {
            let app = AppState::default();
            app.hunts.insert(Hunt { attempts: failed_attempts(n, 1, 1), ..a_hunt("h1", from_status) });
            let after = search_again(&app, "h1").unwrap();
            let case = format!("{n} failed, from {from_status:?}");
            assert_eq!(after.status, HuntStatus::Searching, "{case}");
            assert_eq!(failures(&after), 0, "{case}");
            assert!(tried(&after).is_empty(), "everyone may be asked again: {case}");
            assert_eq!(after.attempts.len(), n + 2, "the history stays: {case}");

            // One new copy fails after the retry.
            app.hunts.update("h1", |h| h.attempts.push(an_attempt(Via::Soulseek, "new", AttemptOutcome::Failed)));
            next_source(&app, "h1");
            let after = app.hunts.get("h1").unwrap();
            assert_eq!(after.status, HuntStatus::Searching, "tries the next copy: {case}");
            assert_ne!(after.message.as_deref(), Some("5 copies didn't work out"), "{case}");
        }
    }
}

/// Five fresh failures in a row do give up, and say so once.
#[tokio::test]
async fn five_fresh_failures_wait_for_the_wishlist() {
    for extra in 0..=3 {
        let app = AppState::default();
        app.hunts.insert(Hunt {
            attempts: failed_attempts(MAX_SOURCES + extra, 0, 0),
            ..a_hunt("h1", HuntStatus::Searching)
        });
        next_source(&app, "h1");
        let after = app.hunts.get("h1").unwrap();
        assert_eq!(after.status, HuntStatus::Watching);
        assert!(after.download_id.is_none());
        let told = app.notifications.inbox(OWNER).items;
        assert_eq!(told.iter().filter(|n| n.kind == NotificationKind::DownloadFailed).count(), 1, "{extra}");
    }
}

/// A retry after a partial failure finishes that copy: what arrived whole is still there to finish.
#[tokio::test]
async fn a_retry_keeps_the_copy_that_failed_part_way() {
    for done in 1..=3 {
        let app = AppState::default();
        let mut hunt = a_hunt("h1", HuntStatus::Watching);
        hunt.attempts.push(an_attempt(Via::Soulseek, "j1", AttemptOutcome::Failed));
        app.hunts.insert(hunt);
        let mut states = vec![FileStatus::Done; done];
        states.push(FileStatus::Failed);
        app.downloads.insert_checked(a_job("j1", "h1", JobStatus::Failed, Via::Soulseek, &states), None);
        let after = search_again(&app, "h1").unwrap();
        assert_eq!(partial_of(&app, &after).map(|j| j.id).as_deref(), Some("j1"), "{done} whole");
    }
}

// ---------------------------------------------------------------------------------
// Asking, retrying and picking over the API

fn signed_in(app_accounts: &crate::accounts::Accounts, who: &str, admin: bool) -> String {
    app_accounts.signed_in(who, admin).0
}

async fn call(app: &AppState, method: &str, uri: &str, token: &str, body: &str) -> StatusCode {
    answer(app, method, uri, token, body).await.0
}

/// The status and the error code, if any.
async fn answer(app: &AppState, method: &str, uri: &str, token: &str, body: &str) -> (StatusCode, Option<String>) {
    use tower::ServiceExt as _;
    let request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::from(body.to_owned()))
        .unwrap();
    let response = crate::router(app.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
    let code = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["code"].as_str().map(str::to_owned));
    (status, code)
}

fn with_accounts() -> (AppState, Arc<crate::accounts::Accounts>) {
    let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
    (AppState { accounts: accounts.clone(), ..AppState::default() }, accounts)
}

/// A retry goes only when there's nothing on its way: anything busy is left alone.
#[tokio::test]
async fn a_retry_never_races_a_copy_on_its_way() {
    for status in EVERY {
        let (app, accounts) = with_accounts();
        let token = signed_in(&accounts, OWNER, false);
        let mut hunt = a_hunt("h1", status);
        if matches!(status, HuntStatus::Downloading | HuntStatus::Checking | HuntStatus::Review) {
            hunt.download_id = Some("j1".into());
        }
        app.hunts.insert(hunt);
        let code = call(&app, "POST", "/api/v1/hunts/h1/retry", &token, "").await;
        let may = matches!(status, HuntStatus::NeedsPick | HuntStatus::Watching | HuntStatus::Cancelled);
        assert_eq!(code, if may { StatusCode::OK } else { StatusCode::CONFLICT }, "{status:?}");
        let after = app.hunts.get("h1").unwrap();
        if may {
            assert_eq!(after.status, HuntStatus::Searching, "{status:?}");
        } else {
            assert_eq!(after.status, status, "untouched: {status:?}");
        }
    }
}

/// A pick is refused while a copy is really on its way, whatever the hunt says.
#[tokio::test]
async fn a_pick_never_starts_a_second_copy() {
    for job_status in JOBS {
        for status in [HuntStatus::NeedsPick, HuntStatus::Watching, HuntStatus::Downloading] {
            let (app, accounts) = with_accounts();
            let token = signed_in(&accounts, OWNER, false);
            let mut hunt = a_hunt("h1", status);
            hunt.download_id = Some("j1".into());
            hunt.options = vec![an_option()];
            app.hunts.insert(hunt);
            app.downloads.insert_checked(a_job("j1", "h1", job_status, Via::Soulseek, &[FileStatus::Queued]), None);
            let body = serde_json::json!({ "candidate_id": an_option().candidate.id }).to_string();
            let (_, code) = answer(&app, "POST", "/api/v1/hunts/h1/pick", &token, &body).await;
            let running = matches!(job_status, JobStatus::Queued | JobStatus::Downloading);
            let case = format!("{status:?} with its copy {job_status:?}");
            assert_eq!(code.as_deref() == Some("already-downloading"), running, "{case}: {code:?}");
            if running {
                assert_eq!(app.downloads.list().len(), 1, "no second copy: {case}");
            }
        }
    }
}

// ---------------------------------------------------------------------------------
// A cancel during a download

/// Stopping a hunt in any state: the hunt is gone, a copy on its way is stopped and
/// thrown away, one already in Review stays there, and nothing it left part way stays.
#[tokio::test]
async fn stopping_a_hunt_in_any_state_leaves_nothing_running() {
    for status in EVERY {
        for from in FROM {
            let dir = tempfile::tempdir().unwrap();
            let (app, accounts) = with_accounts();
            let app = AppState { data_dir: dir.path().to_owned(), ..app };
            let token = signed_in(&accounts, OWNER, false);
            let mut hunt = downloading("h1", "j1", from);
            hunt.status = status;
            app.hunts.insert(hunt);
            let job_status = match status {
                HuntStatus::Downloading => JobStatus::Downloading,
                HuntStatus::Checking | HuntStatus::Review => JobStatus::Ready,
                HuntStatus::Done => JobStatus::Imported,
                _ => JobStatus::Failed,
            };
            app.downloads.insert_checked(a_job("j1", "h1", job_status, from, &[FileStatus::Done]), None);
            let staging = crate::downloads::staging_dir(dir.path(), "j1");
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("01 - Harbour Song.flac"), "bytes").unwrap();

            let case = format!("{status:?} from {from:?}");
            assert_eq!(call(&app, "DELETE", "/api/v1/hunts/h1", &token, "").await, StatusCode::NO_CONTENT, "{case}");
            assert!(app.hunts.get("h1").is_none(), "{case}");
            let job = app.downloads.get("j1");
            match status {
                HuntStatus::Downloading | HuntStatus::Checking => {
                    assert!(job.is_none(), "thrown away: {case}");
                    assert!(!staging.exists(), "nothing staged: {case}");
                }
                HuntStatus::Review => {
                    assert_eq!(job.map(|j| j.status), Some(JobStatus::Ready), "stays in Review: {case}");
                }
                HuntStatus::Done => assert_eq!(job.map(|j| j.status), Some(JobStatus::Imported), "{case}"),
                _ => assert!(job.is_none(), "nothing it left part way: {case}"),
            }
            assert!(
                app.downloads.list().iter().all(|j| !matches!(j.status, JobStatus::Queued | JobStatus::Downloading)),
                "nothing still downloading: {case}"
            );

            // Whatever its download does next, the hunt stays gone.
            for later in JOBS {
                job_changed(&app, &a_job("j1", "h1", later, from, &[FileStatus::Done]));
            }
            assert!(checked(&app, "j1").await || app.hunts.get("h1").is_none(), "{case}");
            assert!(app.hunts.get("h1").is_none(), "never comes back: {case}");
        }
    }
}

/// Stopped from Downloads while it downloads: the hunt says it was stopped, holds no
/// copy, and a search finishing afterwards doesn't start another.
#[tokio::test]
async fn stopped_from_downloads_stays_stopped() {
    for from in FROM {
        let app = AppState::default();
        app.hunts.insert(downloading("h1", "j1", from));
        let job = a_job("j1", "h1", JobStatus::Cancelled, from, &[FileStatus::Cancelled]);
        let mut progress = (0, Instant::now());
        if from == Via::Soulseek {
            assert_eq!(verdict(&job, &mut progress), Verdict::Stopped);
            app.hunts.update("h1", |h| {
                finish_attempt(h, "j1", AttemptOutcome::Failed, Some("Stopped.".into()));
                h.status = HuntStatus::Cancelled;
                h.download_id = None;
            });
        } else {
            job_changed(&app, &job);
        }
        let after = app.hunts.get("h1").unwrap();
        assert!(after.download_id.is_none(), "{from:?}");
        assert!(!matches!(after.status, HuntStatus::Downloading | HuntStatus::Done | HuntStatus::Review), "{from:?}");
        // A search that comes round now finds nothing to resume.
        assert!(!resume_download(&app, &after), "{from:?}");
    }
}

// ---------------------------------------------------------------------------------
// Asking twice, and two people asking at once

fn a_request(artist: &str, album: &str) -> HuntRequest {
    HuntRequest {
        artist: artist.into(),
        album: album.into(),
        year: None,
        cover: None,
        deezer_id: None,
        tracks: tracks(4),
        min_quality: MinQuality::Lossless,
        playlist: None,
        again: false,
        via: HuntVia::Soulseek,
        target_album: None,
    }
}

/// The same album asked for again, however it's written, is the hunt already going.
#[test]
fn asking_again_for_the_same_album_is_one_hunt() {
    let artists = [ARTIST, "velvet lanterns", "VELVET LANTERNS", "  Velvet Lanterns  ", "Velvet Lanterns\t"];
    let albums = [ALBUM, "paper harbour", "PAPER HARBOUR", " Paper Harbour ", "Paper Harbour\n"];
    let app = AppState::default();
    let (fresh, first) = create_hunt(&app, OWNER, a_request(ARTIST, ALBUM)).unwrap();
    assert!(fresh);
    let mut cases = 0;
    for artist in artists {
        for album in albums {
            let (fresh, again) = create_hunt(&app, OWNER, a_request(artist, album)).unwrap();
            assert!(!fresh, "{artist:?} / {album:?}");
            assert_eq!(again.id, first.id);
            cases += 1;
        }
    }
    assert_eq!(app.hunts.snapshot().len(), 1);
    assert_eq!(cases, 25);
}

/// Once a hunt ends (done or stopped), asking again starts a new one; while it's going,
/// in any state, it's the same hunt.
#[test]
fn asking_again_depends_on_whether_the_last_hunt_is_still_going() {
    for status in EVERY {
        let app = AppState::default();
        app.hunts.insert(a_hunt("h1", status));
        let (fresh, hunt) = create_hunt(&app, OWNER, a_request(ARTIST, ALBUM)).unwrap();
        assert_eq!(fresh, !active(status), "{status:?}");
        assert_eq!(hunt.id == "h1", active(status), "{status:?}");
    }
}

/// Two people asking for the same album at once each get their own hunt, each theirs
/// alone: one never sees, retries or stops the other's.
#[tokio::test]
async fn two_people_asking_at_once_each_get_their_own() {
    let (app, accounts) = with_accounts();
    let robin = signed_in(&accounts, OWNER, false);
    let kit = signed_in(&accounts, "kit", false);
    let app2 = app.clone();
    let (a, b) = tokio::join!(async { create_hunt(&app, OWNER, a_request(ARTIST, ALBUM)).unwrap() }, async {
        create_hunt(&app2, "kit", a_request(ARTIST, ALBUM)).unwrap()
    },);
    assert!(a.0 && b.0);
    assert_ne!(a.1.id, b.1.id);
    assert_eq!(a.1.requested_by, OWNER);
    assert_eq!(b.1.requested_by, "kit");
    for (token, theirs, not_theirs) in [(&robin, &a.1.id, &b.1.id), (&kit, &b.1.id, &a.1.id)] {
        app.hunts.update(not_theirs, |h| h.status = HuntStatus::Watching);
        let uri = format!("/api/v1/hunts/{not_theirs}");
        assert_eq!(call(&app, "DELETE", &uri, token, "").await, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, "POST", &format!("{uri}/retry"), token, "").await, StatusCode::NOT_FOUND);
        assert!(app.hunts.get(not_theirs).is_some(), "the other's stays");
        assert!(app.hunts.get(theirs).is_some());
    }
}

/// Many at once from one person: still one hunt.
#[tokio::test]
async fn many_asking_at_once_from_one_person_is_one_hunt() {
    let app = AppState::default();
    let mut tasks = Vec::new();
    for _ in 0..32 {
        let app = app.clone();
        tasks.push(tokio::spawn(async move { create_hunt(&app, OWNER, a_request(ARTIST, ALBUM)).unwrap() }));
    }
    let mut fresh = 0;
    for task in tasks {
        if task.await.unwrap().0 {
            fresh += 1;
        }
    }
    assert_eq!(fresh, 1);
    assert_eq!(app.hunts.snapshot().len(), 1);
}

// ---------------------------------------------------------------------------------
// A copy checked twice

/// A copy in Review checked again (a restart, new naming settings) says it's ready once.
#[tokio::test]
async fn ready_for_review_is_said_once_however_often_it_is_checked() {
    for playlist in [None, Some("Road Mix")] {
        for times in 2..=5 {
            let app = AppState::default();
            let mut hunt = downloading("h1", "j1", Via::Soulseek);
            hunt.status = HuntStatus::Checking;
            hunt.playlist = playlist.map(str::to_owned);
            hunt.tracks = tracks(3);
            app.hunts.insert(hunt);
            let mut whole = crate::review::tests::checked_with(&["A", "B", "C"]);
            let release: Vec<ExpectedTrack> = ["A", "B", "C"]
                .iter()
                .zip(1..)
                .map(|(t, n)| ExpectedTrack { disc: 1, position: n, title: (*t).into(), duration_secs: Some(200) })
                .collect();
            crate::review::apply_faults(
                &mut whole,
                &crate::review::Album { expected: &release, had: &[], whole: true },
                false,
            );
            assert!(whole.report.faults.is_empty());
            app.downloads
                .insert_checked(a_job("j1", "h1", JobStatus::Ready, Via::Soulseek, &[FileStatus::Done]), Some(whole));
            for _ in 0..times {
                assert!(checked(&app, "j1").await);
            }
            let ready =
                app.notifications.inbox(OWNER).items.iter().filter(|n| n.kind == NotificationKind::ReviewReady).count();
            assert_eq!(ready, 1, "checked {times} times, playlist {playlist:?}");
            assert_eq!(app.hunts.get("h1").unwrap().status, HuntStatus::Review);
        }
    }
}

// ---------------------------------------------------------------------------------
// The fallback, at most once

fn downloader(enabled: bool, fallback: bool) -> ExternalSource {
    ExternalSource {
        enabled,
        mode: ExternalMode::Command,
        program: "fetcher".into(),
        arguments: Vec::new(),
        check_arguments: Vec::new(),
        webhook_url: String::new(),
        secret_set: false,
        name: "fetcher".into(),
        custom_name: String::new(),
        fallback,
        fallback_per_day: 5,
    }
}

/// Every combination that decides whether the outside downloader takes a hunt by
/// itself, against the rule as the settings page states it: switched on as a
/// fallback, not tried before, nothing on its way, the album known on Deezer, and
/// either nothing to pick or nobody who may pick.
#[test]
fn the_fallback_goes_only_when_it_should() {
    let mut cases = 0;
    let mut wanted_count = 0;
    for status in EVERY {
        for bits in 0..(1u32 << 8) {
            let bit = |n: u32| bits & (1 << n) != 0;
            let (enabled, fallback, tried, open, pickable, on_deezer, busy, looking_up) =
                (bit(0), bit(1), bit(2), bit(3), bit(4), bit(5), bit(6), bit(7));
            let mut hunt = a_hunt("h1", status);
            hunt.fallback_tried = tried;
            hunt.deezer_id = on_deezer.then_some(9);
            hunt.download_id = busy.then(|| "j".to_owned());
            hunt.looking_up = looking_up;
            let settings = downloader(enabled, fallback);
            let got = crate::external::fallback_wanted(&settings, open, &hunt, pickable);
            let waiting = match status {
                HuntStatus::Watching => true,
                HuntStatus::NeedsPick => !pickable,
                _ => false,
            };
            let expected = enabled && fallback && !tried && !open && on_deezer && !busy && waiting;
            assert_eq!(got, expected, "{status:?} bits={bits:08b}");
            if got {
                wanted_count += 1;
                // Once claimed, never again.
                hunt.fallback_tried = true;
                assert!(!crate::external::fallback_wanted(&settings, open, &hunt, pickable));
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 2048);
    assert!(wanted_count > 0);
}

/// The fallback claims a hunt once, however many times it's asked at once.
#[tokio::test]
async fn the_fallback_never_goes_twice() {
    let app = AppState::default();
    app.hunts.insert(a_hunt("h1", HuntStatus::Watching));
    let mut tasks = Vec::new();
    for _ in 0..16 {
        let app = app.clone();
        tasks.push(tokio::spawn(async move { fall_back(&app, "h1").await }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    // Not set up here: it never went, and nothing says it did.
    let after = app.hunts.get("h1").unwrap();
    assert!(!after.fallback_tried && after.attempts.is_empty() && after.download_id.is_none());
    assert_eq!(after.status, HuntStatus::Watching);
}

// ---------------------------------------------------------------------------------
// The quota

/// The quota's rule, every combination: a new album is refused at the day's limit, and
/// anything at all at the limit at once.
#[test]
fn the_quota_holds_at_every_count() {
    let mut cases = 0;
    for day in [None, Some(0), Some(1), Some(3), Some(10)] {
        for at_once in [None, Some(0), Some(1), Some(2)] {
            for albums_today in 0..=4 {
                for active_now in 0..=3 {
                    for new_album in [false, true] {
                        let quota = Quota { albums_per_day: day, at_once };
                        let usage = crate::quotas::Usage { albums_today, active: active_now };
                        let refused = crate::quotas::check(&quota, usage, new_album).is_some();
                        let expected = (new_album && day.is_some_and(|d| albums_today >= d))
                            || at_once.is_some_and(|a| active_now >= a);
                        assert_eq!(
                            refused, expected,
                            "{quota:?} {albums_today} today, {active_now} now, new={new_album}"
                        );
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 800);
}

/// However many copies a hunt goes through (retries, picks, a partial finished), it's
/// one album against the day's limit.
#[test]
fn a_hunts_copies_are_one_album_against_the_quota() {
    for hunts in 1..=4 {
        for copies in 0..=5 {
            let mut all_hunts = Vec::new();
            let mut jobs = Vec::new();
            for h in 0..hunts {
                let id = format!("h{h}");
                all_hunts.push(crate::quotas::tests::hunt(&id, OWNER, now(), HuntStatus::Watching));
                for c in 0..copies {
                    let status = if c % 2 == 0 { JobStatus::Failed } else { JobStatus::Ready };
                    jobs.push(crate::quotas::tests::job(&format!("{id}-{c}"), OWNER, now(), status, Some(&id)));
                }
            }
            let usage = crate::quotas::usage_at(&jobs, &all_hunts, OWNER, now());
            assert_eq!(usage.albums_today, hunts, "{hunts} hunts with {copies} copies each");
        }
    }
}

/// A person over their limit can't start a new hunt; an album already going is still
/// theirs to see.
#[test]
fn over_the_quota_no_new_hunt_starts() {
    let (app, accounts) = with_accounts();
    signed_in(&accounts, OWNER, false);
    accounts.set_person_quota(OWNER, Quota { albums_per_day: Some(1), at_once: None });
    let (fresh, first) = create_hunt(&app, OWNER, a_request(ARTIST, ALBUM)).unwrap();
    assert!(fresh);
    for n in 0..10 {
        let refused = create_hunt(&app, OWNER, a_request(ARTIST, &format!("Second Harbour {n}")));
        assert!(refused.is_err(), "{n}");
        let (fresh, again) = create_hunt(&app, OWNER, a_request(ARTIST, ALBUM)).unwrap();
        assert!(!fresh);
        assert_eq!(again.id, first.id);
    }
    assert_eq!(app.hunts.snapshot().len(), 1);
}

// ---------------------------------------------------------------------------------
// Part of an album already on its way

/// A search coming round while the hunt's copy is still on its way (a restart, the
/// wishlist's turn, a retry racing it): the hunt goes on watching that copy, never
/// offers a pick beside it, and never starts a second one.
#[tokio::test]
async fn a_copy_on_its_way_is_never_doubled() {
    let mut cases = 0;
    for status in ACTIVE {
        for job_status in JOBS {
            let app = AppState::default();
            let mut hunt = downloading("h1", "j1", Via::Soulseek);
            hunt.status = status;
            hunt.options = vec![an_option()];
            app.hunts.insert(hunt.clone());
            app.downloads.insert_checked(a_job("j1", "h1", job_status, Via::Soulseek, &[FileStatus::Queued]), None);
            let running = matches!(job_status, JobStatus::Queued | JobStatus::Downloading);
            let case = format!("{status:?} with its copy {job_status:?}");
            assert_eq!(resume_download(&app, &hunt), running, "{case}");
            let after = app.hunts.get("h1").unwrap();
            if running {
                assert_eq!(after.status, HuntStatus::Downloading, "{case}");
                if status != HuntStatus::Downloading {
                    assert!(after.options.is_empty(), "no pick beside a download: {case}");
                }
            } else {
                assert_eq!(after.status, status, "{case}");
            }
            assert_eq!(app.downloads.list().len(), 1, "{case}");
            cases += 1;
        }
    }
    assert_eq!(cases, 36);
}
