//! Replacing songs with better copies, in a made-up library in a temporary folder:
//! never two copies, never the old one lost when the new one doesn't make it, and the
//! old one's rating kept. Every case looks at the files themselves, not only what the
//! import answered.
//!
//! Every artist, album and person here is made up.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use delune_core::api::{DownloadJob, JobStatus, ReviewReport, ReviewState};
use delune_library::import::{Plan, PlannedFile, Replaced};
use delune_library::naming::TrackFields;

use super::{Checked, LibrarySettings, import_job};
use crate::AppState;

const FOLDER: &str = "Velvet Lanterns/Paper Harbour";
const OWNER: &str = "robin";

/// How the better copy is named against the one it replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// Same file name: a FLAC replacing a FLAC.
    Same,
    /// A new name beside the old one.
    New,
}

struct Upgrade {
    _dir: tempfile::TempDir,
    app: AppState,
    library: PathBuf,
    n: usize,
    naming: Naming,
}

fn old_name(i: usize, naming: Naming) -> String {
    match naming {
        Naming::Same => format!("{FOLDER}/0{i} - Harbour Song {i}.flac"),
        Naming::New => format!("{FOLDER}/0{i} - Harbour Song {i} (old rip).flac"),
    }
}

fn new_name(i: usize) -> String {
    format!("{FOLDER}/0{i} - Harbour Song {i}.flac")
}

fn tagged(path: &Path, i: usize, rating: Option<u8>, bits: u64, rate: u64) {
    let title = format!("Harbour Song {i}");
    let number = i.to_string();
    let stars = rating.map(|r| r.to_string());
    let mut comments = vec![
        ("TITLE", title.as_str()),
        ("ARTIST", "Velvet Lanterns"),
        ("ALBUM", "Paper Harbour"),
        ("TRACKNUMBER", number.as_str()),
    ];
    if let Some(stars) = &stars {
        comments.push(("RATING", stars));
    }
    delune_library::testing::flac_at(path, &comments, bits, rate);
}

/// A library with `n` CD-quality songs (rated `ratings`), and a downloaded hi-res copy
/// of each that the sharer rated 1, checked and waiting in Review as job `j1`.
fn upgrade(n: usize, ratings: &[Option<u8>], naming: Naming) -> Upgrade {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("music");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&library).unwrap();
    let app = AppState {
        data_dir: data.clone(),
        library: Arc::new(LibrarySettings { library_dir: Some(library.clone()), ..LibrarySettings::default() }),
        ..AppState::default()
    };
    let staging = crate::downloads::staging_dir(&data, "j1");
    let mut tracks = Vec::new();
    for i in 1..=n {
        tagged(&library.join(old_name(i, naming)), i, ratings.get(i - 1).copied().flatten(), 16, 44_100);
        let source = staging.join(format!("0{i} - Harbour Song {i}.flac"));
        tagged(&source, i, Some(1), 24, 96_000);
        tracks.push(PlannedFile {
            source,
            destination: new_name(i),
            fields: TrackFields {
                title: format!("Harbour Song {i}"),
                artist: "Velvet Lanterns".into(),
                album_artist: "Velvet Lanterns".into(),
                album: "Paper Harbour".into(),
                track: u32::try_from(i).unwrap(),
                disc: 1,
                disc_count: 1,
                ..TrackFields::default()
            },
            replaces: Some(Replaced {
                file: old_name(i, naming),
                quality: Some(delune_core::Quality::lossless(delune_core::Codec::Flac, 16, 44_100)),
            }),
            skip: false,
        });
    }
    let checked = Checked {
        report: ReviewReport {
            album_artist: "Velvet Lanterns".into(),
            album: "Paper Harbour".into(),
            year: None,
            tracks: Vec::new(),
            cover: None,
            warnings: Vec::new(),
            conflicts: Vec::new(),
            library_dir: Some(library.display().to_string()),
            blocked_reason: None,
            faults: Vec::new(),
            maybe_rest_of: None,
            put_after: None,
        },
        plan: Plan {
            tracks,
            cover: None,
            warnings: Vec::new(),
            renumber: Vec::new(),
            retag: false,
            joins_target: false,
            crowded: false,
            track_total: None,
        },
    };
    let job: DownloadJob = serde_json::from_value(serde_json::json!({
        "id": "j1", "username": "peer-one", "folder": "@@share\\Paper Harbour", "title": "Paper Harbour",
        "parent": "Velvet Lanterns", "created_at": 0, "status": "ready", "files": [], "bytes": 0,
        "total_bytes": 0, "review": "ready", "requested_by": OWNER
    }))
    .unwrap();
    app.downloads.insert_checked(job, Some(checked));
    Upgrade { _dir: dir, app, library, n, naming }
}

