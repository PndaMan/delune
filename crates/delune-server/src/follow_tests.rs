//! Following an artist over HTTP: it lands in their list even when Deezer is busy,
//! and only people who may search and download can follow.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{Follow, Role};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;

/// A stand-in for Deezer that's over quota for the first `busy` searches, then finds
/// Daft Punk.
async fn deezer(busy: u32) -> (String, Arc<AtomicU32>) {
    let asked = Arc::new(AtomicU32::new(0));
    let counter = asked.clone();
    let router = axum::Router::new().route(
        "/search/artist",
        get(move || {
            let counter = counter.clone();
            async move {
                if counter.fetch_add(1, Ordering::SeqCst) < busy {
                    return axum::Json(
                        json!({ "error": { "type": "Exception", "message": "Quota limit exceeded", "code": 4 } }),
                    );
                }
                axum::Json(json!({ "data": [
                    { "id": 27, "name": "Daft Punk", "picture_medium": "https://e-cdns-images.dzcdn.net/27.jpg" },
                    { "id": 99, "name": "Daft Punk Tribute", "picture_medium": null },
                ] }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, asked)
}

struct World {
    app: AppState,
    member: String,
    listener: String,
}

fn world(deezer: String) -> World {
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (member, _) = accounts.signed_in("sam", false);
    accounts.set_person_permissions("sam", Role::Member.permissions().unwrap());
    let (listener, _) = accounts.signed_in("kim", false);
    accounts.set_person_permissions("kim", Role::Listener.permissions().unwrap());
    let db = Arc::new(crate::store::Database::in_memory());
    let endpoints = crate::explore::Endpoints {
        deezer,
        listenbrainz: "http://listenbrainz.invalid".into(),
        listenbrainz_labs: "http://listenbrainz.invalid".into(),
        musicbrainz: "http://musicbrainz.invalid".into(),
    };
    let explore = Arc::new(crate::explore::Explore::with(&db, endpoints, None));
    let app = AppState { accounts, db, explore, ..AppState::default() };
    World { app, member, listener }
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

    async fn follows(&self, token: &str) -> Vec<Follow> {
        let (status, body) = self.call("GET", "/api/v1/follows", token, None).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_value(body).unwrap()
    }
}

#[tokio::test]
async fn a_follow_lands_in_the_list_even_when_deezer_is_busy_at_first() {
    let (url, asked) = deezer(2).await;
    let world = world(url);

    let (status, follow) =
        world.call("POST", "/api/v1/follows", &world.member, Some(json!({ "artist": "daft punk" }))).await;
    assert_eq!(status, StatusCode::CREATED, "{follow}");
    assert_eq!((follow["artist"].as_str(), follow["deezer_id"].as_u64()), (Some("Daft Punk"), Some(27)));
    assert!(asked.load(Ordering::SeqCst) >= 3, "asked again after the quota answers");

    let list = world.follows(&world.member).await;
    assert_eq!(
        list.iter().map(|f| (f.artist.as_str(), f.deezer_id, f.added_by.as_str())).collect::<Vec<_>>(),
        [("Daft Punk", 27, "sam")]
    );

    // Following again changes nothing.
    let (status, _) =
        world.call("POST", "/api/v1/follows", &world.member, Some(json!({ "artist": "Daft Punk" }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(world.follows(&world.member).await.len(), 1);
}

#[tokio::test]
async fn a_follow_deezer_never_answers_says_so_and_saves_nothing() {
    let (url, _) = deezer(u32::MAX).await;
    let world = world(url);
    let (status, refused) =
        world.call("POST", "/api/v1/follows", &world.member, Some(json!({ "artist": "Daft Punk" }))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_GATEWAY, Some("lookup-failed")));
    assert!(world.follows(&world.member).await.is_empty());
}

#[tokio::test]
async fn only_people_who_may_search_and_download_can_follow() {
    let (url, asked) = deezer(0).await;
    let world = world(url);
    let (status, refused) =
        world.call("POST", "/api/v1/follows", &world.listener, Some(json!({ "artist": "Daft Punk" }))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("not-allowed")));
    assert_eq!(asked.load(Ordering::SeqCst), 0, "refused before Deezer is asked");
    assert!(world.follows(&world.listener).await.is_empty());
}
