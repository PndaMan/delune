//! Albums nobody plays, over HTTP: which albums count as never played, who sees and
//! may remove which, and removing going through the trash so it can be undone.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::Query;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{DownloadJob, UnplayedAlbums};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;

const SAM_KEY: &str = "nds_0123456789abcdefghijKL";

fn param<'a>(q: &'a [(String, String)], key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn subsonic(body: &Value) -> axum::Json<Value> {
    let mut envelope = json!({ "status": "ok", "version": "1.16.1", "type": "navidrome", "openSubsonic": true });
    for (k, v) in body.as_object().unwrap() {
        envelope[k] = v.clone();
    }
    axum::Json(json!({ "subsonic-response": envelope }))
}

/// A stand-in Navidrome. Ada (delune's own account) played Jai Paul; Sam, by his key,
/// played Four Tet. Nobody played either Burial album.
async fn navidrome() -> String {
    let router = axum::Router::new()
        .route("/rest/startScan", get(|| async { subsonic(&json!({ "scanStatus": { "scanning": true } })) }))
        .route(
            "/rest/getAlbumList2",
            get(|Query(q): Query<Vec<(String, String)>>| async move {
                let who = match (param(&q, "apiKey"), param(&q, "u")) {
                    (Some(SAM_KEY), None) => "sam",
                    (None, Some("ada")) => "ada",
                    _ => {
                        return axum::Json(json!({ "subsonic-response": { "status": "failed", "version": "1.16.1",
                            "error": { "code": 40, "message": "no" } } }));
                    }
                };
                if param(&q, "offset") != Some("0") {
                    return subsonic(&json!({ "albumList2": { "album": [] } }));
                }
                let album = |id: &str, artist: &str, name: &str, plays: u32| {
                    json!({ "id": id, "name": name, "artist": artist, "coverArt": format!("al-{id}"),
                        "created": "2026-01-02T03:04:05Z", "playCount": plays })
                };
                let albums = match (who, param(&q, "type")) {
                    ("ada", Some("alphabeticalByName")) => vec![
                        album("untrue", "Burial", "Untrue", 0),
                        album("rival", "Burial", "Rival Dealer", 0),
                        album("rounds", "Four Tet", "Rounds", 0),
                        album("leak", "Jai Paul", "Leak 04-13", 3),
                    ],
                    ("ada", _) => vec![album("leak", "Jai Paul", "Leak 04-13", 3)],
                    ("sam", Some("frequent" | "recent")) => vec![album("rounds", "Four Tet", "Rounds", 5)],
                    _ => vec![],
                };
                subsonic(&json!({ "albumList2": { "album": albums } }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

fn imported(id: &str, by: &str, folder: &str) -> DownloadJob {
    serde_json::from_value(json!({
        "id": id, "username": "peer", "folder": "x", "title": "x", "parent": null, "created_at": 1,
        "status": "imported", "files": [], "bytes": 0, "total_bytes": 0, "review": "ready",
        "requested_by": by, "imported_to": folder, "imported_at": 2,
    }))
    .unwrap()
}

struct World {
    app: AppState,
    /// A member: Untrue came through him.
    sam: String,
    /// Another member, with nothing of hers in the library.
    kim: String,
    /// An admin: Rival Dealer came through him.
    alex: String,
    library: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

impl World {
    async fn call(&self, method: &str, uri: &str, token: &str) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let response = crate::router(self.app.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    /// A `202` job: wait for it to end and give it back.
    async fn ended(&self, token: &str, started: &Value) -> Value {
        let id = started["id"].as_str().unwrap_or_else(|| panic!("not a job: {started}"));
        for _ in 0..400 {
            let (status, job) = self.call("GET", &format!("/api/v1/library/jobs/{id}"), token).await;
            assert_eq!(status, StatusCode::OK, "{job}");
            if job["state"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("job {id} never ended")
    }

    async fn unplayed(&self, token: &str) -> Vec<(String, u64)> {
        let (status, body) = self.call("GET", "/api/v1/library/unplayed", token).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let found: UnplayedAlbums = serde_json::from_value(body).unwrap();
        found.albums.into_iter().map(|a| (a.id, a.bytes)).collect()
    }
}

async fn world() -> World {
    let url = navidrome().await;
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("music");
    for (folder, bytes) in [
        ("Burial/Untrue", 100),
        ("Burial/Rival Dealer (2013)", 200),
        ("Four Tet/Rounds", 50),
        ("Jai Paul/Leak 04-13", 70),
    ] {
        std::fs::create_dir_all(library.join(folder)).unwrap();
        std::fs::write(library.join(folder).join("01.flac"), vec![0; bytes]).unwrap();
    }
    let accounts = Arc::new(Accounts::in_memory(Some(url.clone())));
    let (sam, _) = accounts.signed_in("sam", false);
    let (kim, _) = accounts.signed_in("kim", false);
    let (alex, _) = accounts.signed_in("alex", true);
    let downloads = Arc::new(crate::downloads::Downloads::default());
    downloads.insert_checked(imported("j1", "sam", "Burial/Untrue"), None);
    downloads.insert_checked(imported("j2", "alex", "Burial/Rival Dealer (2013)"), None);
    downloads.insert_checked(imported("j3", "sam", "Four Tet/Rounds"), None);
    let credentials = delune_navidrome::Credentials { username: "ada".into(), password: "x".into() };
    let app = AppState {
        accounts,
        downloads,
        db: Arc::new(crate::store::Database::in_memory()),
        navidrome: Some(delune_navidrome::Client::new(&url, credentials).unwrap()),
        navidrome_account: Some((url, "ada".into())),
        library: Arc::new(crate::review::LibrarySettings {
            library_dir: Some(library.clone()),
            ..crate::review::LibrarySettings::default()
        }),
        ..AppState::default()
    };
    app.navidrome_keys.set("sam", "p1", SAM_KEY);
    World { app, sam, kim, alex, library, _dir: dir }
}

fn ids(rows: &[(String, u64)]) -> Vec<&str> {
    rows.iter().map(|(id, _)| id.as_str()).collect()
}

#[tokio::test]
async fn never_played_means_by_nobody_delune_can_see_biggest_first() {
    let w = world().await;
    // Jai Paul (Ada's plays) and Four Tet (Sam's, by his key) are out.
    assert_eq!(w.unplayed(&w.alex).await, [("rival".to_owned(), 200), ("untrue".to_owned(), 100)]);
}

#[tokio::test]
async fn people_see_and_remove_only_their_own_unless_they_may_delete() {
    let w = world().await;
    assert_eq!(ids(&w.unplayed(&w.sam).await), ["untrue"], "only what came through Sam");
    assert!(w.unplayed(&w.kim).await.is_empty());

    for (who, id) in [(&w.kim, "untrue"), (&w.sam, "rival"), (&w.sam, "leak")] {
        let (status, _) = w.call("DELETE", &format!("/api/v1/library/unplayed/{id}"), who).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{id}: someone else's looks like a missing one");
    }
    assert!(w.library.join("Burial/Untrue/01.flac").exists() && w.library.join("Burial/Rival Dealer (2013)").exists());

    // An admin may remove anyone's.
    let (status, started) = w.call("DELETE", "/api/v1/library/unplayed/rival", &w.alex).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let removed = w.ended(&w.alex, &started).await;
    let batch = removed["batch"].as_str().unwrap().to_owned();
    assert!(!w.library.join("Burial/Rival Dealer (2013)").exists());
    // ...and Sam can't undo what Alex did.
    let (status, _) = w.call("POST", &format!("/api/v1/library/unplayed/undo/{batch}"), &w.sam).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!w.library.join("Burial/Rival Dealer (2013)").exists());
}

#[tokio::test]
async fn removing_goes_through_the_trash_and_undo_puts_it_back() {
    let w = world().await;
    assert_eq!(ids(&w.unplayed(&w.sam).await), ["untrue"]);

    let (status, started) = w.call("DELETE", "/api/v1/library/unplayed/untrue", &w.sam).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(w.unplayed(&w.sam).await.is_empty(), "the row goes at once");
    let removed = w.ended(&w.sam, &started).await;
    let batch = removed["batch"].as_str().unwrap().to_owned();
    assert!(!w.library.join("Burial/Untrue").exists(), "gone from the library");
    let trashed = w.library.join(".delune-trash").join(&batch).join("Burial/Untrue/01.flac");
    assert_eq!(std::fs::metadata(&trashed).unwrap().len(), 100, "kept whole in the trash, not deleted");
    assert!(w.unplayed(&w.sam).await.is_empty(), "the row goes at once");
    let (status, _) = w.call("DELETE", "/api/v1/library/unplayed/untrue", &w.sam).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the same again is a 404");

    // It's in Recent changes for people who manage the library too.
    let (_, health) = w.call("GET", "/api/v1/library/health", &w.alex).await;
    let labels: Vec<&str> = health["trash"].as_array().unwrap().iter().filter_map(|b| b["label"].as_str()).collect();
    assert_eq!(labels, ["Removed Untrue by Burial"]);

    let (status, _) = w.call("POST", &format!("/api/v1/library/unplayed/undo/{batch}"), &w.kim).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "not Kim's to put back");
    let (status, started) = w.call("POST", &format!("/api/v1/library/unplayed/undo/{batch}"), &w.sam).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let restored = w.ended(&w.sam, &started).await;
    assert_eq!((restored["state"].as_str(), restored["left"].as_array().map(Vec::len)), (Some("done"), Some(0)));
    assert_eq!(std::fs::metadata(w.library.join("Burial/Untrue/01.flac")).unwrap().len(), 100);
    assert_eq!(ids(&w.unplayed(&w.sam).await), ["untrue"], "back in the list");
    // Undo again: it's back already, so nothing changes and it doesn't fail.
    let (status, started) = w.call("POST", &format!("/api/v1/library/unplayed/undo/{batch}"), &w.sam).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let again = w.ended(&w.sam, &started).await;
    assert_eq!((again["state"].as_str(), again["fixed"].as_u64()), (Some("done"), Some(0)));
    assert_eq!(std::fs::metadata(w.library.join("Burial/Untrue/01.flac")).unwrap().len(), 100);
}

#[tokio::test]
async fn removing_past_the_limit_holds_the_library_until_the_files_are_moved() {
    let w = world().await;
    assert_eq!(ids(&w.unplayed(&w.sam).await), ["untrue"]);
    crate::library_fixes_sweep_tests::held_past_the_limit(&w.app, &w.library, async {
        let (_, started) = w.call("DELETE", "/api/v1/library/unplayed/untrue", &w.sam).await;
        w.ended(&w.sam, &started).await["error"].as_str().unwrap_or_default().to_owned()
    })
    .await;
}

#[tokio::test]
async fn putting_back_past_the_limit_holds_the_library_until_the_files_are_back() {
    let w = world().await;
    assert_eq!(ids(&w.unplayed(&w.sam).await), ["untrue"]);
    let (_, started) = w.call("DELETE", "/api/v1/library/unplayed/untrue", &w.sam).await;
    let batch = w.ended(&w.sam, &started).await["batch"].as_str().unwrap().to_owned();
    crate::library_fixes_sweep_tests::held_past_the_limit(&w.app, &w.library, async {
        let (_, started) = w.call("POST", &format!("/api/v1/library/unplayed/undo/{batch}"), &w.sam).await;
        w.ended(&w.sam, &started).await["error"].as_str().unwrap_or_default().to_owned()
    })
    .await;
}