/// Every audio file in the library, outside its trash, relative and sorted.
fn audio_in(library: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|n| n == delune_library::trash::DIR) {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().is_some_and(|e| e == "flac") {
                out.push(path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(library, library, &mut out);
    out.sort();
    out
}

fn bits(path: &Path) -> Option<u8> {
    delune_library::inspect::inspect(path).ok().and_then(|i| i.quality.bit_depth)
}

fn trashed(library: &Path) -> usize {
    fn count(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| {
                let p = e.path();
                if p.is_dir() { count(&p) } else { usize::from(p.extension().is_some_and(|x| x == "flac")) }
            })
            .sum()
    }
    count(&library.join(delune_library::trash::DIR))
}

impl Upgrade {
    async fn import(&self) -> Result<(), String> {
        import_job(&self.app, "j1", OWNER, Some(OWNER)).await.map(|_| ()).map_err(|refused| {
            let status = refused.status();
            format!("{status}")
        })
    }

    async fn refusal_code(&self) -> Option<String> {
        match import_job(&self.app, "j1", OWNER, Some(OWNER)).await {
            Ok(_) => None,
            Err(refused) => {
                let body = http_body_util::BodyExt::collect(refused.into_body()).await.unwrap().to_bytes();
                serde_json::from_slice::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v["code"].as_str().map(str::to_owned))
            }
        }
    }

    fn status(&self) -> JobStatus {
        self.app.downloads.get("j1").unwrap().status
    }

    /// The library holds exactly the old copies, untouched, and nothing new.
    fn only_the_old_copies(&self, ratings: &[Option<u8>], case: &str) {
        let expected: Vec<String> = {
            let mut v: Vec<String> = (1..=self.n).map(|i| old_name(i, self.naming)).collect();
            v.sort();
            v
        };
        assert_eq!(audio_in(&self.library), expected, "the old copies, and only them: {case}");
        for i in 1..=self.n {
            let path = self.library.join(old_name(i, self.naming));
            assert_eq!(bits(&path), Some(16), "still the old copy: {case}");
            assert_eq!(
                delune_library::rating::read(&path).unwrap(),
                ratings.get(i - 1).copied().flatten(),
                "its rating: {case}"
            );
        }
        assert_ne!(self.status(), JobStatus::Imported, "never said to be in when it isn't: {case}");
    }
}

const RATINGS: [Option<u8>; 6] = [None, Some(1), Some(2), Some(3), Some(4), Some(5)];

