//! Library fixes over HTTP, swept: who may start, read and undo each, and for every kind
//! of finding and every way a fix can go, that the job says fixed exactly when a fresh
//! check agrees. Libraries are made up, of real tagged files, in temporary folders.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;

struct World {
    app: AppState,
    /// May not tidy.
    member: String,
    /// May tidy; not an admin.
    manager: String,
    admin: String,
    _tmp: tempfile::TempDir,
    library: PathBuf,
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let library = tmp.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (member, _) = accounts.signed_in("sam", false);
    let (manager, _) = accounts.signed_in("kim", false);
    let (admin, _) = accounts.signed_in("alex", true);
    accounts.set_person_permissions("kim", delune_core::api::Role::Manager.permissions().unwrap());
    let app = AppState {
        accounts,
        db: Arc::new(crate::store::Database::in_memory()),
        library: Arc::new(crate::review::LibrarySettings { library_dir: Some(library.clone()), ..Default::default() }),
        ..AppState::default()
    };
    World { app, member, manager, admin, _tmp: tmp, library }
}

impl World {
    async fn call(&self, method: &str, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let response = crate::router(self.app.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn ended(&self, token: &str, started: &Value) -> Value {
        let id = started["id"].as_str().unwrap_or_else(|| panic!("not a job: {started}"));
        let mut events = self.app.changes.subscribe();
        loop {
            let (status, job) = self.call("GET", &format!("/api/v1/library/jobs/{id}"), token, None).await;
            assert_eq!(status, StatusCode::OK, "{job}");
            if job["state"] != "running" {
                return job;
            }
            let _ = tokio::time::timeout(std::time::Duration::from_millis(200), events.recv()).await;
        }
    }

    /// A check made now, once it has finished.
    async fn fresh(&self) -> Value {
        let (status, _) = self.call("POST", "/api/v1/library/health/check", &self.admin, None).await;
        assert_eq!(status, StatusCode::OK);
        let mut events = self.app.changes.subscribe();
        loop {
            let (_, body) = self.call("GET", "/api/v1/library/health", &self.admin, None).await;
            if body["checking"] != true {
                return body;
            }
            let _ = tokio::time::timeout(std::time::Duration::from_millis(200), events.recv()).await;
        }
    }
}

fn findings(health: &Value) -> Vec<Value> {
    health["findings"].as_array().cloned().unwrap_or_default()
}

/// The folders a finding is about, sorted, with its kind.
fn what(finding: &Value) -> (String, Vec<String>) {
    let mut folders: Vec<String> =
        finding["folders"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_owned()).collect();
    folders.sort();
    (finding["kind"].as_str().unwrap().to_owned(), folders)
}

#[allow(clippy::too_many_arguments, reason = "a track is all of these")]
fn track(dir: &Path, file: &str, n: u32, album: &str, artist: &str, date: &str, bits: u64, rate: u64) {
    let (number, title) = (n.to_string(), format!("Song {n}"));
    let tags = [
        ("ALBUM", album),
        ("ALBUMARTIST", artist),
        ("ARTIST", artist),
        ("TITLE", title.as_str()),
        ("TRACKNUMBER", number.as_str()),
        ("DATE", date),
    ];
    delune_library::testing::flac_at(&dir.join(file), &tags, bits, rate);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scenario {
    DuplicateTracks,
    Split,
    DuplicateAlbum,
    MixedRetag,
    Stuck,
    MixedQuality,
}

const SCENARIOS: [Scenario; 6] = [
    Scenario::DuplicateTracks,
    Scenario::Split,
    Scenario::DuplicateAlbum,
    Scenario::MixedRetag,
    Scenario::Stuck,
    Scenario::MixedQuality,
];

/// Make `scenario` under artist `artist`: what kind it is, and a track to change behind its back.
fn make(root: &Path, scenario: Scenario, artist: &str) -> (&'static str, PathBuf) {
    let album = "Ünder the Ωak";
    let dir = root.join(artist).join(album);
    match scenario {
        Scenario::DuplicateTracks => {
            for n in 1..=3 {
                track(&dir, &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", 24, 96_000);
            }
            track(&dir, "Song 1.flac", 1, album, artist, "2020", 16, 44_100);
            ("duplicate-tracks", dir.join("01 - Song 1.flac"))
        }
        Scenario::Split => {
            let other = root.join(format!("{artist}.")).join(format!("{album} (2020)"));
            for n in 1..=4 {
                let to = if n <= 2 { &dir } else { &other };
                track(to, &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", 24, 96_000);
            }
            ("split-album", other.join("04 - Song 4.flac"))
        }
        Scenario::DuplicateAlbum => {
            let other = root.join(artist).join(format!("{album} [CD]"));
            for n in 1..=3 {
                track(&dir, &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", 24, 96_000);
                track(&other, &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", 16, 44_100);
            }
            ("duplicate-album", other.join("01 - Song 1.flac"))
        }
        Scenario::MixedRetag => {
            for n in 1..=3 {
                let date = if n == 3 { "2019" } else { "2020" };
                track(&dir, &format!("0{n} - Song {n}.flac"), n, album, artist, date, 24, 96_000);
            }
            ("mixed-album", dir.join("03 - Song 3.flac"))
        }
        Scenario::Stuck => {
            for n in 1..=2 {
                track(&dir, &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", 24, 96_000);
            }
            // Of another album, naming no artist: there's no folder it could go to.
            let lost = dir.join("03 - Lost.flac");
            delune_library::testing::flac_at(&lost, &[("ALBUM", "Some Other Record"), ("TITLE", "Lost")], 24, 96_000);
            ("mixed-album", lost)
        }
        Scenario::MixedQuality => {
            for n in 1..=3 {
                let (bits, rate) = if n == 1 { (16, 44_100) } else { (24, 96_000) };
                track(&dir, &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", bits, rate);
            }
            ("mixed-quality", dir.join("01 - Song 1.flac"))
        }
    }
}

/// Every file in the library outside the trash, with each track's album tags.
fn state(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".delune-") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.push(format!("{relative} {:?}", delune_library::tidy::identity(&path).ok()));
            }
        }
    }
    out.sort();
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Once,
    Twice,
    Modified,
    Deleted,
    /// An import adds a track to the album after the check.
    DuringImport,
    ReadOnly,
}

const MODES: [Mode; 6] = [Mode::Once, Mode::Twice, Mode::Modified, Mode::Deleted, Mode::DuringImport, Mode::ReadOnly];

fn ignores_permissions(root: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    let probe = root.join("probe");
    std::fs::create_dir_all(&probe).unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o555)).unwrap();
    let wrote = std::fs::write(probe.join("x"), b"x").is_ok();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(&probe).unwrap();
    wrote
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// One fix through the API; `Err` says what went wrong.
#[allow(clippy::too_many_lines, reason = "one case for each mode, side by side")]
async fn case(scenario: Scenario, mode: Mode) -> Result<(), String> {
    let world = world();
    let root = world.library.clone();
    if mode == Mode::ReadOnly && ignores_permissions(&root) {
        return Ok(());
    }
    let (kind, victim) = make(&root, scenario, "Pale Orchard");
    let health = world.fresh().await;
    let shown = findings(&health);
    let Some(finding) = shown.iter().find(|f| f["kind"] == kind).cloned() else {
        return Err(format!("not found: {health}"));
    };
    let id = finding["id"].clone();
    match mode {
        Mode::Modified => {
            let mut bytes = std::fs::read(&victim).unwrap();
            bytes.extend_from_slice(b"\0\0");
            std::fs::write(&victim, bytes).unwrap();
        }
        Mode::Deleted => std::fs::remove_file(&victim).unwrap(),
        Mode::DuringImport => {
            let dir = victim.parent().unwrap();
            track(dir, "09 - Just Arrived.flac", 9, "Ünder the Ωak", "Pale Orchard", "2020", 24, 96_000);
        }
        Mode::ReadOnly => {
            // The folder a fix empties, or the track a retag rewrites.
            let locked = if kind == "mixed-album" { victim.clone() } else { victim.parent().unwrap().to_path_buf() };
            set_mode(&locked, if locked.is_dir() { 0o555 } else { 0o444 });
        }
        Mode::Once | Mode::Twice => {}
    }
    let before = state(&root);
    let (status, started) =
        world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": id }))).await;
    if scenario == Scenario::MixedQuality {
        return if status == StatusCode::CONFLICT && started["code"] == "flag-only" && state(&root) == before {
            Ok(())
        } else {
            Err(format!("a flag: {status} {started}"))
        };
    }
    if status != StatusCode::ACCEPTED {
        return Err(format!("not started: {status} {started}"));
    }
    let job = world.ended(&world.manager, &started).await;
    if mode == Mode::ReadOnly {
        writable_again(&root);
    }
    let after = world.fresh().await;
    let gone = !findings(&after).iter().any(|f| what(f) == what(&finding));
    let said_fixed = job["state"] == "done" && job["fixed"] == 1;
    // A change made since the check may settle it by itself (the extra copy deleted); then only the job's own word
    // counts, and it mustn't say fixed.
    let stale = matches!(mode, Mode::Modified | Mode::Deleted | Mode::DuringImport);
    if (said_fixed || !stale) && said_fixed != gone {
        return Err(format!(
            "the job said {job} but a fresh check {} it",
            if gone { "doesn't find" } else { "still finds" }
        ));
    }
    let expected_code = match (scenario, mode) {
        (Scenario::Stuck, Mode::Once | Mode::Twice | Mode::ReadOnly) => Some("stuck"),
        (_, Mode::Modified | Mode::Deleted | Mode::DuringImport) => Some("changed"),
        (_, Mode::ReadOnly) => Some("fix-failed"),
        _ => None,
    };
    if job["code"].as_str() != expected_code {
        return Err(format!("wanted {expected_code:?}: {job}"));
    }
    if !said_fixed {
        if state(&root) != before {
            return Err(format!("failed, and the library changed: {job}"));
        }
        let trash = &after["trash"];
        if trash != &json!([]) {
            return Err(format!("a fix that changed nothing is in Recent changes: {trash}"));
        }
        return Ok(());
    }
    if mode == Mode::Twice {
        let (status, again) =
            world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": id }))).await;
        if status != StatusCode::CONFLICT || again["code"] != "changed" {
            return Err(format!("fixed twice: {status} {again}"));
        }
    }
    // One undo, then another: both done, and it's all as it was.
    let batch = job["batch"].as_str().ok_or("no batch")?.to_owned();
    for n in 0..2 {
        let (status, undo) =
            world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.manager, None).await;
        if status != StatusCode::ACCEPTED {
            return Err(format!("undo {n}: {status} {undo}"));
        }
        let undone = world.ended(&world.manager, &undo).await;
        if undone["state"] != "done" || undone["left"] != json!([]) {
            return Err(format!("undo {n}: {undone}"));
        }
        if state(&root) != before {
            return Err(format!("undo {n} didn't put it back"));
        }
    }
    if !findings(&world.fresh().await).iter().any(|f| what(f) == what(&finding)) {
        return Err("undone, but a fresh check doesn't find it again".into());
    }
    Ok(())
}

fn writable_again(root: &Path) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        set_mode(&dir, 0o755);
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            if entry.path().is_dir() {
                stack.push(entry.path());
            } else {
                set_mode(&entry.path(), 0o644);
            }
        }
    }
}

