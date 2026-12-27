//! Library health over HTTP: who may fix the library, whose storage each person
//! sees, and ListenBrainz links being each person's own.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{DownloadJob, LibraryStorage, ListenBrainzAccount};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;

struct World {
    app: AppState,
    member: String,
    admin: String,
    other: String,
    library: std::path::PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.library);
    }
}

impl World {
    async fn call(&self, method: &str, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value, String) {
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
        let text = String::from_utf8_lossy(&bytes).into_owned();
        (status, serde_json::from_slice(&bytes).unwrap_or_default(), text)
    }

    /// A fix answered `202` with its job: wait for the job to end and give it back.
    async fn ended(&self, token: &str, started: &Value) -> Value {
        let id = started["id"].as_str().unwrap_or_else(|| panic!("not a job: {started}"));
        for _ in 0..400 {
            let (status, job, text) = self.call("GET", &format!("/api/v1/library/jobs/{id}"), token, None).await;
            assert_eq!(status, StatusCode::OK, "{text}");
            if job["state"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("job {id} never ended")
    }

    /// The last check's answer at `uri`, once it isn't checking any more.
    async fn checked(&self, uri: &str, token: &str) -> Value {
        for _ in 0..400 {
            let (status, body, text) = self.call("GET", uri, token, None).await;
            assert_eq!(status, StatusCode::OK, "{uri}: {text}");
            if body["checking"] != true {
                return body;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("{uri} kept checking")
    }

    /// Settings > Library, once every check has finished, and the look for albums nobody plays with them.
    async fn lights(&self, token: &str) -> Value {
        for _ in 0..400 {
            let (status, body, text) = self.call("GET", "/api/v1/library/checks", token, None).await;
            assert_eq!(status, StatusCode::OK, "{text}");
            let reading = ["duplicates", "split_albums", "mixed_quality", "tags"].iter().any(|c| {
                assert!(body[c]["checking"] == true || body[c]["progress"].is_null(), "{c}: {body}");
                body[c]["checking"] == true
            });
            if !reading && self.app.library_health.finding.try_lock().is_ok() {
                return self.call("GET", "/api/v1/library/checks", token, None).await.1;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("a light never settled")
    }
}

fn imported(id: &str, by: &str, folder: &str) -> DownloadJob {
    serde_json::from_value(json!({
        "id": id, "username": "peer", "folder": "x", "title": "x", "parent": null, "created_at": 1,
        "status": "imported", "files": [], "bytes": 0, "total_bytes": 0, "review": "ready",
        "requested_by": by, "imported_to": folder, "imported_at": 2,
    }))
    .unwrap()
}

/// sam is a member, alex an admin, kim another member. Burial's album came through
/// sam, Four Tet's through alex.
fn world(endpoints: Option<crate::explore::Endpoints>) -> World {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let library = std::env::temp_dir().join(format!("delune-library-health-{}-{n}", std::process::id()));
    let root = library.as_path();
    std::fs::create_dir_all(root.join("Burial/Untrue")).unwrap();
    std::fs::write(root.join("Burial/Untrue/01 - Untitled.flac"), vec![0; 100]).unwrap();
    std::fs::create_dir_all(root.join("Four Tet/Rounds")).unwrap();
    std::fs::write(root.join("Four Tet/Rounds/01 - Hands.flac"), vec![0; 50]).unwrap();
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (member, _) = accounts.signed_in("sam", false);
    let (admin, _) = accounts.signed_in("alex", true);
    let (other, _) = accounts.signed_in("kim", false);
    let db = Arc::new(crate::store::Database::in_memory());
    let downloads = Arc::new(crate::downloads::Downloads::default());
    downloads.insert_checked(imported("j1", "sam", "Burial/Untrue"), None);
    downloads.insert_checked(imported("j2", "alex", "Four Tet/Rounds"), None);
    let explore = endpoints.map_or_else(Arc::default, |e| Arc::new(crate::explore::Explore::with(&db, e, None)));
    let app = AppState {
        accounts,
        db,
        downloads,
        explore,
        library: Arc::new(crate::review::LibrarySettings {
            library_dir: Some(root.to_path_buf()),
            ..Default::default()
        }),
        ..AppState::default()
    };
    World { app, member, admin, other, library }
}

#[tokio::test]
async fn only_people_who_may_delete_can_check_or_fix_the_library() {
    let world = world(None);
    for (method, uri, body) in [
        ("GET", "/api/v1/library/health", None),
        ("POST", "/api/v1/library/health/fix", Some(json!({ "id": "x" }))),
        ("GET", "/api/v1/library/tags", None),
        ("POST", "/api/v1/library/tags/fix", Some(json!({ "id": "x" }))),
        ("POST", "/api/v1/library/trash/1-0/restore", None),
        ("POST", "/api/v1/library/health/fix-all", Some(json!({ "confirm": true }))),
        ("POST", "/api/v1/library/tidy", Some(json!({ "confirm": true }))),
    ] {
        let (status, refused, _) = world.call(method, uri, &world.member, body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(refused["code"], "not-allowed");
    }
    let (status, tags, _) = world.call("GET", "/api/v1/library/tags", &world.admin, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tags["albums"], 2);
    // A fix only ever acts on something the last check showed.
    let (status, _, _) = world.call("POST", "/api/v1/library/tags/fix", &world.admin, Some(json!({ "id": "x" }))).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn people_see_their_own_storage_and_admins_see_everyones() {
    let world = world(None);
    let storage = |token: String| {
        let world = &world;
        async move {
            let (status, body, _) = world.call("GET", "/api/v1/library/storage", &token, None).await;
            assert_eq!(status, StatusCode::OK);
            serde_json::from_value::<LibraryStorage>(body).unwrap()
        }
    };
    let sam = storage(world.member.clone()).await;
    assert_eq!(sam.people.len(), 1);
    assert_eq!((sam.people[0].username.as_str(), sam.people[0].bytes, sam.people[0].albums), ("sam", 100, 1));
    assert!(sam.library_bytes.is_none() && sam.disk_bytes.is_none() && sam.biggest.is_empty(), "no totals");

    let kim = storage(world.other.clone()).await;
    assert_eq!((kim.people.len(), kim.people[0].username.as_str(), kim.people[0].bytes), (1, "kim", 0));

    let alex = storage(world.admin.clone()).await;
    let rows: Vec<(&str, u64)> = alex.people.iter().map(|p| (p.username.as_str(), p.bytes)).collect();
    assert_eq!(rows, [("sam", 100), ("alex", 50)]);
    assert_eq!((alex.library_bytes, alex.biggest.len()), (Some(150), 2));
}

#[tokio::test]
async fn the_biggest_albums_go_by_their_own_names_not_their_folders() {
    let world = world(None);
    let dir = world.library.join("Glass_Stations/2006 - Yellow Glass");
    let tags =
        [("ALBUM", "Yellow Glass"), ("ALBUMARTIST", "Glass/Stations"), ("TITLE", "Platform"), ("TRACKNUMBER", "1")];
    delune_library::testing::flac(&dir.join("01.flac"), &tags);
    let (_, body, _) = world.call("GET", "/api/v1/library/storage", &world.admin, None).await;
    let storage: LibraryStorage = serde_json::from_value(body).unwrap();
    let names = |folder: &str| {
        let album = storage.biggest.iter().find(|a| a.folder == folder).unwrap_or_else(|| panic!("no {folder}"));
        (album.artist.as_str(), album.album.as_str())
    };
    // The album's page goes by these: the folder's name finds nothing.
    assert_eq!(names("Glass_Stations/2006 - Yellow Glass"), ("Glass/Stations", "Yellow Glass"));
    assert_eq!(names("Burial/Untrue"), ("Burial", "Untrue"), "no tags to read: the folder's name");
}

/// Deezer, answering 502 while it's `down`, and otherwise dating every album 2006.
/// Counts how often it's asked.
async fn deezer(down: &Arc<AtomicBool>) -> (crate::explore::Endpoints, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, down) = (asked.clone(), down.clone());
    let router = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        count.fetch_add(1, SeqCst);
        let up = !down.load(SeqCst);
        async move {
            // It knows every "Untagged" by Nobody, whichever number it has.
            let asked = url::Url::parse(&format!("http://deezer{uri}")).unwrap();
            let query = asked.query_pairs().find(|(name, _)| name == "q").map(|(_, q)| q.into_owned());
            let title = query.as_deref().and_then(|q| q.split("album:\"").nth(1)).map(|t| t.trim_end_matches('"'));
            let title = title.filter(|t| t.starts_with("Untagged")).unwrap_or("Untagged");
            let mut album =
                json!({ "id": 1, "title": title, "artist": { "name": "Nobody" }, "release_date": "2006-03-01" });
            if title.ends_with("cover 0") {
                album["cover_xl"] = json!("https://cdn-images.dzcdn.net/images/cover/x/1000x1000.png");
            }
            let answer = if uri.path().starts_with("/search") { json!({ "data": [album] }) } else { album };
            up.then_some(axum::Json(answer)).ok_or(StatusCode::BAD_GATEWAY)
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let endpoints = crate::explore::Endpoints {
        deezer: url.clone(),
        listenbrainz: url.clone(),
        listenbrainz_labs: url.clone(),
        musicbrainz: url,
    };
    (endpoints, asked)
}

#[tokio::test]
async fn tags_say_deezer_couldnt_be_reached_instead_of_nothing_to_fix() {
    let (endpoints, asked) = deezer(&Arc::new(AtomicBool::new(true))).await;
    let world = world(Some(endpoints));
    for n in 0..8 {
        untagged(&world, n);
    }
    let tags = world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(tags["error"], "Couldn't reach Deezer.", "{tags}");
    // What tells every app, older ones too, to show that with Try again.
    assert_eq!(tags["checked_at"], Value::Null, "nothing was checked");
    assert_eq!(tags["unmatched"], 0, "not asked isn't not found");
    let after = asked.load(SeqCst);
    assert!(after <= 8, "it gives up after two albums, not all eight: asked {after} times");
    // Looking at the page again doesn't ask Deezer all over again.
    world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(asked.load(SeqCst), after);
}

#[tokio::test]
async fn a_tags_check_deezer_drops_out_of_keeps_what_the_last_one_found() {
    let down = Arc::new(AtomicBool::new(false));
    let (endpoints, _) = deezer(&down).await;
    let world = world(Some(endpoints));
    untagged(&world, 0);
    let first = world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(first["findings"].as_array().map(Vec::len), Some(1), "{first}");
    assert_eq!(first["error"], Value::Null);

    down.store(true, SeqCst);
    undated(&world, "Nobody", "Untagged since", 1);
    world.call("POST", "/api/v1/library/tags/check", &world.admin, None).await;
    let second = world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(second["error"], "Couldn't reach Deezer.");
    assert_eq!(second["findings"], first["findings"]);
    assert!(second["checked_at"].is_u64(), "they still show, with why they're old: {second}");
}

/// An album with no year.
fn untagged(world: &World, n: u32) {
    let tags = [("ALBUM", "Untagged"), ("ALBUMARTIST", "Nobody"), ("TITLE", "Platform"), ("TRACKNUMBER", "1")];
    delune_library::testing::flac(&world.library.join(format!("Nobody/Untagged {n}/01.flac")), &tags);
}

/// A stand-in for ListenBrainz that knows one token.
async fn listenbrainz() -> String {
    const TOKEN: &str = "11111111-2222-3333-4444-555555555555";
    let router = axum::Router::new().route(
        "/1/validate-token",
        get(|headers: axum::http::HeaderMap| async move {
            let given = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
            if given == format!("Token {TOKEN}") {
                (StatusCode::OK, axum::Json(json!({ "valid": true, "user_name": "sam_listens" })))
            } else {
                (StatusCode::UNAUTHORIZED, axum::Json(json!({ "valid": false })))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

#[tokio::test]
async fn listenbrainz_links_are_each_persons_own_and_keep_no_token() {
    let url = listenbrainz().await;
    let endpoints = crate::explore::Endpoints {
        deezer: url.clone(),
        listenbrainz: url.clone(),
        listenbrainz_labs: url.clone(),
        musicbrainz: url,
    };
    let world = world(Some(endpoints));
    let account = |token: String| {
        let world = &world;
        async move {
            let (_, body, _) = world.call("GET", "/api/v1/session/listenbrainz", &token, None).await;
            serde_json::from_value::<ListenBrainzAccount>(body).unwrap().username
        }
    };

    let wrong = "99999999-2222-3333-4444-555555555555";
    let (status, _, text) =
        world.call("PUT", "/api/v1/session/listenbrainz", &world.member, Some(json!({ "token": wrong }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!text.contains(wrong), "the token isn't echoed");
    let (status, _, _) = world
        .call("PUT", "/api/v1/session/listenbrainz", &world.member, Some(json!({ "token": "x\r\nHost: evil" })))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "nothing that isn't a token is sent on");

    let token = "11111111-2222-3333-4444-555555555555";
    let (status, linked, _) =
        world.call("PUT", "/api/v1/session/listenbrainz", &world.member, Some(json!({ "token": token }))).await;
    assert_eq!((status, linked["username"].as_str()), (StatusCode::OK, Some("sam_listens")));
    assert_eq!(account(world.member.clone()).await.as_deref(), Some("sam_listens"));
    assert_eq!(account(world.other.clone()).await, None, "kim doesn't see sam's link");
    assert_eq!(account(world.admin.clone()).await, None, "nor does an admin");
    let stored: Value = world.app.db.load("listenbrainz").unwrap();
    assert!(!stored.to_string().contains(token), "only the account name is kept");

    // Unlinking is for yourself only: kim's unlink leaves sam's alone.
    world.call("DELETE", "/api/v1/session/listenbrainz", &world.other, None).await;
    assert_eq!(account(world.member.clone()).await.as_deref(), Some("sam_listens"));
    world.call("DELETE", "/api/v1/session/listenbrainz", &world.member, None).await;
    assert_eq!(account(world.member.clone()).await, None);
}

/// Wish You Were Here 50 as Navidrome showed it: one track from the 2011 remaster and
/// one with a stray MusicBrainz id, in the 2025 release's folder.
fn split_album(root: &std::path::Path) -> std::path::PathBuf {
    let dir = root.join("Pink Floyd/Wish You Were Here 50 [Explicit]");
    for (n, date, id) in
        [("1", "2025-12-12", ""), ("2", "2025-12-12", ""), ("3", "2011-09-26", ""), ("4", "2025-12-12", "x")]
    {
        let mut tags = vec![
            ("ALBUM", "Wish You Were Here 50 [Explicit]"),
            ("ALBUMARTIST", "Pink Floyd"),
            ("TRACKNUMBER", n),
            ("TITLE", n),
            ("DATE", date),
            ("YEAR", &date[..4]),
        ];
        if !id.is_empty() {
            tags.push(("MUSICBRAINZ_ALBUMID", id));
        }
        delune_library::testing::flac(&dir.join(format!("0{n}.flac")), &tags);
    }
    dir
}

fn bytes_of(dir: &std::path::Path) -> Vec<Vec<u8>> {
    delune_library::album_tags::audio_in(dir).iter().map(|f| std::fs::read(f).unwrap()).collect()
}

#[tokio::test]
async fn split_albums_are_found_and_only_an_admin_who_confirms_can_fix_one() {
    let world = world(None);
    let dir = split_album(&world.library);
    let before = bytes_of(&dir);

    let (status, refused, _) = world.call("GET", "/api/v1/library/splits", &world.member, None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));

    let (status, splits, _) = world.call("GET", "/api/v1/library/splits", &world.admin, None).await;
    assert_eq!(status, StatusCode::OK, "{splits}");
    assert_eq!(splits["checking"], false);
    assert!(splits["checked_at"].is_u64());
    let findings = splits["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{splits}");
    let found = &findings[0];
    assert_eq!(found["album"], "Wish You Were Here 50 [Explicit]");
    assert_eq!(found["pieces"], 3);
    assert_eq!(found["differs"], json!(["date", "year", "release-id"]));
    assert_eq!(found["changes"].as_array().unwrap().len(), 2, "the dry run lists only the tracks that change");
    assert_eq!(bytes_of(&dir), before, "checking writes nothing");
    let id = found["id"].as_str().unwrap().to_owned();

    // Nobody but an admin can rewrite the library's tags: not a member, and not a
    // manager who may tidy the library and sees the dry run.
    let manager = delune_core::api::Role::Manager.permissions().unwrap();
    assert!(manager.delete);
    world.app.accounts.set_person_permissions("kim", manager);
    let (status, _, _) = world.call("GET", "/api/v1/library/splits", &world.other, None).await;
    assert_eq!(status, StatusCode::OK);
    for who in [&world.member, &world.other] {
        let (status, refused, _) =
            world.call("POST", "/api/v1/library/splits/fix", who, Some(json!({ "id": id, "confirm": true }))).await;
        assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));
    }
    // An admin has to confirm.
    for body in [json!({ "id": id }), json!({ "id": id, "confirm": false })] {
        let (status, refused, _) = world.call("POST", "/api/v1/library/splits/fix", &world.admin, Some(body)).await;
        assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("confirm")));
    }
    assert_eq!(bytes_of(&dir), before, "a refused fix writes nothing");

    let (status, started, _) = world
        .call("POST", "/api/v1/library/splits/fix", &world.admin, Some(json!({ "id": id, "confirm": true })))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!((started["state"].as_str(), started["items"].clone()), (Some("running"), json!([id])));
    let fixed = world.ended(&world.admin, &started).await;
    assert_eq!((fixed["state"].as_str(), fixed["fixed"].as_u64()), (Some("done"), Some(1)), "{fixed}");
    let backup = format!(".delune-trash/{}/{}", fixed["batch"].as_str().unwrap(), delune_library::album_tags::BACKUP);
    assert!(world.library.join(backup).is_file(), "the old tags were saved first");
    assert_eq!(delune_library::album_tags::albums_in(&dir).len(), 1);
    assert_eq!(delune_library::album_tags::audio_in(&dir).len(), 4, "nothing moved or went");

    // The same fix again is refused: it left the check once done.
    let (status, _, _) = world
        .call("POST", "/api/v1/library/splits/fix", &world.admin, Some(json!({ "id": id, "confirm": true })))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Recent changes puts the old tags back, and doing it twice changes nothing more.
    let batch = fixed["batch"].as_str().unwrap();
    for _ in 0..2 {
        let (status, started, _) =
            world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.admin, None).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let undone = world.ended(&world.admin, &started).await;
        assert_eq!((undone["state"].as_str(), undone["left"].clone()), (Some("done"), json!([])), "{undone}");
        assert_eq!(delune_library::album_tags::albums_in(&dir).len(), 3);
    }
}

/// Where the iPhone app's tests read what the server sends.
pub(crate) fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ios/DeluneTests/Fixtures")
}

/// Where `live` and `saved` differ in shape: a key added or gone, or a value of
/// another kind. Nulls and empty lists stand for anything.
pub(crate) fn shape_differences(live: &Value, saved: &Value, at: &str, out: &mut Vec<String>) {
    match (live, saved) {
        (Value::Null, _)
        | (_, Value::Null)
        | (Value::Bool(_), Value::Bool(_))
        | (Value::String(_), Value::String(_)) => {}
        (Value::Array(a), Value::Array(b)) => {
            for x in a {
                for y in b {
                    shape_differences(x, y, &format!("{at}[]"), out);
                }
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().filter(|k| !b.contains_key(*k)) {
                out.push(format!("{at}.{key} is new"));
            }
            for key in b.keys().filter(|k| !a.contains_key(*k)) {
                out.push(format!("{at}.{key} is gone"));
            }
            for (key, x) in a {
                if let Some(y) = b.get(key) {
                    shape_differences(x, y, &format!("{at}.{key}"), out);
                }
            }
        }
        (Value::Number(x), Value::Number(y)) if x.is_f64() == y.is_f64() => {}
        _ => out.push(format!("{at} was {saved}, now {live}")),
    }
}

/// The library screens' answers, as the iPhone decodes them: a change in what the
/// server sends fails here until the fixtures (and the app's tests on them) are
/// updated. `DELUNE_WRITE_FIXTURES=1` writes them afresh.
#[tokio::test]
async fn the_library_screens_answers_match_the_iphone_fixtures() {
    let world = world(None);
    let root = world.library.clone();
    split_album(&root);
    // And one spelt two ways with nothing to tell which: its Fix asks which name.
    spelt_apart(&root, 5);
    for name in ["01 - Everything.flac", "02 - Kid A.flac"] {
        for folder in ["Radiohead/Kid A (2000)", "Radiohead/Kid A"] {
            let title = name.trim_end_matches(".flac").split(" - ").nth(1).unwrap();
            delune_library::testing::flac(
                &root.join(folder).join(name),
                &[("ALBUM", "Kid A"), ("ALBUMARTIST", "Radiohead"), ("TITLE", title), ("DATE", "2000")],
            );
        }
    }

    let mut answers = Vec::new();
    for (file, uri) in [
        ("library-health.json", "/api/v1/library/health"),
        ("library-tags.json", "/api/v1/library/tags"),
        ("library-splits.json", "/api/v1/library/splits"),
        ("library-storage.json", "/api/v1/library/storage"),
    ] {
        // A check still running answers with what it has; wait for the finished one.
        let mut tries = 0;
        let body = loop {
            let (status, body, text) = world.call("GET", uri, &world.admin, None).await;
            assert_eq!(status, StatusCode::OK, "{uri}: {text}");
            tries += 1;
            if body["checking"] != true || tries > 100 {
                break body;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        };
        answers.push((file, body));
    }
    answers.push(("library-checks.json", world.lights(&world.admin).await));
    let health = &answers[0].1;
    assert!(
        health["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "duplicate-album" && !f["copies"].as_array().unwrap().is_empty()),
        "{health}"
    );
    assert!(!answers[2].1["findings"].as_array().unwrap().is_empty(), "a split album to show");
    let spelt = answers[2].1["findings"].as_array().unwrap().iter().filter(|f| f["spellings"] != json!([])).count();
    assert_eq!(spelt, 1, "one spelt two ways to show");

    let dir = fixtures();
    for (file, body) in &answers {
        let path = dir.join(file);
        if std::env::var_os("DELUNE_WRITE_FIXTURES").is_some() {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, serde_json::to_string_pretty(body).unwrap() + "\n").unwrap();
            continue;
        }
        let saved = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}; the server sends {body:#}"));
        let saved: Value = serde_json::from_str(&saved).unwrap();
        let mut differences = Vec::new();
        shape_differences(body, &saved, "", &mut differences);
        assert!(
            differences.is_empty(),
            "{file} no longer matches what the iPhone is tested on ({differences:?}): run with \
             DELUNE_WRITE_FIXTURES=1, then check the app's FixtureTests still read it. Now: {body:#}"
        );
    }
}

/// A library far bigger than a phone waits for: the first answer comes at once with how
/// far the check has got, and the finished one follows. Every screen's loading ends.
#[tokio::test]
async fn a_big_library_answers_at_once_with_progress_and_then_its_findings() {
    let world = world(None);
    let root = world.library.clone();
    for n in 0..400 {
        let dir = root.join(format!("Artist {n}/Album {n}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 - Song.flac"), vec![0; 10]).unwrap();
        std::fs::write(dir.join("01 - Song.mp3"), vec![0; 10]).unwrap();
    }
    // Tags is left out: its check looks albums up online.
    for uri in ["/api/v1/library/health", "/api/v1/library/splits"] {
        let started = std::time::Instant::now();
        let body = loop {
            let (status, body, text) = world.call("GET", uri, &world.admin, None).await;
            assert_eq!(status, StatusCode::OK, "{uri}: {text}");
            assert!(started.elapsed() < crate::background::FIRST_WAIT * 4, "{uri} took {:?}", started.elapsed());
            assert!(body["error"].is_null(), "{uri}: {body}");
            if body["checking"] != true {
                break body;
            }
            assert!(body["progress"]["total"].as_u64().is_some(), "a running check says how far: {body}");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        };
        assert!(body["checked_at"].as_u64().is_some(), "{uri}: {body}");
        assert!(body["progress"].is_null(), "a finished check has no progress: {body}");
    }
    let (_, health, _) = world.call("GET", "/api/v1/library/health", &world.admin, None).await;
    let doubles = health["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "duplicate-tracks").count();
    assert_eq!(doubles, 400, "every album with a song twice is found");
}

/// A music folder that can't be read ends the check with why, not endless loading.
#[tokio::test]
async fn a_check_of_a_folder_that_cant_be_read_says_so() {
    let world = world(None);
    std::fs::remove_dir_all(&world.library).unwrap();
    for uri in ["/api/v1/library/health", "/api/v1/library/tags", "/api/v1/library/splits"] {
        let (status, body, text) = world.call("GET", uri, &world.admin, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {text}");
        assert_eq!(body["checking"], false, "{uri}: {body}");
        assert_eq!(body["error"], "Can't read the music folder.", "{uri}: {body}");
        assert!(body["checked_at"].is_null(), "{uri}: {body}");
    }
}

#[tokio::test]
async fn an_album_at_two_qualities_is_listed_and_a_fix_refuses_it() {
    let world = world(None);
    let dir = world.library.join("Burial/Untrue");
    std::fs::remove_file(dir.join("01 - Untitled.flac")).unwrap();
    let tags = [("ALBUM", "Untrue"), ("ALBUMARTIST", "Burial")];
    delune_library::testing::flac_at(&dir.join("01 - Untitled.flac"), &tags, 16, 44_100);
    delune_library::testing::flac_at(&dir.join("02 - Archangel.flac"), &tags, 24, 96_000);
    let before = bytes_of(&dir);

    // The first answer may come while the check runs; wait for the finished one.
    let health = loop {
        let (status, health, _) = world.call("GET", "/api/v1/library/health", &world.admin, None).await;
        assert_eq!(status, StatusCode::OK, "{health}");
        assert!(health["error"].is_null(), "{health}");
        if health["checking"] != true {
            break health;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    let findings = health["findings"].as_array().unwrap();
    let mixed: Vec<&Value> = findings.iter().filter(|f| f["kind"] == "mixed-quality").collect();
    assert_eq!(mixed.len(), 1, "{health}");
    assert_eq!(mixed[0]["folders"], json!(["Burial/Untrue"]));
    let labels: Vec<&str> =
        mixed[0]["copies"].as_array().unwrap().iter().filter_map(|c| c["quality_label"].as_str()).collect();
    assert_eq!(labels, ["FLAC 24/96", "FLAC 16/44.1"]);

    let id = mixed[0]["id"].clone();
    let (status, refused, _) =
        world.call("POST", "/api/v1/library/health/fix", &world.admin, Some(json!({ "id": id }))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::CONFLICT, Some("flag-only")));
    assert_eq!(bytes_of(&dir), before, "only flagged, never changed");
}

/// Two albums with a track in twice, and one album in two folders.
fn untidy(root: &std::path::Path) {
    for (folder, title) in [("Air/Moon Safari", "La Femme d'Argent"), ("Daft Punk/Discovery", "One More Time")] {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("01 - {title}.flac")), vec![1; 40]).unwrap();
        std::fs::write(dir.join(format!("01 - {title}.mp3")), vec![2; 10]).unwrap();
    }
    for (folder, name, title) in [
        ("Phoebe Bridgers/Punisher", "01 - Garden Song.flac", "Garden Song"),
        ("Phoebe  Bridgers/Punisher", "02 - Kyoto.flac", "Kyoto"),
    ] {
        let tags = [("ALBUM", "Punisher"), ("ALBUMARTIST", "Phoebe Bridgers"), ("TITLE", title), ("DATE", "2020")];
        delune_library::testing::flac(&root.join(folder).join(name), &tags);
    }
}

#[tokio::test]
async fn a_fix_answers_at_once_with_a_job_only_its_owner_can_read() {
    let world = world(None);
    untidy(&world.library);
    let manager = delune_core::api::Role::Manager.permissions().unwrap();
    world.app.accounts.set_person_permissions("kim", manager);
    let health = world.checked("/api/v1/library/health", &world.admin).await;
    let double = health["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "duplicate-tracks").unwrap();

    let (status, started, _) =
        world.call("POST", "/api/v1/library/health/fix", &world.admin, Some(json!({ "id": double["id"] }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["kind"], "health-fix");
    let id = started["id"].as_str().unwrap();
    // Kim may tidy the library too, but it's not her job: it looks like none.
    let (status, _, _) = world.call("GET", &format!("/api/v1/library/jobs/{id}"), &world.other, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, kims, _) = world.call("GET", "/api/v1/library/jobs", &world.other, None).await;
    assert_eq!(kims["jobs"], json!([]));
    // Sam may not tidy at all.
    let (status, _, _) = world.call("GET", &format!("/api/v1/library/jobs/{id}"), &world.member, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let done = world.ended(&world.admin, &started).await;
    assert_eq!((done["state"].as_str(), done["fixed"].as_u64()), (Some("done"), Some(1)), "{done}");
    let batch = done["batch"].as_str().unwrap().to_owned();
    let (_, mine, _) = world.call("GET", "/api/v1/library/jobs", &world.admin, None).await;
    assert_eq!(mine["jobs"][0]["id"], id);

    // Kim started this one; she loses the permission and can't read or undo it any more.
    let left = world.checked("/api/v1/library/health", &world.other).await;
    let other = left["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "duplicate-tracks").unwrap();
    let (status, hers, _) =
        world.call("POST", "/api/v1/library/health/fix", &world.other, Some(json!({ "id": other["id"] }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{hers}");
    let hers = world.ended(&world.other, &hers).await;
    world.app.accounts.set_person_permissions("kim", delune_core::api::Permissions::MEMBER);
    let (status, refused, _) =
        world.call("GET", &format!("/api/v1/library/jobs/{}", hers["id"].as_str().unwrap()), &world.other, None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));
    let (status, _, _) = world
        .call("POST", &format!("/api/v1/library/trash/{}/restore", hers["batch"].as_str().unwrap()), &world.other, None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "undo needs what the fix needed");
    let (status, _, _) =
        world.call("POST", "/api/v1/library/health/fix-all", &world.other, Some(json!({ "confirm": true }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Undo, twice: the second changes nothing.
    for _ in 0..2 {
        let (status, undo, _) =
            world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.admin, None).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(world.ended(&world.admin, &undo).await["state"], "done");
        assert!(world.library.join("Air/Moon Safari/01 - La Femme d'Argent.mp3").exists());
    }
}

#[tokio::test]
async fn tidy_all_is_one_confirmed_job_with_one_batch() {
    let world = world(None);
    untidy(&world.library);
    let health = world.checked("/api/v1/library/health", &world.admin).await;
    let kinds: Vec<&str> = health["findings"].as_array().unwrap().iter().filter_map(|f| f["kind"].as_str()).collect();
    assert_eq!(kinds.iter().filter(|k| **k == "duplicate-tracks").count(), 2, "{health}");
    assert!(kinds.contains(&"split-album"), "{health}");

    // A folder split shows in Split albums, with the albums whose tags disagree.
    let splits = world.checked("/api/v1/library/splits", &world.admin).await;
    let folder = splits["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "folders").cloned();
    let folder = folder.unwrap_or_else(|| panic!("{splits}"));
    assert_eq!(folder["album"], "Punisher");

    let (status, refused, _) = world.call("POST", "/api/v1/library/tidy", &world.admin, Some(json!({}))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("confirm")), "one confirm covers it");
    let (status, started, _) =
        world.call("POST", "/api/v1/library/tidy", &world.admin, Some(json!({ "confirm": true }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["items"].as_array().unwrap().len(), 3);
    let done = world.ended(&world.admin, &started).await;
    assert_eq!((done["state"].as_str(), done["fixed"].as_u64()), (Some("done"), Some(3)), "{done}");
    let batch = done["batch"].as_str().unwrap().to_owned();
    let health = world.checked("/api/v1/library/health", &world.admin).await;
    let batches: Vec<&str> = health["trash"].as_array().unwrap().iter().filter_map(|b| b["id"].as_str()).collect();
    assert_eq!(batches, [batch.as_str()], "one batch for the whole job");
    assert_eq!(health["trash"][0]["label"], "Tidied 3 albums");
    assert!(!world.library.join("Air/Moon Safari/01 - La Femme d'Argent.mp3").exists());

    // One undo puts it all back.
    let (_, undo, _) = world.call("POST", &format!("/api/v1/library/trash/{batch}/restore"), &world.admin, None).await;
    assert_eq!(world.ended(&world.admin, &undo).await["state"], "done");
    assert!(world.library.join("Air/Moon Safari/01 - La Femme d'Argent.mp3").exists());
    assert!(world.library.join("Phoebe  Bridgers/Punisher/02 - Kyoto.flac").exists());
}

#[tokio::test]
async fn a_finding_that_changed_fails_its_job_and_a_check_of_just_that_album_drops_it() {
    let world = world(None);
    split_album(&world.library);
    let splits = world.checked("/api/v1/library/splits", &world.admin).await;
    let id = splits["findings"][0]["id"].as_str().unwrap().to_owned();
    // Someone retags a track after the check.
    let dir = world.library.join("Pink Floyd/Wish You Were Here 50 [Explicit]");
    let track = dir.join("03.flac");
    let mut bytes = std::fs::read(&track).unwrap();
    bytes.extend_from_slice(&[0; 8]);
    std::fs::write(&track, bytes).unwrap();
    let (status, started, _) = world
        .call("POST", "/api/v1/library/splits/fix", &world.admin, Some(json!({ "id": id, "confirm": true })))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let failed = world.ended(&world.admin, &started).await;
    assert_eq!((failed["state"].as_str(), failed["code"].as_str()), (Some("failed"), Some("changed")), "{failed}");

    // Checking just that album again: it's still split, under a new id.
    let (status, again, _) =
        world.call("POST", &format!("/api/v1/library/splits/check?id={id}"), &world.admin, None).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    let found = again["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_ne!(found[0]["id"], id);
    // Fixed meanwhile (all four tracks agree now): it leaves the list.
    for n in 1..=4 {
        delune_library::testing::flac(
            &dir.join(format!("0{n}.flac")),
            &[("ALBUM", "Wish You Were Here 50 [Explicit]"), ("ALBUMARTIST", "Pink Floyd"), ("DATE", "2025")],
        );
    }
    let new_id = found[0]["id"].as_str().unwrap();
    let (_, after, _) =
        world.call("POST", &format!("/api/v1/library/splits/check?id={new_id}"), &world.admin, None).await;
    assert_eq!(after["findings"], json!([]), "{after}");
}

#[tokio::test]
async fn split_albums_fix_all_needs_an_admin_and_a_confirm() {
    let world = world(None);
    split_album(&world.library);
    let manager = delune_core::api::Role::Manager.permissions().unwrap();
    world.app.accounts.set_person_permissions("kim", manager);
    let _ = world.checked("/api/v1/library/splits", &world.admin).await;
    let (status, _, _) =
        world.call("POST", "/api/v1/library/splits/fix-all", &world.other, Some(json!({ "confirm": true }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = world.call("POST", "/api/v1/library/splits/fix-all", &world.admin, Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, started, _) =
        world.call("POST", "/api/v1/library/splits/fix-all", &world.admin, Some(json!({ "confirm": true }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let done = world.ended(&world.admin, &started).await;
    assert_eq!((done["state"].as_str(), done["fixed"].as_u64()), (Some("done"), Some(1)), "{done}");
    let dir = world.library.join("Pink Floyd/Wish You Were Here 50 [Explicit]");
    assert_eq!(delune_library::album_tags::albums_in(&dir).len(), 1);
}

/// While the first check runs, what it has found so far is in the answer.
#[tokio::test]
async fn a_first_check_lists_albums_held_twice_while_it_reads_the_rest() {
    let world = world(None);
    let root = world.library.clone();
    for name in ["01 - Everything.flac", "02 - Kid A.flac"] {
        for folder in ["Radiohead/Kid A (2000)", "Radiohead/Kid A"] {
            let title = name.trim_end_matches(".flac").split(" - ").nth(1).unwrap();
            delune_library::testing::flac(
                &root.join(folder).join(name),
                &[("ALBUM", "Kid A"), ("ALBUMARTIST", "Radiohead"), ("TITLE", title), ("DATE", "2000")],
            );
        }
    }
    for n in 0..600 {
        let dir = root.join(format!("Artist {n}/Album {n}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 - Song.flac"), vec![0; 10]).unwrap();
    }
    let mut saw_partial = false;
    loop {
        let (_, body, _) = world.call("GET", "/api/v1/library/health", &world.admin, None).await;
        if body["checking"] != true {
            assert_eq!(body["partial"], json!([]), "a finished check has nothing partial");
            break;
        }
        if body["checked_at"].is_null() && !body["partial"].as_array().unwrap().is_empty() {
            assert_eq!(body["partial"][0]["kind"], "duplicate-album", "{body}");
            saw_partial = true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    // A fast machine may finish before the first answer; then there's nothing to see.
    let health = world.checked("/api/v1/library/health", &world.admin).await;
    assert!(health["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "duplicate-album"));
    let _ = saw_partial;
}

/// How many each check found, in the order Settings shows them.
fn found(lights: &Value) -> Vec<u64> {
    ["duplicates", "split_albums", "mixed_quality", "tags"]
        .iter()
        .map(|c| lights[c]["found"].as_u64().unwrap_or_else(|| panic!("{c}: {lights}")))
        .collect()
}

#[tokio::test]
async fn the_lights_say_what_each_checks_own_page_lists() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    std::fs::remove_dir_all(world.library.join("Four Tet")).unwrap();
    untidy(&world.library);
    split_album(&world.library);
    untagged(&world, 0);
    let tags = [("ALBUM", "Untrue"), ("ALBUMARTIST", "Burial"), ("DATE", "2007")];
    let untrue = world.library.join("Burial/Untrue");
    delune_library::testing::flac_at(&untrue.join("01 - Untitled.flac"), &tags, 16, 44_100);
    delune_library::testing::flac_at(&untrue.join("02 - Archangel.flac"), &tags, 24, 96_000);

    // Nothing was asked of the server before: looking is what starts the checks, and nothing is a tick meanwhile.
    let (status, first, text) = world.call("GET", "/api/v1/library/checks", &world.admin, None).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!((&first["tags"]["checking"], &first["tags"]["checked_at"]), (&json!(true), &Value::Null), "{first}");

    let lights = world.lights(&world.admin).await;
    let health = world.checked("/api/v1/library/health", &world.admin).await;
    let of = |kinds: &[&str]| {
        health["findings"].as_array().unwrap().iter().filter(|f| kinds.contains(&f["kind"].as_str().unwrap())).count()
            as u64
    };
    let listed = |body: Value| body["findings"].as_array().unwrap().len() as u64;
    assert_eq!(
        found(&lights),
        [
            of(&["duplicate-album", "duplicate-tracks"]),
            listed(world.checked("/api/v1/library/splits", &world.admin).await),
            of(&["mixed-quality"]),
            listed(world.checked("/api/v1/library/tags", &world.admin).await),
        ],
        "{lights}"
    );
    assert_eq!(found(&lights)[..3], [2, 2, 1], "{lights}");
    assert!(lights["duplicates"]["checked_at"].is_u64() && lights["duplicates"]["error"].is_null());
    assert_eq!(lights["albums"], health["albums"]);
    assert!(lights["library_bytes"].is_u64(), "measured without opening Storage: {lights}");

    // Ignoring one on its page turns its light down.
    let key = &health["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "duplicate-tracks").unwrap()["key"];
    world.call("POST", "/api/v1/library/health/ignore", &world.admin, Some(json!({ "key": key }))).await;
    let after = world.lights(&world.admin).await;
    assert_eq!((found(&after)[0], &after["ignored"]), (1, &json!(1)), "{after}");

    // Someone who may not tidy hears nothing about it.
    let (status, theirs, _) = world.call("GET", "/api/v1/library/checks", &world.member, None).await;
    assert_eq!(status, StatusCode::OK);
    for hidden in ["duplicates", "split_albums", "mixed_quality", "tags", "albums", "upgrades", "library_bytes"] {
        assert_eq!(theirs[hidden], Value::Null, "{hidden}: {theirs}");
    }
    assert_eq!((&theirs["fixable"], &theirs["changes"]), (&json!([]), &json!([])));
    let (status, _, _) = world.call("POST", "/api/v1/library/checks/run", &world.member, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn fix_all_fixes_what_it_says_around_one_that_fails_and_goes_back_with_one_undo() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    std::fs::remove_dir_all(world.library.join("Four Tet")).unwrap();
    untidy(&world.library);
    let split = split_album(&world.library);
    untagged(&world, 0);
    let before = world.lights(&world.admin).await;
    let ids = before["fixable"].as_array().unwrap().clone();
    // Two held twice, a folder split, a tag split and an album with no year. The page can count more: the same album
    // twice in the lists, or ones Deezer dates.
    assert!(ids.len() >= 5, "{before}");
    // Tidying puts the folder's cover in its tracks.
    let cover = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR a cover of its own";
    for half in ["Phoebe  Bridgers/Punisher", "Phoebe Bridgers/Punisher"] {
        std::fs::write(world.library.join(half).join("cover.png"), cover).unwrap();
    }
    let holding = || {
        let songs = ["Phoebe  Bridgers/Punisher/02 - Kyoto.flac", "Phoebe Bridgers/Punisher/02 - Kyoto.flac"]
            .into_iter()
            .chain([
                "Phoebe  Bridgers/Punisher/01 - Garden Song.flac",
                "Phoebe Bridgers/Punisher/01 - Garden Song.flac",
            ]);
        let bytes = songs.filter_map(|song| std::fs::read(world.library.join(song)).ok());
        bytes.filter(|b| b.windows(cover.len()).any(|w| w == cover)).count()
    };
    let read = |name: &str| std::fs::read(world.library.join(name)).unwrap();
    let year = read("Nobody/Untagged 0/01.flac");

    // Someone who may tidy and isn't an admin isn't offered the one that rewrites a whole album's tags.
    world.app.accounts.set_person_permissions("kim", delune_core::api::Role::Manager.permissions().unwrap());
    let hers = world.lights(&world.other).await;
    assert_eq!(hers["fixable"].as_array().unwrap().len(), ids.len() - 1, "{hers}");

    let (status, _, _) = world.call("POST", "/api/v1/library/fix-all", &world.admin, Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not without a yes");
    let (status, _, _) =
        world.call("POST", "/api/v1/library/fix-all", &world.member, Some(json!({ "confirm": true }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // One album changes after the check, so its fix isn't what was shown any more.
    let track = split.join("03.flac");
    let mut bytes = std::fs::read(&track).unwrap();
    bytes.extend_from_slice(&[0; 8]);
    std::fs::write(&track, &bytes).unwrap();
    let request = json!({ "ids": ids, "confirm": true });
    let (status, started, text) = world.call("POST", "/api/v1/library/fix-all", &world.admin, Some(request)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{text}");
    assert_eq!((&started["kind"], started["items"].as_array().unwrap().len()), (&json!("fix-all"), ids.len()));
    // What's being fixed isn't offered again.
    let (_, meanwhile, _) = world.call("GET", "/api/v1/library/checks", &world.admin, None).await;
    assert!(meanwhile["fixable"].as_array().unwrap().len() <= 1, "{meanwhile}");
    let done = world.ended(&world.admin, &started).await;
    let fixed = ids.len() - 1;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!((&done["fixed"], &done["skipped"]), (&json!(fixed), &json!(1)), "{done}");
    assert_eq!(std::fs::read(&track).unwrap(), bytes, "the one that changed is left alone");
    assert!(!world.library.join("Air/Moon Safari/01 - La Femme d'Argent.mp3").exists());
    let halves = ["Phoebe  Bridgers/Punisher", "Phoebe Bridgers/Punisher"].map(|f| world.library.join(f).exists());
    assert_eq!(halves.iter().filter(|here| **here).count(), 1, "one album, in one folder");
    assert_ne!(read("Nobody/Untagged 0/01.flac"), year, "it has its year now");
    assert_eq!(holding(), 2, "both songs carry the cover");

    let after = world.lights(&world.admin).await;
    assert_eq!(found(&after)[..2], [0, 1], "only the split album that changed is left: {after}");
    let changes = after["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "one row in Recent changes: {after}");
    assert_eq!((&changes[0]["id"], &changes[0]["label"]), (&done["batch"], &json!(format!("Fixed {fixed} albums"))));

    let undo = format!("/api/v1/library/trash/{}/restore", done["batch"].as_str().unwrap());
    let (_, undo, _) = world.call("POST", &undo, &world.admin, None).await;
    assert_eq!(world.ended(&world.admin, &undo).await["left"], json!([]));
    assert!(world.library.join("Air/Moon Safari/01 - La Femme d'Argent.mp3").exists());
    assert!(world.library.join("Phoebe  Bridgers/Punisher/02 - Kyoto.flac").exists());
    assert_eq!(holding(), 0, "the covers it put in are out again");
    let back = world.lights(&world.admin).await;
    assert_eq!(found(&back)[..3], found(&before)[..3], "{back}");
}

/// A check that failed is no tick, and saying so doesn't start it again at every look.
#[tokio::test]
async fn a_check_that_couldnt_be_done_says_so_and_settles() {
    let (endpoints, asked) = deezer(&Arc::new(AtomicBool::new(true))).await;
    let world = world(Some(endpoints));
    untagged(&world, 0);
    let lights = world.lights(&world.admin).await;
    assert_eq!((&lights["tags"]["error"], &lights["tags"]["found"]), (&json!("Couldn't reach Deezer."), &json!(0)));
    assert_eq!(lights["tags"]["checked_at"], Value::Null, "{lights}");
    assert!(lights["duplicates"]["checked_at"].is_u64() && lights["duplicates"]["error"].is_null(), "{lights}");
    let once = asked.load(SeqCst);
    world.lights(&world.admin).await;
    assert_eq!(asked.load(SeqCst), once);

    // The music folder goes away: every check fails, and stays failed until someone asks again.
    let away = world.library.with_extension("away");
    std::fs::rename(&world.library, &away).unwrap();
    world.call("POST", "/api/v1/library/checks/run", &world.admin, None).await;
    let lights = world.lights(&world.admin).await;
    for check in ["duplicates", "split_albums", "mixed_quality", "tags"] {
        assert_eq!(lights[check]["error"], "Can't read the music folder.", "{check}: {lights}");
    }
    world.app.library_health.changed();
    let (_, again, _) = world.call("GET", "/api/v1/library/checks", &world.admin, None).await;
    assert_eq!(again["duplicates"]["checking"], false, "looking doesn't start it over: {again}");
    std::fs::rename(&away, &world.library).unwrap();
    world.call("POST", "/api/v1/library/checks/run", &world.admin, None).await;
    assert_eq!(world.lights(&world.admin).await["duplicates"]["error"], Value::Null);
}

/// `count` albums by `artist` with no year, "`title` 0" and on.
fn undated(world: &World, artist: &str, title: &str, count: u32) {
    for n in 0..count {
        let title = format!("{title} {n}");
        let tags = [("ALBUM", title.as_str()), ("ALBUMARTIST", artist), ("TITLE", "One"), ("TRACKNUMBER", "1")];
        delune_library::testing::flac(&world.library.join(format!("{artist}/{title}/01.flac")), &tags);
    }
}

fn ids(list: &Value) -> Vec<Value> {
    list.as_array().unwrap().iter().map(|f| f.get("id").unwrap_or(f).clone()).collect()
}

/// Thirty albums to fix behind forty-five that Deezer doesn't know: the light, its page and Fix all say thirty, and
/// then there are none.
#[tokio::test]
async fn tags_and_covers_counts_the_whole_library_and_fix_all_ends_it() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    undated(&world, "Aardvark", "Nobody Knows", 45);
    undated(&world, "Nobody", "Untagged", 30);
    let lights = world.lights(&world.admin).await;
    assert_eq!(lights["tags"]["found"], 30, "{lights}");
    let page = world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(
        (ids(&page["findings"]).len(), &page["unmatched"]),
        (30, &json!(47)),
        "and the two every library here has"
    );
    assert_eq!(ids(&lights["fixable"]).len(), 30, "{lights}");

    let request = json!({ "ids": lights["fixable"], "confirm": true });
    let (status, started, text) = world.call("POST", "/api/v1/library/fix-all", &world.admin, Some(request)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{text}");
    let done = world.ended(&world.admin, &started).await;
    assert_eq!((&done["fixed"], &done["skipped"]), (&json!(30), &json!(0)), "{done}");
    let after = world.lights(&world.admin).await;
    assert_eq!((&after["tags"]["found"], &after["tags"]["error"]), (&json!(0), &Value::Null), "{after}");
    assert!(after["tags"]["checked_at"].is_u64());
    assert_eq!(after["fixable"], json!([]));
}

/// What Deezer said is kept: looking again asks nothing, a changed album asks only about itself, and a check that lost
/// Deezer or the server half way carries on where it was.
#[tokio::test]
async fn a_tags_check_only_asks_about_albums_it_hasnt_asked_about() {
    let down = Arc::new(AtomicBool::new(false));
    let (endpoints, asked) = deezer(&down).await;
    let mut world = world(Some(endpoints));
    // With the two every library here has, five it doesn't know.
    undated(&world, "Aardvark", "Nobody Knows", 3);
    undated(&world, "Nobody", "Untagged", 10);
    assert_eq!(world.lights(&world.admin).await["tags"]["found"], 10);
    // An album it knows takes a search and its record; one it doesn't, two searches.
    assert_eq!(asked.swap(0, SeqCst), 30);

    let retag = |name: &str, title: &str| {
        let tags = [("ALBUM", title), ("ALBUMARTIST", "Nobody"), ("TITLE", "Another"), ("TRACKNUMBER", "1")];
        delune_library::testing::flac(&world.library.join(name), &tags);
    };
    retag("Nobody/Untagged 3/01.flac", "Untagged 3");
    world.call("POST", "/api/v1/library/checks/run", &world.admin, None).await;
    assert_eq!(world.lights(&world.admin).await["tags"]["found"], 10);
    assert_eq!(asked.load(SeqCst), 0, "a song's title says nothing new about the album");
    retag("Nobody/Untagged 3/01.flac", "Untagged Three");
    world.app.library_health.changed();
    assert_eq!(world.lights(&world.admin).await["tags"]["found"], 10);
    assert_eq!(asked.swap(0, SeqCst), 2, "another name does");

    // Deezer goes away with six albums still to ask about, and the server starts again.
    down.store(true, SeqCst);
    undated(&world, "Nobody", "Untagged later", 6);
    world.app.library_health = Arc::default();
    let lights = world.lights(&world.admin).await;
    assert_eq!(
        (&lights["tags"]["found"], &lights["tags"]["error"]),
        (&json!(10), &json!("Couldn't reach Deezer.")),
        "what's known stays: {lights}"
    );
    down.store(false, SeqCst);
    asked.store(0, SeqCst);
    world.app.library_health = Arc::default();
    let lights = world.lights(&world.admin).await;
    assert_eq!((&lights["tags"]["found"], &lights["tags"]["error"]), (&json!(16), &Value::Null), "{lights}");
    assert_eq!(asked.load(SeqCst), 12, "only the six");
}

/// The first check's ring is work done, and what it has found so far shows.
#[tokio::test]
async fn a_first_tags_check_moves_to_the_end_and_counts_as_it_goes() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    undated(&world, "Nobody", "Untagged", 60);
    let mut seen = Vec::new();
    loop {
        let (_, lights, _) = world.call("GET", "/api/v1/library/checks", &world.admin, None).await;
        if lights["tags"]["checking"] != true {
            break;
        }
        if let Some(done) = lights["tags"]["progress"]["done"].as_u64() {
            assert_eq!(lights["tags"]["progress"]["total"], 62);
            seen.push((done, lights["tags"]["found"].as_u64().unwrap()));
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    seen.dedup();
    assert!(seen.is_sorted() && seen.iter().any(|(done, found)| (2..60).contains(done) && *found > 0), "{seen:?}");
}

/// Fix all does the albums named and no others, both things an album needs, and nothing when none is named.
#[tokio::test]
async fn fix_all_does_exactly_the_albums_named_whole() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    std::fs::remove_dir_all(world.library.join("Four Tet")).unwrap();
    undated(&world, "Nobody", "Untagged", 3);
    // One of them is in two folders as well, and one has two artists, no album artist and nobody who knows it.
    let tags = [("ALBUM", "Untagged 0"), ("ALBUMARTIST", "Nobody"), ("TITLE", "Two"), ("TRACKNUMBER", "2")];
    delune_library::testing::flac(&world.library.join("Nobody/Untagged  0/02.flac"), &tags);
    for (n, artist) in [("1", "Aardvark"), ("2", "Burial")] {
        let tags = [("ALBUM", "Nobody Knows"), ("ARTIST", artist), ("TITLE", n), ("TRACKNUMBER", n), ("DATE", "2001")];
        delune_library::testing::flac(&world.library.join(format!("Aardvark/Nobody Knows/0{n}.flac")), &tags);
    }
    let lights = world.lights(&world.admin).await;
    assert_eq!(found(&lights)[1], 2, "{lights}");
    assert_eq!(
        ids(&lights["fixable"]).len(),
        3,
        "an album in both lists counts once, and one with no fix not: {lights}"
    );
    let splits = world.checked("/api/v1/library/splits", &world.admin).await;
    let blocked: Vec<_> = splits["findings"].as_array().unwrap().iter().filter(|f| !f["blocked"].is_null()).collect();
    assert_eq!((blocked.len(), &blocked[0]["blocked"]), (1, &json!("no-album-artist")), "{splits}");
    let (status, _, _) = world
        .call(
            "POST",
            "/api/v1/library/splits/fix",
            &world.admin,
            Some(json!({ "id": blocked[0]["id"], "confirm": true })),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    for none in [json!({ "confirm": true }), json!({ "ids": [], "confirm": true })] {
        let (status, _, _) = world.call("POST", "/api/v1/library/fix-all", &world.admin, Some(none)).await;
        assert_eq!(status, StatusCode::CONFLICT, "no names isn't every album");
    }
    // A fourth turns up after the dialog opened: it isn't in what they said yes to.
    undated(&world, "Nobody", "Untagged late", 1);
    world.app.library_health.changed();
    let _ = world.lights(&world.admin).await;
    let request = json!({ "ids": lights["fixable"], "confirm": true });
    let (_, started, _) = world.call("POST", "/api/v1/library/fix-all", &world.admin, Some(request)).await;
    let done = world.ended(&world.admin, &started).await;
    assert_eq!((&done["fixed"], &done["skipped"]), (&json!(3), &json!(0)), "{done}");
    let after = world.lights(&world.admin).await;
    assert_eq!(found(&after)[1..], [1, 0, 1], "made one album and dated in one go: {after}");
    assert_eq!(ids(&after["fixable"]).len(), 1, "the late one");

    let undo = format!("/api/v1/library/trash/{}/restore", done["batch"].as_str().unwrap());
    let (_, undo, _) = world.call("POST", &undo, &world.admin, None).await;
    assert_eq!(world.ended(&world.admin, &undo).await["left"], json!([]));
    assert_eq!(found(&world.lights(&world.admin).await)[1..], [2, 0, 5], "and back, tags and folders");
}

/// Tags and covers' own page fixes its list as one job: the tags of an album that's split too, and not the split.
#[tokio::test]
async fn fix_all_from_the_tags_page_leaves_the_rest_of_the_album() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    undated(&world, "Nobody", "Untagged", 2);
    let tags = [("ALBUM", "Untagged 0"), ("ALBUMARTIST", "Nobody"), ("TITLE", "Two"), ("TRACKNUMBER", "2")];
    delune_library::testing::flac(&world.library.join("Nobody/Untagged  0/02.flac"), &tags);
    let before = world.lights(&world.admin).await;
    let page = world.checked("/api/v1/library/tags", &world.admin).await;
    let request = json!({ "ids": ids(&page["findings"]), "confirm": true });
    let (_, started, text) = world.call("POST", "/api/v1/library/fix-all", &world.admin, Some(request)).await;
    let done = world.ended(&world.admin, &started).await;
    assert_eq!(done["skipped"], 0, "{text} {done}");
    let after = world.lights(&world.admin).await;
    assert_eq!((found(&after)[1], found(&after)[3]), (found(&before)[1], 0), "{after}");
}

/// What can't be fixed isn't counted by Fix all: a cover that's no better isn't offered again, and a fix that failed not
/// until someone checks again.
#[tokio::test]
async fn fix_all_doesnt_count_what_it_couldnt_fix() {
    let (endpoints, _) = deezer(&Arc::default()).await;
    let world = world(Some(endpoints));
    undated(&world, "Nobody", "Untagged cover", 1);
    undated(&world, "Nobody", "Untagged", 1);
    let page = world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(page["findings"].as_array().unwrap().iter().filter(|f| f["cover"].is_string()).count(), 1, "{page}");

    let check = crate::tag_fixer::pick(&world.app).snapshot().value.unwrap();
    let covered = check.proposals().iter().find(|p| p.finding().cover.is_some()).unwrap();
    crate::tag_fixer::without_cover(&world.app, covered.album());
    world.call("POST", "/api/v1/library/checks/run", &world.admin, None).await;
    let lights = world.lights(&world.admin).await;
    let page = world.checked("/api/v1/library/tags", &world.admin).await;
    assert_eq!(lights["tags"]["found"], 2, "it still has no year");
    assert!(page["findings"].as_array().unwrap().iter().all(|f| f["cover"].is_null()), "{page}");

    world.app.library_health.leave(lights["fixable"][0].as_str().unwrap());
    assert_eq!(ids(&world.lights(&world.admin).await["fixable"]), [lights["fixable"][1].clone()]);
    world.call("POST", "/api/v1/library/checks/run", &world.admin, None).await;
    assert_eq!(world.lights(&world.admin).await["fixable"], lights["fixable"]);
}

/// Glass Orchard by Kite Union as two imports: tracks `1..=first` spelt right, the rest
/// one letter off, each in its own folder. The two folders, library-relative.
fn spelt_apart(root: &std::path::Path, first: u32) -> [String; 2] {
    let folders = ["Kite Union/2003 - Glass Orchard".to_owned(), "Kite Union/2003 - Glass Orchrd".to_owned()];
    for n in 1..=12 {
        let (album, folder) = if n <= first { ("Glass Orchard", &folders[0]) } else { ("Glass Orchrd", &folders[1]) };
        let (number, title) = (n.to_string(), format!("Song {n}"));
        delune_library::testing::flac(
            &root.join(folder).join(format!("{n:02}.flac")),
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
    }
    folders
}

/// Every album name Kite Union's tracks carry.
fn albums_named(root: &std::path::Path) -> std::collections::BTreeSet<String> {
    std::fs::read_dir(root.join("Kite Union"))
        .unwrap()
        .flatten()
        .flat_map(|d| delune_library::album_tags::audio_in(&d.path()))
        .collect::<Vec<_>>()
        .iter()
        .filter_map(|f| delune_library::album_tags::read(f).ok())
        .filter_map(|r| r.values.get(&delune_library::album_tags::Field::Album)?.first().cloned())
        .collect()
}

/// Nothing tells which spelling is right: the finding offers both, Fix all leaves it,
/// a Fix needs one of them picked, and keeps the one picked, whichever it is.
#[tokio::test]
async fn an_album_spelt_two_ways_with_no_record_keeps_the_name_picked() {
    for (first, keep) in [(5, "Glass Orchard"), (3, "Glass Orchard"), (5, "Glass Orchrd"), (6, "Glass Orchrd")] {
        let world = world(None);
        spelt_apart(&world.library, first);
        let splits = world.checked("/api/v1/library/splits", &world.admin).await;
        let found: Vec<&Value> = splits["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["album"].as_str().is_some_and(|a| a.starts_with("Glass")))
            .collect();
        assert_eq!(found.len(), 1, "{first}: {splits}");
        assert_eq!(found[0]["spellings"], json!(["Glass Orchard", "Glass Orchrd"]), "{first}: {splits}");
        assert_eq!(found[0]["asks"], true);
        // No guess previewed: each name's own fix, and the one picked is the one done.
        assert_eq!((found[0]["changes"].clone(), found[0]["into"].clone()), (json!([]), Value::Null), "{splits}");
        let plans = found[0]["plans"].as_array().unwrap();
        let names: Vec<&str> = plans.iter().filter_map(|p| p["spelling"].as_str()).collect();
        assert_eq!(names, ["Glass Orchard", "Glass Orchrd"], "{splits}");
        let plan = plans.iter().find(|p| p["spelling"] == keep).unwrap().clone();
        let id = found[0]["id"].as_str().unwrap().to_owned();

        let (status, started, _) =
            world.call("POST", "/api/v1/library/splits/fix-all", &world.admin, Some(json!({ "confirm": true }))).await;
        if status == StatusCode::ACCEPTED {
            world.ended(&world.admin, &started).await;
        }
        assert_eq!(albums_named(&world.library).len(), 2, "{first}: Fix all guessed");

        for body in [json!({ "id": id, "confirm": true }), json!({ "id": id, "confirm": true, "keep": "Glass Orchid" })]
        {
            let (status, refused, _) = world.call("POST", "/api/v1/library/splits/fix", &world.admin, Some(body)).await;
            assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("choose")), "{refused}");
        }
        assert_eq!(albums_named(&world.library).len(), 2, "a refused fix writes nothing");

        let (status, started, _) = world
            .call(
                "POST",
                "/api/v1/library/splits/fix",
                &world.admin,
                Some(json!({ "id": id, "confirm": true, "keep": keep })),
            )
            .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        let fixed = world.ended(&world.admin, &started).await;
        assert_eq!(fixed["state"], "done", "{first}: {fixed}");
        assert_eq!(albums_named(&world.library), [keep.to_owned()].into(), "{first}, keep {keep}");
        let into = plan["into"].as_str().unwrap();
        let folders: Vec<String> = std::fs::read_dir(world.library.join("Kite Union"))
            .unwrap()
            .flatten()
            .filter(|d| !delune_library::album_tags::audio_in(&d.path()).is_empty())
            .map(|d| format!("Kite Union/{}", d.file_name().to_string_lossy()))
            .collect();
        assert_eq!(folders, [into], "{first}, keep {keep}: every track where its plan said");
    }
}

/// delune's own record of what it imported first, kept long after the downloads are
/// gone, settles the name: the first import's, however few tracks it has.
#[tokio::test]
async fn the_folder_delune_imported_first_names_the_album() {
    for first in [3, 5, 6] {
        let world = world(None);
        let [right, rest] = spelt_apart(&world.library, first);
        world.app.diaries.imported_into_at([right], 1_000);
        world.app.diaries.imported_into_at([rest], 2_000);
        let splits = world.checked("/api/v1/library/splits", &world.admin).await;
        let found = &splits["findings"][0];
        assert_eq!((found["asks"].clone(), found["spellings"].clone()), (json!(false), json!([])), "{first}: {splits}");
        let (status, started, _) =
            world.call("POST", "/api/v1/library/splits/fix-all", &world.admin, Some(json!({ "confirm": true }))).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        assert_eq!(world.ended(&world.admin, &started).await["state"], "done");
        assert_eq!(albums_named(&world.library), ["Glass Orchard".to_owned()].into(), "{first}");
    }
}