/// Every song replaced, one copy each, the old ones in the trash, and each better copy
/// carrying the old one's rating (never the sharer's).
#[tokio::test]
async fn an_upgrade_leaves_one_copy_with_the_old_rating() {
    let mut cases = 0;
    for n in 1..=4 {
        for naming in [Naming::Same, Naming::New] {
            for rating in RATINGS {
                let ratings: Vec<Option<u8>> = (0..n).map(|i| if i % 2 == 0 { rating } else { None }).collect();
                let up = upgrade(n, &ratings, naming);
                let case = format!("{n} songs, {naming:?}, rated {ratings:?}");
                up.import().await.unwrap_or_else(|e| panic!("{case}: {e}"));
                assert_eq!(up.status(), JobStatus::Imported, "{case}");
                let expected: Vec<String> = (1..=n).map(new_name).collect();
                assert_eq!(audio_in(&up.library), expected, "one copy of each, the new one: {case}");
                assert_eq!(trashed(&up.library), n, "the old ones wait in the trash: {case}");
                for (i, stars) in (1..=n).zip(&ratings) {
                    let path = up.library.join(new_name(i));
                    assert_eq!(bits(&path), Some(24), "{case}");
                    assert_eq!(delune_library::rating::read(&path).unwrap(), *stars, "the library's rating: {case}");
                }
                let ours = up.app.diaries.ours();
                for (i, stars) in (1..=n).zip(&ratings) {
                    assert_eq!(ours.contains(&new_name(i)), stars.is_some(), "rated by us for the sync: {case}");
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 48);
}

/// The better copy of one song can't be moved in: nothing changes, the old copies stay
/// where they were with their ratings, and the download waits to be tried again.
#[tokio::test]
async fn an_upgrade_that_fails_halfway_loses_nothing() {
    let mut cases = 0;
    for n in 2..=4 {
        for broken in 1..=n {
            for naming in [Naming::Same, Naming::New] {
                let ratings: Vec<Option<u8>> = (0..n).map(|i| Some(u8::try_from(i % 5 + 1).unwrap())).collect();
                let up = upgrade(n, &ratings, naming);
                let staged = crate::downloads::staging_dir(&up.app.data_dir, "j1");
                std::fs::remove_file(staged.join(format!("0{broken} - Harbour Song {broken}.flac"))).unwrap();
                let case = format!("{n} songs, song {broken} missing, {naming:?}");
                assert!(up.import().await.is_err(), "{case}");
                up.only_the_old_copies(&ratings, &case);
                assert_eq!(trashed(&up.library), 0, "everything put back: {case}");
                assert_eq!(up.status(), JobStatus::Ready, "still in Review: {case}");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 18);
}

/// Importing the same upgrade twice, one after the other or both at once: it goes in
/// once, and the second is refused without touching the library.
#[tokio::test]
async fn an_upgrade_imported_twice_goes_in_once() {
    for n in 1..=3 {
        for naming in [Naming::Same, Naming::New] {
            let ratings = vec![Some(4); n];
            let up = upgrade(n, &ratings, naming);
            let case = format!("{n} songs, {naming:?}, one after the other");
            up.import().await.unwrap();
            assert!(up.import().await.is_err(), "{case}");
            assert_eq!(audio_in(&up.library), (1..=n).map(new_name).collect::<Vec<_>>(), "{case}");
            assert_eq!(trashed(&up.library), n, "{case}");

            let up = upgrade(n, &ratings, naming);
            let case = format!("{n} songs, {naming:?}, at once");
            let (a, b) = tokio::join!(up.import(), up.import());
            assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1, "{case}: {a:?} {b:?}");
            assert_eq!(audio_in(&up.library), (1..=n).map(new_name).collect::<Vec<_>>(), "{case}");
            assert_eq!(trashed(&up.library), n, "{case}");
            for i in 1..=n {
                assert_eq!(delune_library::rating::read(&up.library.join(new_name(i))).unwrap(), Some(4), "{case}");
            }
        }
    }
}

/// A library fix renames the album's folder while the upgrade waits its turn: the
/// upgrade must not land beside the moved copies. It's refused and checked again.
#[tokio::test]
async fn an_upgrade_during_a_library_fix_never_makes_two_copies() {
    for n in 1..=3 {
        for naming in [Naming::Same, Naming::New] {
            let ratings = vec![Some(3); n];
            let up = upgrade(n, &ratings, naming);
            let moved = "Velvet Lanterns/Paper Harbour (Reissue)";
            let fix = up.app.library_health.jobs.turn().await;
            std::fs::rename(up.library.join(FOLDER), up.library.join(moved)).unwrap();
            let importing = {
                let app = up.app.clone();
                tokio::spawn(async move { import_job(&app, "j1", OWNER, Some(OWNER)).await.is_ok() })
            };
            tokio::task::yield_now().await;
            drop(fix);
            let case = format!("{n} songs, {naming:?}");
            assert!(!importing.await.unwrap(), "refused: {case}");
            let all = audio_in(&up.library);
            assert_eq!(all.len(), n, "one copy of each song: {case}: {all:?}");
            assert!(all.iter().all(|f| f.starts_with(moved)), "where the fix put them: {case}");
            assert_ne!(up.status(), JobStatus::Imported, "{case}");
        }
    }
}

/// Between the check and the import, the library changed under the upgrade in some
/// other way: a copy it replaces was deleted, or someone else's copy of the album
/// arrived first (two people asking for one album). It's refused with nothing
/// written, and checked again.
#[tokio::test]
async fn an_upgrade_checked_against_a_library_that_changed_is_refused() {
    for n in 1..=3 {
        for which in 1..=n {
            for naming in [Naming::Same, Naming::New] {
                // Deleted by hand.
                let ratings = vec![None; n];
                let up = upgrade(n, &ratings, naming);
                std::fs::remove_file(up.library.join(old_name(which, naming))).unwrap();
                let case = format!("{n} songs, song {which} deleted, {naming:?}");
                assert_eq!(up.refusal_code().await.as_deref(), Some("library-changed"), "{case}");
                assert_eq!(audio_in(&up.library).len(), n - 1, "nothing written: {case}");
                assert_ne!(up.status(), JobStatus::Imported, "{case}");

                // Another copy arrived where this one would go.
                if naming == Naming::New {
                    let up = upgrade(n, &ratings, naming);
                    tagged(&up.library.join(new_name(which)), which, Some(5), 16, 44_100);
                    let case = format!("{n} songs, song {which} taken, {naming:?}");
                    assert_eq!(up.refusal_code().await.as_deref(), Some("library-changed"), "{case}");
                    assert_eq!(audio_in(&up.library).len(), n + 1, "nothing written: {case}");
                    assert_eq!(
                        delune_library::rating::read(&up.library.join(new_name(which))).unwrap(),
                        Some(5),
                        "the copy that got there first is untouched: {case}"
                    );
                }
            }
        }
    }
}

/// A download that's still on its way, or failed, or isn't checked, is never imported.
#[tokio::test]
async fn only_a_checked_finished_copy_is_imported() {
    for status in
        [JobStatus::Queued, JobStatus::Downloading, JobStatus::Failed, JobStatus::Cancelled, JobStatus::Imported]
    {
        let up = upgrade(2, &[Some(2), None], Naming::New);
        up.app.downloads.set_status("j1", status);
        assert!(up.import().await.is_err(), "{status:?}");
        assert_eq!(audio_in(&up.library), (1..=2).map(|i| old_name(i, Naming::New)).collect::<Vec<_>>());
    }
    let up = upgrade(2, &[Some(2), None], Naming::New);
    let review: Option<(JobStatus, ReviewState, Option<Checked>)> = up.app.downloads.review("j1");
    assert!(review.is_some_and(|(_, state, checked)| state == ReviewState::Ready && checked.is_some()));
}

/// Import tapped while a library fix holds the library (a fix may take half an hour):
/// the answer comes at once, saying it waits, and nothing claims it's in until it is.
/// Once the fix is done it goes in by itself. Tapping again while it waits changes nothing.
#[tokio::test]
async fn an_import_during_a_library_fix_answers_at_once_and_goes_in_after() {
    use tower::ServiceExt as _;
    for n in 1..=3 {
        let up = upgrade(n, &vec![Some(2); n], Naming::New);
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in(OWNER, true);
        let app = AppState { accounts, ..up.app.clone() };
        let fix = app.library_health.jobs.turn().await;
        let import = || {
            let request = axum::http::Request::builder()
                .method("POST")
                .uri("/api/v1/downloads/j1/import")
                .header("authorization", format!("Bearer {token}"))
                .body(axum::body::Body::empty())
                .unwrap();
            crate::router(app.clone()).oneshot(request)
        };
        for tap in 1..=3 {
            let case = format!("{n} songs, tap {tap}");
            let answered = tokio::time::timeout(std::time::Duration::from_secs(5), import()).await;
            let response = answered.unwrap_or_else(|_| panic!("answered at once: {case}")).unwrap();
            assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED, "{case}");
            let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
            let result: delune_core::api::ImportResult = serde_json::from_slice(&body).unwrap();
            assert!(result.queued && result.imported == 0, "{case}");
            let job = app.downloads.get("j1").unwrap();
            assert_eq!(job.status, JobStatus::Ready, "not in yet: {case}");
            assert!(job.import_queued, "says it waits: {case}");
            let old: Vec<String> = (1..=n).map(|i| old_name(i, Naming::New)).collect();
            assert_eq!(audio_in(&up.library), old, "the library untouched while the fix runs: {case}");
        }
        drop(fix);
        let mut imported = false;
        for _ in 0..500 {
            if app.downloads.get("j1").is_some_and(|j| j.status == JobStatus::Imported) {
                imported = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(imported, "{n} songs: goes in once the fix is done");
        assert!(!app.downloads.get("j1").unwrap().import_queued, "{n} songs");
        assert_eq!(audio_in(&up.library), (1..=n).map(new_name).collect::<Vec<_>>(), "{n} songs: once, one copy each");
        assert_eq!(trashed(&up.library), n, "{n} songs");
    }
}

/// Nothing holds the library: Import goes in straight away, as before.
#[tokio::test]
async fn an_import_with_the_library_free_goes_in_straight_away() {
    use tower::ServiceExt as _;
    let up = upgrade(2, &[None, Some(5)], Naming::Same);
    let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (token, _) = accounts.signed_in(OWNER, true);
    let app = AppState { accounts, ..up.app.clone() };
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/api/v1/downloads/j1/import")
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = crate::router(app.clone()).oneshot(request).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let job = app.downloads.get("j1").unwrap();
    assert_eq!(job.status, JobStatus::Imported);
    assert!(!job.import_queued);
}

/// Signed in as the owner, who may import their own downloads.
fn signed_in(app: &AppState) -> (AppState, String) {
    let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (token, _) = accounts.signed_in(OWNER, true);
    (AppState { accounts, ..app.clone() }, token)
}

async fn tap_import(app: &AppState, token: &str) -> axum::http::StatusCode {
    use tower::ServiceExt as _;
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/api/v1/downloads/j1/import")
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    crate::router(app.clone()).oneshot(request).await.unwrap().status()
}

/// Waits until job `j1` stops waiting to be imported, then gives it.
async fn settled(app: &AppState) -> DownloadJob {
    for _ in 0..500 {
        let job = app.downloads.get("j1").unwrap();
        if !job.import_queued {
            return job;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the waiting import never finished");
}

/// Import waited for a library fix, and the fix changed the library under it (moved
/// the album, deleted a song it replaces, or that and the download's files went too).
/// The tap isn't dropped: the job is checked again and, if that check allows it, goes in
/// by itself, never beside the moved copies. If it doesn't, the job says what the check
/// found, the person hears (as something to look at, not a failed download), and it's
/// back in Review, not waiting, not in.
#[tokio::test]
async fn a_waiting_import_the_library_changed_under_is_checked_again() {
    type Change = fn(&Path, &Path);
    let changes: [(&str, Change); 3] = [
        ("moved", |library, _| {
            std::fs::rename(library.join(FOLDER), library.join("Velvet Lanterns/Paper Harbour (Reissue)")).unwrap();
        }),
        ("deleted", |library, _| std::fs::remove_file(library.join(old_name(1, Naming::New))).unwrap()),
        ("gone", |library, staging| {
            std::fs::remove_file(library.join(old_name(1, Naming::New))).unwrap();
            std::fs::remove_dir_all(staging).unwrap();
        }),
    ];
    for (change, apply) in changes {
        let up = upgrade(2, &[Some(2), None], Naming::New);
        let (app, token) = signed_in(&up.app);
        let mut events = app.changes.subscribe();
        let fix = app.library_health.jobs.turn().await;
        assert_eq!(tap_import(&app, &token).await, axum::http::StatusCode::ACCEPTED, "{change}");
        apply(&up.library, &crate::downloads::staging_dir(&app.data_dir, "j1"));
        drop(fix);
        let job = settled(&app).await;
        let all = audio_in(&up.library);
        for i in 1..=2 {
            let copies = all.iter().filter(|f| f.contains(&format!("Harbour Song {i}"))).count();
            assert!(copies <= 1, "never two copies of a song: {change}: {all:?}");
        }
        let inbox = app.notifications.inbox(OWNER);
        assert!(
            inbox.items.iter().all(|n| n.kind != delune_core::api::NotificationKind::DownloadFailed),
            "nothing failed to download: {change}"
        );
        if job.status == JobStatus::Imported {
            assert_ne!(change, "gone", "nothing to import once the files went");
            assert_eq!(job.import_error, None, "{change}");
            assert!(inbox.items.is_empty(), "nothing to hear about: {change}: {inbox:?}");
        } else {
            assert_eq!(job.status, JobStatus::Ready, "back in Review: {change}");
            let why = job.import_error.unwrap_or_else(|| panic!("says why: {change}"));
            assert_ne!(
                why, "The library changed since this was checked. Checking it again.",
                "what the check found, not that it's checking: {change}"
            );
            let heard = crate::notifications::fit(why.as_str(), crate::notifications::DETAIL_CHARS);
            assert!(
                inbox.items.iter().any(|n| n.title == "Paper Harbour"
                    && n.kind == delune_core::api::NotificationKind::ReviewReady
                    && n.detail.as_deref() == Some(heard.as_str())),
                "the person hears why: {change}: {inbox:?}"
            );
            let untouched = if change == "moved" { 2 } else { 1 };
            assert_eq!(all.len(), untouched, "nothing written: {change}");
        }
        let mut told = false;
        while let Ok(event) = events.try_recv() {
            told |= format!("{event:?}").contains("Downloads");
        }
        assert!(told, "clients hear the job changed: {change}");
    }

    // Tapping again, whatever it answers, drops the old reason: that tap's own answer
    // is what stands now.
    for held in [true, false] {
        let up = upgrade(1, &[None], Naming::New);
        let (app, token) = signed_in(&up.app);
        let fix = app.library_health.jobs.turn().await;
        tap_import(&app, &token).await;
        std::fs::remove_file(up.library.join(old_name(1, Naming::New))).unwrap();
        std::fs::remove_dir_all(crate::downloads::staging_dir(&app.data_dir, "j1")).unwrap();
        drop(fix);
        assert!(settled(&app).await.import_error.is_some());
        let fix = held.then(|| app.library_health.jobs.try_turn()).flatten();
        tap_import(&app, &token).await;
        assert_eq!(app.downloads.get("j1").unwrap().import_error, None, "gone once tapped again, held {held}");
        drop(fix);
    }
}

/// Someone who may approve taps Import while a fix holds the library, and before it's
/// done loses the right, or their account: the fix ends and nothing goes in for them.
/// The job says why and they hear. Someone who still may, gets it in.
#[tokio::test]
async fn a_waiting_import_goes_in_only_for_someone_who_still_may() {
    use crate::accounts::Accounts;
    use delune_core::api::Permissions;
    for change in ["demoted", "deleted", "unchanged"] {
        let up = upgrade(2, &[Some(3), None], Naming::New);
        let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("kit", false);
        accounts.set_person_permissions("kit", Permissions { approve: true, ..Permissions::MEMBER });
        let app = AppState { accounts: accounts.clone(), ..up.app.clone() };
        let fix = app.library_health.jobs.turn().await;
        assert_eq!(tap_import(&app, &token).await, axum::http::StatusCode::ACCEPTED, "{change}");
        match change {
            "demoted" => accounts.set_person_permissions("kit", Permissions::MEMBER),
            "deleted" => assert!(accounts.forget_person("kit")),
            _ => {}
        }
        drop(fix);
        let job = settled(&app).await;
        if change == "unchanged" {
            assert_eq!(job.status, JobStatus::Imported, "{change}");
            assert_eq!(audio_in(&up.library), (1..=2).map(new_name).collect::<Vec<_>>(), "{change}");
            continue;
        }
        assert_eq!(job.status, JobStatus::Ready, "not in: {change}");
        assert_eq!(job.import_error.as_deref(), Some("You can't import this any more."), "{change}");
        up.only_the_old_copies(&[Some(3), None], change);
        let inbox = app.notifications.inbox("kit");
        assert!(
            inbox.items.iter().any(|n| n.detail.as_deref() == Some("You can't import this any more.")),
            "they hear why: {change}: {inbox:?}"
        );
    }
}

/// The checked copy `upgrade` made, as a check after a restart would find it again.
fn checked_again(up: &Upgrade) -> Checked {
    up.app.downloads.review("j1").unwrap().2.unwrap()
}

/// delune stops while an import waits for a library fix, and comes back: the tap isn't
/// lost. The job still says it's waiting, and once checked again it goes in, once.
/// If the new check doesn't allow it any more, it doesn't, and the job says why.
#[tokio::test]
async fn a_restart_while_an_import_waits_keeps_the_tap() {
    use crate::store::Database;
    for outcome in ["allowed", "blocked", "not-checked", "imported-meanwhile"] {
        let up = upgrade(2, &[Some(4), None], Naming::New);
        let checked = checked_again(&up);
        let db = Arc::new(Database::in_memory());
        let before =
            AppState { downloads: Arc::new(crate::downloads::Downloads::open(&db)), db: db.clone(), ..up.app.clone() };
        before.downloads.insert_checked(up.app.downloads.get("j1").unwrap(), Some(checked.clone()));
        let (before, token) = signed_in(&before);
        let fix = before.library_health.jobs.turn().await;
        assert_eq!(tap_import(&before, &token).await, axum::http::StatusCode::ACCEPTED);
        assert!(before.downloads.save_if_changed());
        // The restart: the import waiting in the old process never gets its turn.
        std::mem::forget(fix);

        let after = AppState {
            downloads: Arc::new(crate::downloads::Downloads::open(&db)),
            library_health: Arc::default(),
            ..before.clone()
        };
        let job = after.downloads.get("j1").unwrap();
        assert!(job.import_queued, "still says it waits: {outcome}");
        assert_eq!(job.status, JobStatus::Ready, "{outcome}");
        match outcome {
            "allowed" => after.downloads.set_checked("j1", Some(checked.clone())),
            "blocked" => {
                let mut blocked = checked.clone();
                blocked.report.blocked_reason = Some("Two tracks are the same song.".into());
                after.downloads.set_checked("j1", Some(blocked));
            }
            "not-checked" => after.downloads.set_checked("j1", None),
            _ => {
                after.downloads.set_checked("j1", Some(checked.clone()));
                assert_eq!(tap_import(&after, &token).await, axum::http::StatusCode::OK);
            }
        }
        crate::downloads::after_recheck(&after, "j1").await;
        // Checked again later (the naming changed): never a second go.
        crate::downloads::after_recheck(&after, "j1").await;
        let job = settled(&after).await;
        let all = audio_in(&up.library);
        match outcome {
            "allowed" | "imported-meanwhile" => {
                assert_eq!(job.status, JobStatus::Imported, "{outcome}");
                assert_eq!(all, (1..=2).map(new_name).collect::<Vec<_>>(), "once, one copy each: {outcome}");
                assert_eq!(trashed(&up.library), 2, "{outcome}");
                assert_eq!(delune_library::rating::read(&up.library.join(new_name(1))).unwrap(), Some(4), "{outcome}");
                assert_eq!(job.import_error, None, "{outcome}");
            }
            _ => {
                assert_eq!(job.status, JobStatus::Ready, "{outcome}");
                assert_eq!(all, (1..=2).map(|i| old_name(i, Naming::New)).collect::<Vec<_>>(), "{outcome}");
                let why = job.import_error.unwrap_or_else(|| panic!("says why: {outcome}"));
                if outcome == "blocked" {
                    assert_eq!(why, "Two tracks are the same song.");
                }
                let heard = crate::notifications::fit(why.as_str(), crate::notifications::DETAIL_CHARS);
                let inbox = after.notifications.inbox(OWNER);
                assert!(
                    inbox.items.iter().any(|n| n.detail.as_deref() == Some(heard.as_str())),
                    "{outcome}: {inbox:?}"
                );
            }
        }
        assert!(!job.import_queued, "{outcome}");
        after.downloads.save_if_changed();
        let reopened = crate::downloads::Downloads::open(&db);
        assert!(!reopened.get("j1").unwrap().import_queued, "nothing left waiting after another restart: {outcome}");
    }
}