#[tokio::test]
async fn a_fix_job_says_fixed_exactly_when_a_fresh_check_agrees() {
    let mut failures = Vec::new();
    for scenario in SCENARIOS {
        for mode in MODES {
            if let Err(why) = case(scenario, mode).await {
                failures.push(format!("{scenario:?} {mode:?}: {why}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Tidy all over one of every kind, one changed since the check and one with nowhere to go: it counts what a fresh
/// check no longer finds as fixed and the rest as skipped, and one undo puts it all back.
#[tokio::test]
async fn tidy_all_over_mixed_findings_counts_only_what_it_fixed() {
    let world = world();
    let root = world.library.clone();
    let mut victims = Vec::new();
    for (n, scenario) in SCENARIOS.iter().enumerate() {
        victims.push(make(&root, *scenario, &format!("Artist {n} Ψ")));
    }
    // And one more held twice that changes after the check.
    let (_, stale) = make(&root, Scenario::DuplicateTracks, "Artist Changed");
    let before = state(&root);
    let health = world.fresh().await;
    let shown = findings(&health);
    assert_eq!(shown.len(), 7, "{health}");
    let mut bytes = std::fs::read(&stale).unwrap();
    bytes.extend_from_slice(b"\0\0");
    std::fs::write(&stale, &bytes).unwrap();
    let changed = state(&root);

    let (status, refused) =
        world.call("POST", "/api/v1/library/tidy", &world.member, Some(json!({ "confirm": true }))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));
    let (status, started) =
        world.call("POST", "/api/v1/library/tidy", &world.manager, Some(json!({ "confirm": true }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["items"].as_array().unwrap().len(), 6, "every one but the flag: {started}");
    let job = world.ended(&world.manager, &started).await;
    let after = world.fresh().await;
    let gone = shown.iter().filter(|f| !findings(&after).iter().any(|g| what(g) == what(f))).count();
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!((job["fixed"].as_u64(), job["skipped"].as_u64()), (Some(gone as u64), Some(2)), "{job}\n{after}");
    assert_eq!(gone, 4, "{after}");

    let batch = job["batch"].as_str().unwrap().to_owned();
    let (_, undo) = world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.manager, None).await;
    assert_eq!(world.ended(&world.manager, &undo).await["left"], json!([]));
    assert_eq!(state(&root), changed, "one undo puts it all back");
    assert_eq!(findings(&world.fresh().await).len(), 7);
    let _ = before;

    // Tidied again, then someone puts a file where one was taken away: the undo leaves theirs and says so.
    let (_, started) =
        world.call("POST", "/api/v1/library/tidy", &world.manager, Some(json!({ "confirm": true }))).await;
    let job = world.ended(&world.manager, &started).await;
    let batch = job["batch"].as_str().unwrap().to_owned();
    let taken = root.join("Artist 0 Ψ/Ünder the Ωak/Song 1.flac");
    assert!(!taken.exists(), "{job}");
    std::fs::write(&taken, b"someone's own").unwrap();
    let (_, undo) = world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.manager, None).await;
    let undone = world.ended(&world.manager, &undo).await;
    assert_eq!(undone["left"], json!(["Artist 0 Ψ/Ünder the Ωak/Song 1.flac"]), "{undone}");
    assert_eq!(std::fs::read(&taken).unwrap(), b"someone's own");
    // What stayed can still be undone once theirs is out of the way.
    let listed = world.fresh().await;
    assert!(listed["trash"].as_array().unwrap().iter().any(|b| b["id"] == batch), "{listed}");
}

/// Who may do what. `None` for a person means any answer but these.
#[tokio::test]
#[allow(clippy::type_complexity, reason = "one row per request")]
async fn every_fix_answers_each_person_as_their_permissions_say() {
    let world = world();
    make(&world.library, Scenario::DuplicateTracks, "Pale Orchard");
    let forbidden = StatusCode::FORBIDDEN;
    let ok = StatusCode::OK;
    let conflict = StatusCode::CONFLICT;
    let bad = StatusCode::BAD_REQUEST;
    let not_found = StatusCode::NOT_FOUND;
    // (method, uri, body, member, manager, admin)
    let table: Vec<(&str, &str, Option<Value>, StatusCode, StatusCode, StatusCode)> = vec![
        ("GET", "/api/v1/library/health", None, forbidden, ok, ok),
        ("POST", "/api/v1/library/health/check", None, forbidden, ok, ok),
        ("POST", "/api/v1/library/health/fix", Some(json!({ "id": "nope" })), forbidden, conflict, conflict),
        ("POST", "/api/v1/library/health/fix-all", Some(json!({})), forbidden, bad, bad),
        (
            "POST",
            "/api/v1/library/health/fix-all",
            Some(json!({ "confirm": true, "ids": ["nope"] })),
            forbidden,
            conflict,
            conflict,
        ),
        ("POST", "/api/v1/library/tidy", Some(json!({})), forbidden, bad, bad),
        (
            "POST",
            "/api/v1/library/tidy",
            Some(json!({ "confirm": true, "ids": ["nope"] })),
            forbidden,
            conflict,
            conflict,
        ),
        ("POST", "/api/v1/library/fix-all", Some(json!({})), forbidden, bad, bad),
        (
            "POST",
            "/api/v1/library/fix-all",
            Some(json!({ "confirm": true, "ids": ["nope"] })),
            forbidden,
            conflict,
            conflict,
        ),
        (
            "POST",
            "/api/v1/library/splits/fix",
            Some(json!({ "id": "nope", "confirm": true })),
            forbidden,
            forbidden,
            conflict,
        ),
        ("POST", "/api/v1/library/splits/fix-all", Some(json!({ "confirm": true })), forbidden, forbidden, conflict),
        ("POST", "/api/v1/library/tags/fix", Some(json!({ "id": "nope" })), forbidden, conflict, conflict),
        ("POST", "/api/v1/library/trash/..%2Fescape/restore", None, forbidden, bad, bad),
        ("POST", "/api/v1/library/trash/.hidden/restore", None, forbidden, bad, bad),
        (
            "POST",
            "/api/v1/library/health/ignore",
            Some(json!({ "key": "k" })),
            forbidden,
            StatusCode::NO_CONTENT,
            StatusCode::NO_CONTENT,
        ),
        ("DELETE", "/api/v1/library/health/ignore", None, forbidden, StatusCode::NO_CONTENT, StatusCode::NO_CONTENT),
        ("GET", "/api/v1/library/jobs", None, ok, ok, ok),
        ("GET", "/api/v1/library/jobs/lj-0000", None, not_found, not_found, not_found),
    ];
    let mut failures = Vec::new();
    // A first check, so the fixes have something to look in.
    world.fresh().await;
    for (method, uri, body, member, manager, admin) in &table {
        for (who, token, wanted) in
            [("member", &world.member, member), ("manager", &world.manager, manager), ("admin", &world.admin, admin)]
        {
            let (status, answer) = world.call(method, uri, token, body.clone()).await;
            if status != *wanted {
                failures.push(format!("{method} {uri} as {who}: {status}, wanted {wanted}: {answer}"));
            }
            if status == forbidden && answer["code"] != "not-allowed" {
                failures.push(format!("{method} {uri} as {who}: refused without saying why: {answer}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Someone who started a fix and then lost the permission can't read it, list it or undo it; their old job still
/// can't be read by anyone else either.
#[tokio::test]
async fn a_person_who_lost_the_permission_can_no_longer_read_or_undo_their_fix() {
    let world = world();
    make(&world.library, Scenario::DuplicateTracks, "Pale Orchard");
    let health = world.fresh().await;
    let id = findings(&health)[0]["id"].clone();
    let (_, started) =
        world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": id }))).await;
    let job = world.ended(&world.manager, &started).await;
    let (job_id, batch) = (job["id"].as_str().unwrap().to_owned(), job["batch"].as_str().unwrap().to_owned());
    let (status, _) = world.call("GET", &format!("/api/v1/library/jobs/{job_id}"), &world.admin, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another person's job looks like none");

    world.app.accounts.set_person_permissions("kim", delune_core::api::Permissions::MEMBER);
    let (status, refused) = world.call("GET", &format!("/api/v1/library/jobs/{job_id}"), &world.manager, None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));
    let (_, listed) = world.call("GET", "/api/v1/library/jobs", &world.manager, None).await;
    assert_eq!(listed["jobs"], json!([]));
    let (status, _) = world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.manager, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": id }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!world.library.join("Pale Orchard/Ünder the Ωak/Song 1.flac").exists(), "nothing was undone");

    // Given it back: it's theirs to read again.
    world.app.accounts.set_person_permissions("kim", delune_core::api::Role::Manager.permissions().unwrap());
    let (status, _) = world.call("GET", &format!("/api/v1/library/jobs/{job_id}"), &world.manager, None).await;
    assert_eq!(status, StatusCode::OK);
}

/// Deezer's cover is only taken when a fresh check wouldn't call it small again.
#[test]
fn only_a_cover_that_isnt_small_replaces_one() {
    fn png(side: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes
    }
    let small = delune_library::tagcheck::SMALL_COVER;
    let cases: Vec<(u32, Option<u32>, bool)> = vec![
        (1000, None, true),
        (1000, Some(120), true),
        (1000, Some(1000), false),
        (1000, Some(1200), false),
        (small, None, true),
        (small, Some(small - 1), true),
        (small - 1, None, false),
        (small - 1, Some(100), false),
        (300, Some(120), false),
        (120, Some(100), false),
        (0, None, false),
    ];
    for (side, current, wanted) in cases {
        assert_eq!(crate::tag_fixer::better_cover(&png(side), current), wanted, "{side} over {current:?}");
    }
    assert!(!crate::tag_fixer::better_cover(b"not an image", None));
}

/// Undo needs what the fix needed: a split-albums fix is an admin's to undo, and so is a batch from before that was
/// noted.
#[tokio::test]
async fn undoing_an_admin_only_fix_is_for_admins() {
    let world = world();
    make(&world.library, Scenario::Split, "Pale Orchard");
    // Folder splits come from the library check.
    world.fresh().await;
    let (status, splits) = world.call("GET", "/api/v1/library/splits", &world.admin, None).await;
    assert_eq!(status, StatusCode::OK, "{splits}");
    let mut splits = splits;
    let mut events = world.app.changes.subscribe();
    while splits["checking"] == true {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), events.recv()).await;
        splits = world.call("GET", "/api/v1/library/splits", &world.admin, None).await.1;
    }
    let id = splits["findings"][0]["id"].clone();
    assert!(id.is_string(), "{splits}");
    let (status, started) = world
        .call("POST", "/api/v1/library/splits/fix", &world.admin, Some(json!({ "id": id, "confirm": true })))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let job = world.ended(&world.admin, &started).await;
    assert_eq!(job["state"], "done", "{job}");
    let batch = job["batch"].as_str().unwrap().to_owned();
    let undo = format!("/api/v1/library/trash/{batch}/restore");
    let fixed = state(&world.library);

    let (status, refused) = world.call("POST", &undo, &world.manager, None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));
    assert_eq!(state(&world.library), fixed, "nothing was undone");
    let (status, started) = world.call("POST", &undo, &world.admin, None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let undone = world.ended(&world.admin, &started).await;
    assert_eq!((&undone["state"], &undone["left"]), (&json!("done"), &json!([])), "{undone}");
    assert_ne!(state(&world.library), fixed, "the admin's undo put it back");

    // A batch that says nothing of what it needs: an admin's.
    let old = delune_library::trash::batch_name();
    let (_, track) = make(&world.library, Scenario::MixedQuality, "Kaito Mirelle");
    let relative = track.strip_prefix(&world.library).unwrap().to_string_lossy().into_owned();
    delune_library::trash::put(&world.library, &relative, &old).unwrap();
    delune_library::trash::describe(&world.library, &old, "An older fix");
    let undo = format!("/api/v1/library/trash/{old}/restore");
    let (status, _) = world.call("POST", &undo, &world.manager, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!track.exists());
    let (status, started) = world.call("POST", &undo, &world.admin, None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(world.ended(&world.admin, &started).await["left"], json!([]));
    assert!(track.exists());

    // A manager's own fix stays theirs to undo.
    let (_, _) = make(&world.library, Scenario::DuplicateTracks, "Ψ Collective");
    let health = world.fresh().await;
    let id = findings(&health).iter().find(|f| f["kind"] == "duplicate-tracks").unwrap()["id"].clone();
    let (_, started) =
        world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": id }))).await;
    let batch = world.ended(&world.manager, &started).await["batch"].as_str().unwrap().to_owned();
    assert_eq!(delune_library::trash::need(&world.library, &batch), Some("delete"));
    let (status, _) = world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.manager, None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
}

// MARK: A split album with a track that can't move

/// Where the track of another album sits, and what it says.
#[derive(Debug, Clone, Copy)]
struct Stray {
    /// In the folder that moves, not the fuller one, which is kept.
    in_moving: bool,
    /// Its date, when not the album's.
    dated: bool,
    /// It names the album's artist as its album artist: it has a folder to go to.
    home: bool,
}

const STRAYS: [Stray; 6] = [
    Stray { in_moving: false, dated: false, home: false },
    Stray { in_moving: true, dated: false, home: false },
    Stray { in_moving: false, dated: true, home: false },
    Stray { in_moving: true, dated: true, home: false },
    Stray { in_moving: false, dated: false, home: true },
    Stray { in_moving: true, dated: false, home: true },
];

/// A 6-track album over two folders, and a track of another album: with no album artist, there's no folder it could
/// go to. Gives the folder that's kept.
fn split_with_stray(root: &Path, stray: Stray) -> String {
    let (artist, album) = ("Pale Orchard", "Ünder the Ωak");
    let (kept, moving) = (format!("{artist}./{album} (2020)"), format!("{artist}/{album}"));
    for n in 1..=6 {
        let to = if n <= 4 { &kept } else { &moving };
        track(&root.join(to), &format!("0{n} - Song {n}.flac"), n, album, artist, "2020", 24, 96_000);
    }
    let lost = root.join(if stray.in_moving { &moving } else { &kept }).join("50 - Lost.flac");
    let mut tags =
        vec![("ALBUM", "A Different Record"), ("TITLE", "Lost"), ("DATE", if stray.dated { "1999" } else { "2020" })];
    if stray.home {
        tags.push(("ALBUMARTIST", artist));
    }
    delune_library::testing::flac_at(&lost, &tags, 24, 96_000);
    kept
}

/// After a fix of [`split_with_stray`]: one album, all six tracks in the folder kept, on Library and on Split albums
/// alike, and the track of another album still in the library: moved to its own folder, or found on its own, with why.
async fn merged_around_the_stray(world: &World, kept: &str, stray: Stray) {
    let (after, root) = (world.fresh().await, &world.library);
    let found: Vec<(String, Vec<String>)> = findings(&after).iter().map(what).collect();
    assert!(!found.iter().any(|(kind, _)| kind == "split-album"), "still split: {after}");
    for n in 1..=6 {
        assert!(root.join(kept).join(format!("0{n} - Song {n}.flac")).exists(), "track {n} isn't with the rest");
    }
    let lost: Vec<String> = state(root).into_iter().filter(|f| f.contains("50 - Lost.flac")).collect();
    assert_eq!(lost.len(), 1, "the track of another album went somewhere: {lost:?}");
    let its_folder = |folders: &[String]| folders.iter().any(|f| lost[0].starts_with(&format!("{f}/")));
    let mixed = found.iter().any(|(kind, folders)| kind == "mixed-album" && its_folder(folders));
    assert_eq!(mixed, !stray.home, "{stray:?}: found on its own exactly when it's stuck: {after}");

    let splits = world.splits().await;
    let listed: Vec<&Value> = splits["findings"].as_array().unwrap().iter().collect();
    let as_split: Vec<&&Value> = listed
        .iter()
        .filter(|f| f["kind"] != "mixed" && f["folders"].as_array().unwrap().iter().any(|d| d == kept))
        .collect();
    assert!(as_split.is_empty(), "{stray:?}: Split albums still lists it as several: {as_split:?}");
    if !stray.home {
        let shown = listed.iter().find(|f| f["kind"] == "mixed" && f["folders"] == json!([kept]));
        let shown = shown.unwrap_or_else(|| panic!("{stray:?}: the stuck track isn't on Split albums: {splits}"));
        assert_eq!(shown["blocked"], "other-album", "shown with why, not a fix that would refuse: {shown}");
    }
}

impl World {
    /// Split albums, checked now, once it's done.
    async fn splits(&self) -> Value {
        let (status, _) = self.call("POST", "/api/v1/library/splits/check", &self.admin, None).await;
        assert!(status.is_success(), "{status}");
        let mut events = self.app.changes.subscribe();
        loop {
            let (_, body) = self.call("GET", "/api/v1/library/splits", &self.admin, None).await;
            if body["checking"] != true {
                return body;
            }
            let _ = tokio::time::timeout(std::time::Duration::from_millis(200), events.recv()).await;
        }
    }
}

#[tokio::test]
async fn tidy_all_merges_a_split_album_around_a_track_of_another_album() {
    for stray in STRAYS {
        let world = world();
        let kept = split_with_stray(&world.library, stray);
        let shown = findings(&world.fresh().await);
        assert!(shown.iter().any(|f| f["kind"] == "split-album"), "{shown:?}");
        let (status, started) =
            world.call("POST", "/api/v1/library/tidy", &world.manager, Some(json!({ "confirm": true }))).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        let job = world.ended(&world.manager, &started).await;
        merged_around_the_stray(&world, &kept, stray).await;
        assert_eq!(job["state"], "done", "{job}");
        assert_eq!(job["fixed"], 1, "{stray:?}: the split is fixed: {job}");
        // One undo puts the split back.
        let batch = job["batch"].as_str().unwrap().to_owned();
        let (_, undo) =
            world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.manager, None).await;
        assert_eq!(world.ended(&world.manager, &undo).await["left"], json!([]));
        assert!(findings(&world.fresh().await).iter().any(|f| f["kind"] == "split-album"));
    }
}

#[tokio::test]
async fn a_split_album_fix_merges_around_a_track_of_another_album() {
    for stray in STRAYS {
        let world = world();
        let kept = split_with_stray(&world.library, stray);
        let health = world.fresh().await;
        let split = findings(&health).into_iter().find(|f| f["kind"] == "split-album").expect("split");
        let (status, started) =
            world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": split["id"] }))).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        let job = world.ended(&world.manager, &started).await;
        assert_eq!((&job["state"], &job["fixed"]), (&json!("done"), &json!(1)), "{stray:?}: {job}");
        merged_around_the_stray(&world, &kept, stray).await;
    }
}

#[tokio::test]
async fn fix_all_merges_a_split_album_around_a_track_of_another_album() {
    for stray in STRAYS {
        let world = world();
        let kept = split_with_stray(&world.library, stray);
        let scan = delune_library::health::scan(&world.library);
        let split = scan.findings.into_iter().find(|f| f.kind == delune_library::health::Kind::SplitAlbum).unwrap();
        let year = crate::tag_fixer::Proposal::year_for(&world.library, &kept, "2021");
        let (_, ended) = begin(&world.app, move |progress| async move {
            let root = progress.app_state().library.library_dir.clone().unwrap();
            let tags = year.into_iter().collect();
            let item = Some(crate::library_jobs::Item::Health(split));
            crate::library_checks::fix_all_of(&progress, &root, item, tags).await
        });
        let done = ended.await.unwrap().expect("done");
        assert_eq!((done.fixed, done.skipped), (1, 0), "{stray:?}: {done:?}");
        assert!(done.batch.is_some());
        merged_around_the_stray(&world, &kept, stray).await;
    }
}

// MARK: A write that outlives the job's limit

fn admin() -> crate::accounts::CurrentUser {
    crate::accounts::CurrentUser {
        username: "alex".to_owned(),
        admin: true,
        permissions: delune_core::api::Permissions::ALL,
        can_import: true,
        session: None,
    }
}

pub(crate) fn begin<F, Fut>(
    app: &AppState,
    work: F,
) -> (delune_core::api::LibraryJob, tokio::sync::oneshot::Receiver<crate::library_jobs::Outcome>)
where
    F: FnOnce(crate::library_jobs::Progress) -> Fut + Send + 'static,
    Fut: Future<Output = crate::library_jobs::Outcome> + Send + 'static,
{
    let plan = crate::library_jobs::Plan {
        kind: delune_core::api::LibraryJobKind::HealthFix,
        need: crate::library_jobs::Need::Admin,
        label: "A test".to_owned(),
        items: Vec::new(),
    };
    crate::library_jobs::begin_watched(app, &admin(), plan, work)
}

/// Run `slow` with its first write stuck past the job's limit: it fails, out of time, and the next job's write waits
/// until the stuck one is done.
pub(crate) async fn held_past_the_limit(app: &AppState, library: &Path, slow: impl Future<Output = String>) {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let log = Arc::new(Mutex::new(Vec::<&str>::new()));
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (released, calls) = (Arc::new(Mutex::new(released)), Arc::new(AtomicUsize::new(0)));
    let writes = log.clone();
    crate::library_jobs::test_hooks::on_write(
        library,
        Arc::new(move || {
            if calls.fetch_add(1, SeqCst) == 0 {
                writes.lock().unwrap().push("slow starts");
                let _ = released.lock().unwrap().recv();
                writes.lock().unwrap().push("slow ends");
            } else {
                writes.lock().unwrap().push("next");
            }
        }),
    );
    app.library_health.jobs.set_limit(std::time::Duration::from_millis(300));
    assert_eq!(slow.await, "The fix took too long.");
    app.library_health.jobs.set_limit(std::time::Duration::ZERO);
    let root = library.to_path_buf();
    let (_, mut next) = begin(app, move |_| async move {
        let _ = tokio::task::spawn_blocking(move || crate::library_jobs::writing(&root)).await;
        Ok(crate::library_jobs::Done::default())
    });
    // It mustn't write while the slow one still is; a moment is long enough for one that would.
    let early = tokio::time::timeout(std::time::Duration::from_millis(300), &mut next).await.is_ok();
    release.send(()).unwrap();
    if !early {
        next.await.unwrap().unwrap();
    }
    assert_eq!(*log.lock().unwrap(), ["slow starts", "slow ends", "next"], "the next job wrote while one still was");
}

async fn error_of(world: &World, token: &str, started: &Value) -> String {
    let job = world.ended(token, started).await;
    job["error"].as_str().unwrap_or_else(|| panic!("didn't fail: {job}")).to_owned()
}

#[tokio::test]
async fn a_library_fix_past_its_limit_holds_the_library_until_its_write_is_done() {
    let world = world();
    make(&world.library, Scenario::DuplicateTracks, "Pale Orchard");
    let id = findings(&world.fresh().await)[0]["id"].clone();
    held_past_the_limit(&world.app, &world.library, async {
        let (_, started) =
            world.call("POST", "/api/v1/library/health/fix", &world.admin, Some(json!({ "id": id }))).await;
        error_of(&world, &world.admin, &started).await
    })
    .await;
}

#[tokio::test]
async fn an_undo_past_its_limit_holds_the_library_until_its_write_is_done() {
    let world = world();
    make(&world.library, Scenario::DuplicateTracks, "Pale Orchard");
    let id = findings(&world.fresh().await)[0]["id"].clone();
    let (_, started) = world.call("POST", "/api/v1/library/health/fix", &world.admin, Some(json!({ "id": id }))).await;
    let batch = world.ended(&world.admin, &started).await["batch"].as_str().unwrap().to_owned();
    held_past_the_limit(&world.app, &world.library, async {
        let (_, started) =
            world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.admin, None).await;
        error_of(&world, &world.admin, &started).await
    })
    .await;
}

/// An album without a year, for a fix of its tags.
fn yearless(root: &Path) -> String {
    let folder = "Pale Orchard/Ünder the Ωak";
    for n in 1..=3 {
        let (number, title) = (n.to_string(), format!("Song {n}"));
        let tags = [
            ("ALBUM", "Ünder the Ωak"),
            ("ALBUMARTIST", "Pale Orchard"),
            ("ARTIST", "Pale Orchard"),
            ("TITLE", title.as_str()),
            ("TRACKNUMBER", number.as_str()),
        ];
        delune_library::testing::flac_at(&root.join(folder).join(format!("0{n} - Song {n}.flac")), &tags, 24, 96_000);
    }
    folder.to_owned()
}

#[tokio::test]
async fn a_tags_fix_past_its_limit_holds_the_library_until_its_write_is_done() {
    let world = world();
    let folder = yearless(&world.library);
    let proposal = crate::tag_fixer::Proposal::year_for(&world.library, &folder, "2021").expect("a year to fill in");
    held_past_the_limit(&world.app, &world.library, async {
        let (_, ended) = begin(&world.app, move |progress| async move {
            let (app, root) = (progress.app_state(), progress.app_state().library.library_dir.clone().unwrap());
            crate::tag_fixer::apply(&progress, &app, root, proposal, "A year".to_owned(), "test").await
        });
        ended.await.unwrap().unwrap_err().message
    })
    .await;
}

#[tokio::test]
async fn fix_all_past_its_limit_holds_the_library_until_its_tidy_is_done() {
    let world = world();
    make(&world.library, Scenario::DuplicateTracks, "Pale Orchard");
    let finding = delune_library::health::scan(&world.library).findings.remove(0);
    held_past_the_limit(&world.app, &world.library, async {
        let (_, ended) = begin(&world.app, move |progress| async move {
            let root = progress.app_state().library.library_dir.clone().unwrap();
            let item = Some(crate::library_jobs::Item::Health(finding));
            crate::library_checks::fix_all_of(&progress, &root, item, Vec::new()).await
        });
        ended.await.unwrap().unwrap_err().message
    })
    .await;
}

#[tokio::test]
async fn fix_all_past_its_limit_holds_the_library_until_its_tags_are_done() {
    let world = world();
    let folder = yearless(&world.library);
    let proposal = crate::tag_fixer::Proposal::year_for(&world.library, &folder, "2021").expect("a year to fill in");
    held_past_the_limit(&world.app, &world.library, async {
        let (_, ended) = begin(&world.app, move |progress| async move {
            let root = progress.app_state().library.library_dir.clone().unwrap();
            crate::library_checks::fix_all_of(&progress, &root, None, vec![proposal]).await
        });
        ended.await.unwrap().unwrap_err().message
    })
    .await;
}

// MARK: Who sees an Undo

#[tokio::test]
async fn only_who_may_undo_a_change_is_offered_its_undo() {
    let world = world();
    make(&world.library, Scenario::DuplicateTracks, "Pale Orchard");
    let id = findings(&world.fresh().await)[0]["id"].clone();
    let (_, started) =
        world.call("POST", "/api/v1/library/health/fix", &world.manager, Some(json!({ "id": id }))).await;
    let mine = world.ended(&world.manager, &started).await["batch"].as_str().unwrap().to_owned();
    // An older batch, which says nothing of what it needs: an admin's.
    let old = delune_library::trash::batch_name();
    let (_, track) = make(&world.library, Scenario::MixedQuality, "Kaito Mirelle");
    let relative = track.strip_prefix(&world.library).unwrap().to_string_lossy().into_owned();
    delune_library::trash::put(&world.library, &relative, &old).unwrap();
    delune_library::trash::describe(&world.library, &old, "An older fix");

    for (token, want_mine, want_old) in [(&world.manager, true, false), (&world.admin, true, true)] {
        let (status, health) = world.call("GET", "/api/v1/library/health", token, None).await;
        assert_eq!(status, StatusCode::OK);
        let may =
            |id: &str| health["trash"].as_array().unwrap().iter().find(|b| b["id"] == id).unwrap()["may_undo"].clone();
        assert_eq!((may(&mine), may(&old)), (json!(want_mine), json!(want_old)), "{health}");
        let (_, checks) = world.call("GET", "/api/v1/library/checks", token, None).await;
        let may = |id: &str| {
            checks["changes"].as_array().unwrap().iter().find(|b| b["id"] == id).unwrap()["may_undo"].clone()
        };
        assert_eq!((may(&mine), may(&old)), (json!(want_mine), json!(want_old)), "{checks}");
    }
}
