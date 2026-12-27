//! The library healing itself: split albums delune's imports made join by themselves
//! (and only those), blanks fill in without overwriting anything, Undo puts both back
//! for good, and failed downloads resume only when their sharer is back, a few times.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Query;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use delune_core::api::{DownloadJob, FileStatus, JobStatus, NotificationKind};
use delune_library::album_tags;
use delune_library::testing::flac;
use futures_util::future::BoxFuture;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;
use crate::downloads::Arrived;
use crate::self_heal::{self, Ran, Resume, Resumer, Sharers};

struct World {
    app: AppState,
    admin: String,
    /// Sam: signed in, not an admin.
    member: String,
    library: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.library);
    }
}

fn world(deezer: Option<String>) -> World {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let library = std::env::temp_dir().join(format!("delune-self-heal-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&library).unwrap();
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (admin, _) = accounts.signed_in("alex", true);
    let (member, _) = accounts.signed_in("sam", false);
    let db = Arc::new(crate::store::Database::in_memory());
    let explore = deezer.map_or_else(Arc::default, |deezer| {
        let endpoints = crate::explore::Endpoints {
            deezer,
            listenbrainz: "http://listenbrainz.invalid".into(),
            listenbrainz_labs: "http://listenbrainz.invalid".into(),
            musicbrainz: "http://musicbrainz.invalid".into(),
        };
        Arc::new(crate::explore::Explore::with(&db, endpoints, None))
    });
    let app = AppState {
        accounts,
        db,
        explore,
        library: Arc::new(crate::review::LibrarySettings { library_dir: Some(library.clone()), ..Default::default() }),
        ..AppState::default()
    };
    World { app, admin, member, library }
}

impl World {
    async fn call(&self, method: &str, uri: &str) -> (StatusCode, Value) {
        self.send(&self.admin, method, uri, None).await
    }

    async fn send(&self, token: &str, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let response = crate::router(self.app.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    /// Undo trash batch `batch` from Recent changes, as an admin would, and wait for it.
    async fn undo(&self, batch: &str) -> Value {
        let (status, started) = self.call("POST", &format!("/api/v1/library/trash/{batch}/restore")).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        let id = started["id"].as_str().unwrap().to_owned();
        for _ in 0..400 {
            let (_, job) = self.call("GET", &format!("/api/v1/library/jobs/{id}")).await;
            if job["state"] != "running" {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the undo never ended")
    }

    /// Turn Fix on its own on or off, as the admin does in Settings > Library.
    async fn auto_fix(&self, on: bool) {
        let (status, body) =
            self.send(&self.admin, "PUT", "/api/v1/library/options", Some(json!({ "auto_fix": on }))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["auto_fix"], on);
    }

    /// delune just imported `files` (library-relative).
    fn imported(&self, files: &[&str]) {
        let job: DownloadJob = serde_json::from_value(json!({
            "id": "j1", "username": "peer", "folder": "x", "title": "x", "parent": null, "created_at": 1,
            "status": "imported", "files": [], "bytes": 0, "total_bytes": 0, "review": "ready",
            "requested_by": "alex", "imported_to": "x", "imported_at": 2,
        }))
        .unwrap();
        self_heal::arrival(&self.app, &Arrived { job, files: files.iter().map(|f| (*f).to_owned()).collect() });
    }
}

fn batches(ran: &Ran) -> Vec<String> {
    match ran {
        Ran::Done { batches, .. } => batches.clone(),
        Ran::Failed(why) => panic!("the pass failed: {why}"),
    }
}

fn bytes_of(dir: &Path) -> Vec<Vec<u8>> {
    album_tags::audio_in(dir).iter().map(|f| std::fs::read(f).unwrap()).collect()
}

/// Tracks `numbers` of Dizzy Up the Girl, tagged as one release (`date`, `id`).
fn dizzy(root: &Path, numbers: &[u32], date: &str, id: &str) {
    let dir = root.join("Goo Goo Dolls/Dizzy Up the Girl");
    for n in numbers {
        let (number, title) = (n.to_string(), format!("Song {n}"));
        let mut tags = vec![
            ("ALBUM", "Dizzy Up the Girl"),
            ("ALBUMARTIST", "Goo Goo Dolls"),
            ("ARTIST", "Goo Goo Dolls"),
            ("TRACKNUMBER", number.as_str()),
            ("TITLE", title.as_str()),
            ("DATE", date),
        ];
        if !id.is_empty() {
            tags.push(("MUSICBRAINZ_ALBUMID", id));
        }
        flac(&dir.join(format!("{n:02}.flac")), &tags);
    }
}

/// An album that was split long before any of this: three pieces in one folder.
fn old_split(root: &Path) -> PathBuf {
    let dir = root.join("Pink Floyd/Wish You Were Here");
    for (n, date, id) in [("1", "2025-12-12", ""), ("2", "2025-12-12", ""), ("3", "2011-09-26", ""), ("4", "2025", "x")]
    {
        let mut tags = vec![
            ("ALBUM", "Wish You Were Here"),
            ("ALBUMARTIST", "Pink Floyd"),
            ("TRACKNUMBER", n),
            ("TITLE", n),
            ("DATE", date),
        ];
        if !id.is_empty() {
            tags.push(("MUSICBRAINZ_ALBUMID", id));
        }
        flac(&dir.join(format!("0{n}.flac")), &tags);
    }
    dir
}

#[tokio::test]
async fn only_splits_delunes_own_imports_made_join_by_themselves_and_undo_sticks() {
    let world = world(None);
    world.auto_fix(true).await;
    let root = world.library.clone();
    let old = old_split(&root);
    let untouched = bytes_of(&old);
    // The album as it was, then songs delune added later from another copy.
    dizzy(&root, &[1, 2, 3], "1998-09-22", "");
    dizzy(&root, &[4, 5], "1998", "other-release");
    let dir = root.join("Goo Goo Dolls/Dizzy Up the Girl");
    assert_eq!(album_tags::albums_in(&dir).len(), 2, "split to begin with");

    // Nothing delune imported since this started: nothing joins, not even the old split.
    assert_eq!(batches(&self_heal::join_new_splits(&world.app).await), Vec::<String>::new());
    assert_eq!(album_tags::albums_in(&dir).len(), 2);

    // A song added to the old split doesn't make it delune's to fix: it was split before.
    flac(
        &old.join("05.flac"),
        &[("ALBUM", "Wish You Were Here"), ("ALBUMARTIST", "Pink Floyd"), ("TRACKNUMBER", "5"), ("TITLE", "5")],
    );
    let untouched_with_new = bytes_of(&old);
    world.imported(&[
        "Goo Goo Dolls/Dizzy Up the Girl/04.flac",
        "Goo Goo Dolls/Dizzy Up the Girl/05.flac",
        "Pink Floyd/Wish You Were Here/05.flac",
        "../outside.flac",
    ]);
    assert!(
        !self_heal::imported_marker(&world.app).iter().any(|f| f.contains("..")),
        "nothing outside the music folder is remembered"
    );

    let ran = self_heal::join_new_splits(&world.app).await;
    let joined = batches(&ran);
    assert_eq!(joined.len(), 1, "{ran:?}");
    assert_eq!(album_tags::albums_in(&dir).len(), 1, "one album now");
    assert_eq!(album_tags::audio_in(&dir).len(), 5, "nothing moved or went");
    assert_eq!(bytes_of(&old), untouched_with_new, "the old split waits for an admin");
    assert_ne!(untouched, untouched_with_new);

    // One notice to the admin, and one change in Recent changes that undoes it.
    let inbox = world.app.notifications.inbox("alex");
    let joined_notice =
        |n: &&delune_core::api::Notification| n.detail.as_deref().is_some_and(|d| d.starts_with("Joined"));
    let joins: Vec<_> = inbox.items.iter().filter(joined_notice).collect();
    assert_eq!(joins.len(), 1, "{inbox:?}");
    assert_eq!(joins[0].kind, NotificationKind::Imported);
    assert_eq!(joins[0].title, "Dizzy Up the Girl");
    assert_eq!(joins[0].detail.as_deref(), Some("Joined 2 songs into Dizzy Up the Girl"));
    assert_eq!(joins[0].link.as_deref(), Some("/settings/library"));
    let batch = delune_library::trash::batches(&root).into_iter().find(|b| b.id == joined[0]).unwrap();
    assert_eq!(batch.label.as_deref(), Some("Joined 2 songs into Dizzy Up the Girl"));

    // Undo puts it back, twice changes nothing more, and it never joins again by itself.
    for _ in 0..2 {
        let undone = world.undo(&joined[0]).await;
        assert_eq!(undone["state"], "done", "{undone}");
        assert_eq!(album_tags::albums_in(&dir).len(), 2);
    }
    assert_eq!(batches(&self_heal::join_new_splits(&world.app).await), Vec::<String>::new());
    assert_eq!(album_tags::albums_in(&dir).len(), 2, "the undo sticks");
    assert_eq!(world.app.notifications.inbox("alex").items.iter().filter(joined_notice).count(), 1);
}

/// Deezer, as far as filling blanks needs it: Untrue by Burial, and Rounds by Four Tet.
async fn deezer() -> String {
    async fn search(Query(query): Query<Vec<(String, String)>>) -> Json<Value> {
        let q = query.iter().find(|(k, _)| k == "q").map(|(_, v)| v.clone()).unwrap_or_default();
        let album = if q.contains("Untrue") {
            // Listed under the name the files give; its record names the artist alone.
            json!({ "id": 1, "title": "Untrue", "artist": { "name": "Burial feat. Kode9" }, "nb_tracks": 2 })
        } else {
            json!({ "id": 2, "title": "Rounds", "artist": { "name": "Four Tet" }, "nb_tracks": 2 })
        };
        Json(json!({ "data": [album] }))
    }
    async fn album(axum::extract::Path(id): axum::extract::Path<u64>) -> Json<Value> {
        let (title, artist, date, songs) = if id == 1 {
            ("Untrue", "Burial", "2007-11-05", ["Archangel", "Near Dark"])
        } else {
            ("Rounds", "Four Tet", "2004-05-01", ["Not Hands", "Not Unspoken"])
        };
        let tracks: Vec<Value> = songs
            .iter()
            .enumerate()
            .map(|(i, t)| json!({ "id": i, "title": t, "track_position": i + 1, "artist": { "name": artist } }))
            .collect();
        Json(json!({
            "id": id, "title": title, "release_date": date, "artist": { "name": artist },
            "tracks": { "data": tracks },
        }))
    }
    let router = Router::new().route("/search/album", get(search)).route("/album/{id}", get(album));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

fn tags(path: &Path) -> delune_library::inspect::Tags {
    delune_library::inspect::inspect(path).unwrap().tags
}

#[tokio::test]
async fn blanks_fill_in_by_themselves_and_nothing_with_a_value_is_overwritten() {
    const GUEST: &str = "Burial feat. Kode9";
    let world = world(Some(deezer().await));
    world.auto_fix(true).await;
    let root = world.library.clone();
    // No year, one placeholder title, one real title, and an album artist naming a guest
    // (a fix by hand would replace it with Deezer's; this never touches a value).
    let untrue = root.join("Burial/Untrue");
    flac(
        &untrue.join("01.flac"),
        &[
            ("ALBUM", "Untrue"),
            ("ALBUMARTIST", GUEST),
            ("ARTIST", "Burial"),
            ("TRACKNUMBER", "1"),
            ("TITLE", "Track 1"),
        ],
    );
    flac(
        &untrue.join("02.flac"),
        &[
            ("ALBUM", "Untrue"),
            ("ALBUMARTIST", GUEST),
            ("ARTIST", "Burial"),
            ("TRACKNUMBER", "2"),
            ("TITLE", "Untitled"),
        ],
    );
    // A year and titles that Deezer disagrees with: kept as they are.
    let rounds = root.join("Four Tet/Rounds");
    for (n, title) in [("1", "Hands"), ("2", "She Moves She")] {
        flac(
            &rounds.join(format!("0{n}.flac")),
            &[("ALBUM", "Rounds"), ("ARTIST", "Four Tet"), ("TRACKNUMBER", n), ("TITLE", title), ("DATE", "2003")],
        );
    }
    let rounds_before = bytes_of(&rounds);

    // What Deezer says, as the pass will see it: the proposal, then only its blanks.
    let (_, albums) = delune_library::tagcheck::survey(&root);
    let album = albums.iter().find(|a| a.folder == "Burial/Untrue").cloned();
    let album = album.unwrap_or_else(|| panic!("not surveyed: {albums:?}"));
    let proposal = crate::tag_fixer::propose(&world.app, album).await.unwrap().expect("Deezer has it");
    let blanks = crate::tag_fixer::blanks_only(proposal.clone()).unwrap_or_else(|| panic!("{:?}", proposal.finding()));
    assert!(
        proposal.finding().changes.iter().any(|c| c.field == delune_core::api::TagField::AlbumArtist),
        "a fix by hand would"
    );
    assert_eq!(blanks.finding().changes.len(), 2, "the year and one title: {:?}", blanks.finding());

    let ran = self_heal::fill_blanks(&world.app).await;
    let filled = batches(&ran);
    assert_eq!(filled.len(), 1, "{ran:?}");
    let (one, two) = (tags(&untrue.join("01.flac")), tags(&untrue.join("02.flac")));
    assert_eq!((one.year, two.year), (Some(2007), Some(2007)), "the blank year");
    assert_eq!(one.title.as_deref(), Some("Archangel"), "the placeholder title");
    assert_eq!(two.title.as_deref(), Some("Untitled"), "a real title stays");
    assert_eq!((one.album_artist.as_deref(), two.album_artist.as_deref()), (Some(GUEST), Some(GUEST)), "kept");
    assert_eq!(bytes_of(&rounds), rounds_before, "a year and titles that are there stay");
    let batch = delune_library::trash::batches(&root).into_iter().find(|b| b.id == filled[0]).unwrap();
    assert_eq!(batch.label.as_deref(), Some(format!("Filled in Untrue by {GUEST}").as_str()));

    // Undo, twice; and it isn't filled again by itself.
    for _ in 0..2 {
        assert_eq!(world.undo(&filled[0]).await["state"], "done");
        let one = tags(&untrue.join("01.flac"));
        assert_eq!((one.year, one.title.as_deref()), (None, Some("Track 1")));
    }
    assert_eq!(batches(&self_heal::fill_blanks(&world.app).await), Vec::<String>::new());
    assert_eq!(tags(&untrue.join("01.flac")).title.as_deref(), Some("Track 1"), "the undo sticks");
}

#[tokio::test]
async fn blanks_deezer_couldnt_be_asked_about_are_asked_about_again() {
    let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let real = deezer().await;
    // The same Deezer, answering 502 until it's `up`.
    let gate = up.clone();
    let router = Router::new().fallback(move |uri: axum::http::Uri| {
        let target = gate.load(Ordering::SeqCst).then(|| format!("{real}{uri}"));
        async move { target.map(|to| axum::response::Redirect::temporary(&to)).ok_or(StatusCode::BAD_GATEWAY) }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let world = world(Some(url));
    world.auto_fix(true).await;
    for n in ["1", "2"] {
        let tags = [("ALBUM", "Rounds"), ("ALBUMARTIST", "Four Tet"), ("TRACKNUMBER", n), ("TITLE", "Untitled")];
        flac(&world.library.join(format!("Four Tet/Rounds/0{n}.flac")), &tags);
    }
    assert_eq!(batches(&self_heal::fill_blanks(&world.app).await), Vec::<String>::new());
    // The next night it's back: "couldn't ask" wasn't kept as "Deezer has nothing" for a month.
    up.store(true, Ordering::SeqCst);
    assert_eq!(batches(&self_heal::fill_blanks(&world.app).await).len(), 1);
}

// MARK: Fix on its own, off

#[tokio::test]
async fn fixing_on_its_own_is_off_by_default_and_only_an_admin_turns_it_on() {
    let world = world(None);
    let (status, body) = world.call("GET", "/api/v1/library/options").await;
    assert_eq!((status, body), (StatusCode::OK, json!({ "auto_fix": false })), "off on a new server");

    // An install from before this saved something without it: still off.
    let older = crate::store::Database::in_memory();
    older.save("library-options", &json!({}));
    let older = AppState { db: Arc::new(older), ..AppState::default() };
    assert!(!older.self_heal.options(&older).auto_fix);

    // Someone who may not change settings can't turn it on.
    let options = Some(json!({ "auto_fix": true }));
    let (status, _) = world.send(&world.member, "PUT", "/api/v1/library/options", options).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, body) = world.send(&world.member, "GET", "/api/v1/library/options", None).await;
    assert_eq!(body["auto_fix"], false, "unchanged");

    // An admin can, and it's kept.
    world.auto_fix(true).await;
    let reopened = AppState { db: world.app.db.clone(), ..AppState::default() };
    assert!(reopened.self_heal.options(&reopened).auto_fix, "saved");
    world.auto_fix(false).await;
    assert!(!world.app.self_heal.options(&world.app).auto_fix);
}

#[tokio::test]
async fn while_off_a_split_from_delunes_imports_stays_with_no_trash_batch_or_notice() {
    let world = world(None);
    let root = world.library.clone();
    dizzy(&root, &[1, 2, 3], "1998-09-22", "");
    dizzy(&root, &[4, 5], "1998", "other-release");
    let dir = root.join("Goo Goo Dolls/Dizzy Up the Girl");
    let before = bytes_of(&dir);
    world.imported(&["Goo Goo Dolls/Dizzy Up the Girl/04.flac", "Goo Goo Dolls/Dizzy Up the Girl/05.flac"]);

    assert_eq!(batches(&self_heal::join_new_splits(&world.app).await), Vec::<String>::new());
    assert_eq!(album_tags::albums_in(&dir).len(), 2, "still split");
    assert_eq!(bytes_of(&dir), before, "no file changed");
    assert!(delune_library::trash::batches(&root).is_empty(), "no trash batch");
    assert!(world.app.notifications.inbox("alex").items.is_empty(), "no notice");

    // Library health still shows it, to fix by hand.
    let found = delune_library::splits::scan(&root);
    assert_eq!(found.findings.len(), 1, "{:?}", found.findings);

    // Turned on, the same split joins.
    world.auto_fix(true).await;
    assert_eq!(batches(&self_heal::join_new_splits(&world.app).await).len(), 1);
    assert_eq!(album_tags::albums_in(&dir).len(), 1);
}

#[tokio::test]
async fn while_off_the_nightly_pass_fills_no_blanks() {
    let world = world(Some(deezer().await));
    let root = world.library.clone();
    let untrue = root.join("Burial/Untrue");
    for n in ["1", "2"] {
        flac(
            &untrue.join(format!("0{n}.flac")),
            &[("ALBUM", "Untrue"), ("ARTIST", "Burial"), ("TRACKNUMBER", n), ("TITLE", "Track 1")],
        );
    }
    let before = bytes_of(&untrue);

    assert_eq!(batches(&self_heal::fill_blanks(&world.app).await), Vec::<String>::new());
    assert_eq!(bytes_of(&untrue), before, "no file changed");
    assert!(delune_library::trash::batches(&root).is_empty(), "no trash batch");
    assert_eq!(tags(&untrue.join("01.flac")).year, None);
}

// MARK: Failed downloads

/// A sharer whose answers are scripted: whether they're online when a download fails,
/// then, each time delune waits for them, whether they came back.
#[derive(Default)]
struct Script {
    online: Mutex<VecDeque<Option<bool>>>,
    back: Mutex<VecDeque<Option<bool>>>,
    waits: AtomicU32,
}

impl Sharers for Script {
    fn online(&self, _: &str) -> BoxFuture<'static, Option<bool>> {
        let answer = self.online.lock().unwrap().pop_front().flatten();
        Box::pin(async move { answer })
    }

    fn back(&self, _: &str, _: Duration) -> BoxFuture<'static, Option<bool>> {
        self.waits.fetch_add(1, Ordering::SeqCst);
        let answer = self.back.lock().unwrap().pop_front().unwrap_or(Some(false));
        Box::pin(async move { answer })
    }
}

fn script(online: &[Option<bool>], back: &[Option<bool>]) -> Script {
    Script {
        online: Mutex::new(online.iter().copied().collect()),
        back: Mutex::new(back.iter().copied().collect()),
        waits: AtomicU32::new(0),
    }
}

/// A plain download from "peer" whose first song arrived and whose second failed.
fn failed(app: &AppState, id: &str) {
    let file = |name: &str, status: &str| {
        json!({ "path": format!("Music\\Album\\{name}"), "name": name, "size": 10, "status": status,
                "bytes": if status == "done" { 10 } else { 0 }, "place_in_queue": null,
                "error": if status == "failed" { json!("peer went offline") } else { json!(null) } })
    };
    let job: DownloadJob = serde_json::from_value(json!({
        "id": id, "username": "peer", "folder": "Music\\Album", "title": "Album", "parent": null,
        "created_at": 1, "status": "failed", "files": [file("01.flac", "done"), file("02.flac", "failed")],
        "bytes": 10, "total_bytes": 20, "review": "waiting", "requested_by": "sam",
    }))
    .unwrap();
    app.downloads.insert_checked(job, None);
}

/// Started again from the same person, exactly as Resume does: the song that arrived
/// kept, the one that failed waiting its turn with its error cleared. With one song
/// already here, `DownloadJob::refresh` calls that `Downloading`, as for Resume by hand.
fn assert_requeued(app: &AppState, id: &str) {
    let job = app.downloads.get(id).unwrap();
    assert_eq!(job.status, JobStatus::Downloading, "{job:?}");
    let files: Vec<_> = job.files.iter().map(|f| (f.name.as_str(), f.status, f.error.is_some())).collect();
    assert_eq!(files, [("01.flac", FileStatus::Done, false), ("02.flac", FileStatus::Waiting, false)]);
}

/// Resumes as delune would, counting each time.
fn resumer(count: &Arc<AtomicU32>) -> Resumer {
    let count = count.clone();
    Arc::new(move |app: &AppState, id: &str| {
        count.fetch_add(1, Ordering::SeqCst);
        app.downloads.restart(id).map(drop).ok_or("not-failed")
    })
}

#[tokio::test]
async fn a_failed_download_resumes_only_once_its_sharer_is_back() {
    let world = world(None);
    let app = &world.app;
    let count = Arc::new(AtomicU32::new(0));
    let resume = resumer(&count);

    // Online when it failed: it failed for some other reason, so it's left alone.
    failed(app, "online");
    let sharer = script(&[Some(true)], &[]);
    assert_eq!(self_heal::resume_when_back(app, "online", &sharer, &resume, true).await, "sharer-online");
    assert_eq!((count.load(Ordering::SeqCst), sharer.waits.load(Ordering::SeqCst)), (0, 0));
    assert_eq!(app.downloads.get("online").unwrap().status, JobStatus::Failed);

    // Offline, still offline at the first wait, then back: it starts again, once.
    failed(app, "offline");
    let sharer = script(&[Some(false)], &[Some(false), None, Some(true)]);
    assert_eq!(self_heal::resume_when_back(app, "offline", &sharer, &resume, true).await, "resumed");
    assert_eq!((count.load(Ordering::SeqCst), sharer.waits.load(Ordering::SeqCst)), (1, 3));
    assert_requeued(app, "offline");
    assert_eq!(app.self_heal.resume_of(app, "offline").unwrap().tries, 1);
    assert!(app.self_heal.resumed_before(app, "offline"), "failing again isn't news to its owner");

    // Stopped, removed or resumed by hand meanwhile: never started by itself.
    failed(app, "stopped");
    app.downloads.set_status("stopped", JobStatus::Cancelled);
    let sharer = script(&[Some(false)], &[Some(true)]);
    assert_eq!(self_heal::resume_when_back(app, "stopped", &sharer, &resume, true).await, "not-failed");
    assert_eq!(self_heal::resume_when_back(app, "no-such-job", &sharer, &resume, true).await, "gone");
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failed_download_resumes_by_itself_at_most_three_times_in_two_days() {
    let world = world(None);
    let app = &world.app;
    let count = Arc::new(AtomicU32::new(0));
    let resume = resumer(&count);
    failed(app, "j");
    for round in 1..=self_heal::RESUME_TRIES {
        let sharer = script(&[Some(false)], &[Some(true)]);
        assert_eq!(self_heal::resume_when_back(app, "j", &sharer, &resume, true).await, "resumed");
        assert_eq!(count.load(Ordering::SeqCst), round);
        // It fails again while they're away.
        app.downloads.set_status("j", JobStatus::Failed);
    }
    let sharer = script(&[Some(false)], &[Some(true)]);
    assert_eq!(self_heal::resume_when_back(app, "j", &sharer, &resume, true).await, "tries");
    assert_eq!(count.load(Ordering::SeqCst), self_heal::RESUME_TRIES, "three times and no more");
    assert_eq!(app.self_heal.resume_of(app, "j").unwrap().ended.as_deref(), Some("tries"));

    // First failed more than two days ago: not any more, whoever comes back.
    failed(app, "old");
    let long_ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
        - self_heal::RESUME_WINDOW
        - 60;
    self_heal::set_resume(app, "old", Resume { since: long_ago, tries: 0, ended: None });
    let sharer = script(&[Some(false)], &[Some(true)]);
    assert_eq!(self_heal::resume_when_back(app, "old", &sharer, &resume, true).await, "window");
    assert_eq!(count.load(Ordering::SeqCst), self_heal::RESUME_TRIES);
}

#[tokio::test]
async fn watching_failures_picks_up_plain_downloads_as_they_fail() {
    let world = world(None);
    let app = &world.app;
    let count = Arc::new(AtomicU32::new(0));
    let resume = resumer(&count);
    let sharers: Arc<dyn Sharers> = Arc::new(script(&[Some(false)], &[Some(true)]));
    failed(app, "j");
    app.downloads.set_status("j", JobStatus::Downloading);
    self_heal::watch_failures(app, &sharers, &resume);
    app.downloads.set_status("j", JobStatus::Failed);
    for _ in 0..400 {
        if count.load(Ordering::SeqCst) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_requeued(app, "j");
}

/// Glass Orchard as two imports: the first `first` tracks spelt right in one folder,
/// the rest one letter off in another. The rest's files, library-relative.
fn spelt_apart(root: &Path, first: u32) -> Vec<String> {
    let mut rest = Vec::new();
    for n in 1..=12 {
        let (album, folder) = if n <= first {
            ("Glass Orchard", "2003 - Glass Orchard")
        } else {
            ("Glass Orchrd", "2003 - Glass Orchrd")
        };
        let file = format!("Kite Union/{folder}/{n:02}.flac");
        let (number, title) = (n.to_string(), format!("Song {n}"));
        flac(
            &root.join(&file),
            &[
                ("ALBUM", album),
                ("ALBUMARTIST", "Kite Union"),
                ("ARTIST", "Kite Union"),
                ("TRACKNUMBER", &number),
                ("TRACKTOTAL", "12"),
                ("TITLE", &title),
                ("YEAR", "2003"),
            ],
        );
        if n > first {
            rest.push(file);
        }
    }
    rest
}

fn albums_named(root: &Path) -> std::collections::BTreeSet<String> {
    std::fs::read_dir(root.join("Kite Union"))
        .unwrap()
        .flatten()
        .flat_map(|d| album_tags::audio_in(&d.path()))
        .filter_map(|f| album_tags::read(&f).ok())
        .filter_map(|r| r.values.get(&album_tags::Field::Album)?.first().cloned())
        .collect()
}

/// Fix on its own goes by delune's record of which folder it imported first, as Split
/// albums does: with it, the rest joins the first import's name, however few tracks
/// that has; without it, nothing guesses and the album waits for an admin.
#[tokio::test]
async fn fixing_on_its_own_joins_a_misspelt_import_only_by_the_record() {
    for (first, recorded) in [(3, true), (5, true), (6, true), (5, false), (6, false)] {
        let world = world(None);
        world.auto_fix(true).await;
        let root = world.library.clone();
        let rest = spelt_apart(&root, first);
        if recorded {
            world.app.diaries.imported_into_at(["Kite Union/2003 - Glass Orchard".to_owned()], 1_000);
            world.app.diaries.imported_into_at(["Kite Union/2003 - Glass Orchrd".to_owned()], 2_000);
        }
        world.imported(&rest.iter().map(String::as_str).collect::<Vec<_>>());
        let joined = batches(&self_heal::join_new_splits(&world.app).await);
        let names = albums_named(&root);
        if recorded {
            assert_eq!((joined.len(), names), (1, ["Glass Orchard".to_owned()].into()), "{first}");
        } else {
            assert_eq!((joined.len(), names.len()), (0, 2), "{first}: joined with nothing to go by");
        }
    }
}
