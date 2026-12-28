//! The rules every delete follows, checked over HTTP: 204 when something went, 404 when there
//! was nothing of yours to delete (someone else's item looks exactly like a missing one), the
//! same answer however many times it's asked, and whatever hung off the item goes with it.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use delune_core::api::{DownloadJob, JobStatus, MinQuality, NotificationKind, ReviewState, WishlistRequest};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;

struct World {
    app: AppState,
    router: axum::Router,
    sam: String,
    ann: String,
    admin: String,
}

/// Sam and Ann are members; Ada manages delune.
fn world(data_dir: std::path::PathBuf) -> World {
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (sam, _) = accounts.signed_in("sam", false);
    let (ann, _) = accounts.signed_in("ann", false);
    let (admin, _) = accounts.signed_in("ada", true);
    let app = AppState { data_dir, accounts, ..AppState::default() };
    let router = crate::router(app.clone());
    World { app, router, sam, ann, admin }
}

impl World {
    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
        (status, bytes.to_vec())
    }

    async fn delete(&self, uri: &str, token: &str) -> StatusCode {
        self.call("DELETE", uri, token, None).await.0
    }
}

fn job(id: &str, owner: &str) -> DownloadJob {
    DownloadJob {
        id: id.into(),
        username: "peer".into(),
        folder: "Music\\Album".into(),
        title: "Album".into(),
        parent: Some("Artist".into()),
        created_at: 0,
        status: JobStatus::Ready,
        files: vec![],
        bytes: 0,
        total_bytes: 0,
        review: ReviewState::Ready,
        requested_by: Some(owner.into()),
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
    }
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("delune-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn downloads_go_with_their_files_and_only_for_their_owner() {
    let data = scratch("delete-downloads");
    let w = world(data.clone());
    w.app.downloads.insert_checked(job("j1", "sam"), None);
    let staged = data.join("staging").join("j1");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("01.flac"), b"fLaC").unwrap();

    assert_eq!(w.delete("/api/v1/downloads/j1", &w.ann).await, StatusCode::NOT_FOUND, "not Ann's");
    assert!(w.app.downloads.get("j1").is_some() && staged.exists(), "untouched by a stranger");

    assert_eq!(w.delete("/api/v1/downloads/j1", &w.sam).await, StatusCode::NO_CONTENT);
    assert!(w.app.downloads.get("j1").is_none());
    assert!(!staged.exists(), "its staged files went too");
    assert_eq!(w.delete("/api/v1/downloads/j1", &w.sam).await, StatusCode::NOT_FOUND, "the same again is a 404");

    // Someone who manages delune can tidy anyone's.
    w.app.downloads.insert_checked(job("j2", "sam"), None);
    assert_eq!(w.delete("/api/v1/downloads/j2", &w.admin).await, StatusCode::NO_CONTENT);
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn bulk_clear_and_pause_only_touch_what_the_caller_may_remove() {
    let data = scratch("bulk-downloads");
    let w = world(data.clone());
    let with = |id: &str, owner: &str, status: JobStatus| DownloadJob { status, ..job(id, owner) };
    w.app.downloads.insert_checked(with("sam-failed", "sam", JobStatus::Failed), None);
    w.app.downloads.insert_checked(with("sam-stopped", "sam", JobStatus::Cancelled), None);
    w.app.downloads.insert_checked(with("sam-done", "sam", JobStatus::Imported), None);
    w.app.downloads.insert_checked(with("ann-failed", "ann", JobStatus::Failed), None);
    w.app.downloads.insert_checked(with("ann-done", "ann", JobStatus::Imported), None);
    w.app.downloads.insert_checked(with("ann-ready", "ann", JobStatus::Ready), None);

    let clear = |which: &str| serde_json::json!({ "which": which });
    let (status, body) = w.call("POST", "/api/v1/downloads/clear", &w.sam, Some(clear("failed"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["count"], 2);
    assert!(w.app.downloads.get("sam-failed").is_none() && w.app.downloads.get("sam-stopped").is_none());
    assert!(w.app.downloads.get("ann-failed").is_some(), "a member can't clear someone else's");
    assert!(w.app.downloads.get("sam-done").is_some(), "finished ones stay when clearing failed");

    let (_, body) = w.call("POST", "/api/v1/downloads/clear", &w.sam, Some(clear("finished"))).await;
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["count"], 1);
    assert!(w.app.downloads.get("ann-done").is_some(), "Ann's finished one stays");

    let (status, body) = w.call("POST", "/api/v1/downloads/pause-all", &w.sam, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["count"], 0, "nothing of Sam's runs");

    // Someone who manages delune tidies everyone's.
    let (_, body) = w.call("POST", "/api/v1/downloads/clear", &w.admin, Some(clear("failed"))).await;
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["count"], 1);
    assert!(w.app.downloads.get("ann-ready").is_some(), "waiting for review is neither");
    let (status, _) = w.call("POST", "/api/v1/downloads/clear", &w.sam, Some(clear("everything"))).await;
    assert!(status.is_client_error(), "only finished or failed");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn wishlist_items_are_their_owners_to_remove() {
    let w = world(scratch("delete-wishlist"));
    let wish = |query: &str| WishlistRequest {
        query: query.into(),
        track: None,
        playlist: None,
        auto_download: true,
        min_quality: MinQuality::Any,
        cover: None,
        artist: None,
        album: None,
    };
    let item = crate::wishlist::insert_for(&w.app, "sam", wish("Burial Untrue")).unwrap();
    let uri = format!("/api/v1/wishlist/{}", item.id);

    assert_eq!(w.delete(&uri, &w.ann).await, StatusCode::NOT_FOUND);
    assert_eq!(w.app.wishlist.snapshot().len(), 1, "untouched by a stranger");
    assert_eq!(w.delete(&uri, &w.sam).await, StatusCode::NO_CONTENT);
    assert!(w.app.wishlist.snapshot().is_empty());
    assert_eq!(w.delete(&uri, &w.sam).await, StatusCode::NOT_FOUND);

    let other = crate::wishlist::insert_for(&w.app, "sam", wish("Burial Kindred")).unwrap();
    assert_eq!(w.delete(&format!("/api/v1/wishlist/{}", other.id), &w.admin).await, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn requests_are_withdrawn_by_their_owner_and_take_their_search_along() {
    let w = world(scratch("delete-requests"));
    let ask = serde_json::json!({ "title": "Untrue", "artist": "Burial", "query": "Burial Untrue" });
    let (status, body) = w.call("POST", "/api/v1/requests", &w.sam, Some(ask)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["id"].as_str().unwrap().to_owned();
    let uri = format!("/api/v1/requests/{id}");

    assert_eq!(w.delete(&uri, &w.ann).await, StatusCode::NOT_FOUND, "not Ann's");

    // Approved, Sam's hunt for it goes on until a copy turns up.
    let decision = serde_json::json!({ "approve": true });
    let (status, _) = w.call("POST", &format!("{uri}/decision"), &w.admin, Some(decision)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(w.app.hunts.snapshot().len(), 1);

    assert_eq!(w.delete(&uri, &w.sam).await, StatusCode::NO_CONTENT);
    assert!(w.app.hunts.snapshot().is_empty(), "withdrawing it stops the search");
    assert_eq!(w.delete(&uri, &w.sam).await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn clearing_notifications_clears_only_your_own() {
    let w = world(scratch("delete-notifications"));
    for who in ["sam", "ann"] {
        w.app.notifications.notify(who, NotificationKind::ReviewReady, "Untrue".into(), None, "/review");
    }
    assert_eq!(w.delete("/api/v1/notifications", &w.ann).await, StatusCode::NO_CONTENT);
    assert!(w.app.notifications.inbox("ann").items.is_empty());
    assert_eq!(w.app.notifications.inbox("sam").items.len(), 1, "Sam's are still there");
    assert_eq!(
        w.delete("/api/v1/notifications", &w.ann).await,
        StatusCode::NO_CONTENT,
        "clearing an empty inbox is fine"
    );
}

#[tokio::test]
async fn nobody_signs_out_someone_elses_device() {
    let w = world(scratch("delete-devices"));
    let (status, body) = w.call("GET", "/api/v1/session/devices", &w.sam, None).await;
    assert_eq!(status, StatusCode::OK);
    let devices: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let id = devices[0]["id"].as_str().unwrap().to_owned();

    assert_eq!(w.delete(&format!("/api/v1/session/devices/{id}"), &w.ann).await, StatusCode::NOT_FOUND);
    assert_eq!(w.call("GET", "/api/v1/session", &w.sam, None).await.0, StatusCode::OK, "Sam is still signed in");
}
