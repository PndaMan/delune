//! Problem reports over HTTP: who may send and read them, the limits, and that nothing private is kept.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::{AppState, accounts, router};

struct Server {
    app: Router,
    dir: tempfile::TempDir,
    member: String,
    admin: String,
}

fn server() -> Server {
    let dir = tempfile::tempdir().unwrap();
    let accounts = Arc::new(accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (member, _) = accounts.signed_in("sam", false);
    let (admin, _) = accounts.signed_in("ada", true);
    let app = router(AppState { accounts, data_dir: dir.path().to_owned(), ..AppState::default() });
    Server { app, dir, member, admin }
}

impl Server {
    async fn ask(&self, method: &str, uri: &str, token: Option<&str>, body: Option<String>) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri).header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = body.map_or_else(Body::empty, Body::from);
        let response = self.app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    async fn send(&self, token: &str, report: &Value) -> (StatusCode, Value) {
        self.ask("POST", "/api/v1/reports", Some(token), Some(report.to_string())).await
    }

    async fn list(&self) -> Vec<Value> {
        let (status, body) = self.ask("GET", "/api/v1/reports", Some(&self.admin), None).await;
        assert_eq!(status, StatusCode::OK);
        body.as_array().unwrap().clone()
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

fn report() -> Value {
    json!({
        "at": now(), "trigger": "screenshot", "screen": "downloads/history",
        "app": { "version": "0.3.0", "build": "31", "system": "iOS 26.1", "device": "iPhone17,1" },
        "events": [
            { "at_ms": now() * 1000 - 900, "kind": "screen", "name": "downloads/history" },
            { "at_ms": now() * 1000 - 500, "kind": "request", "name": "/downloads/*/review", "method": "GET", "status": 502, "ms": 41 },
            { "at_ms": now() * 1000 - 300, "kind": "request", "name": "/search", "method": "GET", "ms": 9000 },
            { "at_ms": now() * 1000, "kind": "error", "name": "DownloadsView.swift:120", "count": 2 }
        ]
    })
}

#[tokio::test]
async fn a_report_comes_back_to_an_admin_with_the_server_s_side() {
    let server = server();
    // Something for the server's log.
    let (status, _) = server.ask("GET", "/api/v1/library/cover/al-sam", Some(&server.member), None).await;
    assert!(status.is_client_error() || status.is_server_error());
    // A route this server doesn't have.
    server.ask("GET", "/api/v1/library/paper-lanterns", Some(&server.member), None).await;

    let (status, sent) = server.send(&server.member, &report()).await;
    assert_eq!(status, StatusCode::CREATED);
    let listed = server.list().await;
    assert_eq!(listed.len(), 1);
    assert_eq!((&listed[0]["id"], &listed[0]["from"], &listed[0]["build"]), (&sent["id"], &json!("sam"), &json!("31")));
    assert_eq!(listed[0]["errors"], 2, "the toast and the 502, not the one still waiting");

    let uri = format!("/api/v1/reports/{}", sent["id"].as_str().unwrap());
    let (status, full) = server.ask("GET", &uri, Some(&server.admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(full["report"]["events"][1]["name"], "/downloads/{id}/review");
    assert_eq!(full["server_version"], env!("CARGO_PKG_VERSION"));
    let log = full["server_log"].as_array().unwrap();
    let line = log.iter().find(|l| l["text"].as_str().unwrap().starts_with("GET /library/cover/{id} "));
    assert!(line.is_some(), "{log:?}");
    assert!(log.iter().any(|l| l["text"].as_str().unwrap().starts_with("GET /library/* 404 ")), "{log:?}");
    assert!(!log.iter().any(|l| l["text"].as_str().unwrap().contains("al-sam")));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let file = std::fs::read_dir(server.dir.path().join("reports")).unwrap().next().unwrap().unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[tokio::test]
async fn only_signed_in_people_send_and_only_admins_read() {
    let server = server();
    let (status, _) = server.ask("POST", "/api/v1/reports", None, Some(report().to_string())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, sent) = server.send(&server.member, &report()).await;
    let one = format!("/api/v1/reports/{}", sent["id"].as_str().unwrap());
    for uri in ["/api/v1/reports", &one] {
        assert_eq!(server.ask("GET", uri, None, None).await.0, StatusCode::UNAUTHORIZED);
        // Not even whoever sent it: the server's log in it isn't theirs to see.
        assert_eq!(server.ask("GET", uri, Some(&server.member), None).await.0, StatusCode::FORBIDDEN);
        assert_eq!(server.ask("GET", uri, Some(&server.admin), None).await.0, StatusCode::OK);
    }
    for id in ["nothing", "..%2Fdelune", "%2e%2e%2fconfig"] {
        let uri = format!("/api/v1/reports/{id}");
        assert_eq!(server.ask("GET", &uri, Some(&server.admin), None).await.0, StatusCode::NOT_FOUND);
    }
}

/// An app that got it wrong: a search word, a token, a host and a title, everywhere they'd fit.
#[tokio::test]
async fn nothing_private_is_kept() {
    let server = server();
    let private = json!({
        "at": now() + 9999, "trigger": "button", "note": "Covers are\u{1b}[31m gone",
        "screen": "album/Paper Lanterns",
        "app": { "version": "0.3.0 paper", "build": "http://nd.example", "system": "Sam's iPhone", "device": "iPhone17,1" },
        "events": [
            { "at_ms": 1, "kind": "request", "name": "/api/v1/search?q=paper%20lanterns&token=s3cr3t", "method": "GET", "status": 200 },
            { "at_ms": 2, "kind": "request", "name": "/soulseek/users/moonlit/folder", "method": "GET", "status": 200 },
            { "at_ms": 3, "kind": "request", "name": "https://nd.example/rest/s3cr3t", "method": "Bearer s3cr3t", "status": 200 },
            { "at_ms": 4, "kind": "error", "name": "Paper Lanterns didn't download", "code": "nd.example refused s3cr3t" },
            { "at_ms": 5, "kind": "screen", "name": "search: paper lanterns" }
        ],
        "crash": { "kind": "crash", "at": 5, "build": "31", "reason": "\"Paper Lanterns\"", "image": "s3cr3t/x",
                   "frames": ["Delune+4711", "/Users/sam/Paper Lanterns"] }
    });
    let (status, sent) = server.send(&server.member, &private).await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!("/api/v1/reports/{}", sent["id"].as_str().unwrap());
    let (_, mut full) = server.ask("GET", &uri, Some(&server.admin), None).await;
    assert_eq!(full["report"]["note"], "Covers are[31m gone", "their own words stay, control characters go");
    assert_eq!(full["report"]["crash"]["frames"], json!(["Delune+4711", "…"]));
    assert!(full["report"]["at"].as_u64().unwrap() <= now(), "a phone ahead of time counts as now");
    // The sender's name is the server's own doing, for telling whose report it is.
    assert_eq!(full["from"].take(), "sam");
    let kept = full.to_string().to_lowercase();
    for word in ["paper", "lanterns", "s3cr3t", "nd.example", "moonlit", "sam", "\u{1b}"] {
        assert!(!kept.contains(word), "{word} in {kept}");
    }
}

#[tokio::test]
async fn reports_are_capped_in_size_rate_and_number() {
    let server = server();
    let mut big = report();
    big["note"] = "x".repeat(crate::reports::MAX_BYTES).into();
    assert_eq!(server.send(&server.admin, &big).await.0, StatusCode::PAYLOAD_TOO_LARGE);

    let mut long = report();
    let event = json!({ "at_ms": 1, "kind": "phase", "name": "active" });
    long["events"] = Value::Array(vec![event; 250]);
    long["note"] = "y".repeat(5000).into();
    let (_, sent) = server.send(&server.admin, &long).await;
    let uri = format!("/api/v1/reports/{}", sent["id"].as_str().unwrap());
    let (_, full) = server.ask("GET", &uri, Some(&server.admin), None).await;
    assert_eq!(full["report"]["events"].as_array().unwrap().len(), 200);
    assert_eq!(full["report"]["note"].as_str().unwrap().len(), 2000);

    for _ in 0..10 {
        assert_eq!(server.send(&server.member, &report()).await.0, StatusCode::CREATED);
    }
    let (status, body) = server.send(&server.member, &report()).await;
    assert_eq!((status, &body["code"]), (StatusCode::TOO_MANY_REQUESTS, &json!("too-many-reports")));
    assert_eq!(server.send(&server.admin, &report()).await.0, StatusCode::CREATED, "the limit is per person");
}

#[tokio::test]
async fn the_oldest_goes_from_whoever_sent_the_most() {
    let server = server();
    let (_, sent) = server.send(&server.member, &report()).await;
    let folder = server.dir.path().join("reports");
    let first = std::fs::read_to_string(folder.join(format!("{}.json", sent["id"].as_str().unwrap()))).unwrap();
    // An admin's hundred, all newer than sam's one.
    for n in 0..100 {
        let id = format!("report-zz{n:03}");
        let mut copy: Value = serde_json::from_str(&first).unwrap();
        copy["id"] = id.clone().into();
        copy["from"] = "ada".into();
        std::fs::write(folder.join(format!("{id}.json")), copy.to_string()).unwrap();
    }
    server.send(&server.admin, &report()).await;
    let listed = server.list().await;
    assert_eq!(listed.len(), 100);
    assert_eq!(listed.iter().filter(|r| r["from"] == "sam").count(), 1, "sam's only report outlives ada's many");
}
