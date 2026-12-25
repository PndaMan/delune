//! Hunts answer before their lookups, store why they stopped, and stay their owner's.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{LibraryMatch, LibraryState, LibraryTrack, Permissions};
use serde_json::{Value, json};
use tokio::sync::watch;
use tower::ServiceExt as _;

use super::*;

/// A Navidrome whose searches all wait until `open` is set, then find nothing.
async fn slow_navidrome() -> (String, watch::Sender<bool>) {
    let (open, gate) = watch::channel(false);
    let router = axum::Router::new().route(
        "/rest/search3",
        get(move || {
            let mut gate = gate.clone();
            async move {
                let _ = gate.wait_for(|open| *open).await;
                axum::Json(json!({ "subsonic-response": { "status": "ok", "version": "1.16.1", "searchResult3": {} } }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, open)
}

struct World {
    app: AppState,
    router: axum::Router,
    open: watch::Sender<bool>,
    sam: String,
    ann: String,
    lee: String,
}

/// sam, ann and lee are members. The library has Burial's Untrue (known without
/// asking Navidrome); anything else waits on the slow Navidrome.
async fn world() -> World {
    let (url, open) = slow_navidrome().await;
    let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some(url.clone())));
    let (sam, _) = accounts.signed_in("sam", false);
    let (ann, _) = accounts.signed_in("ann", false);
    let (lee, _) = accounts.signed_in("lee", false);
    let credentials = delune_navidrome::Credentials { username: "x".into(), password: "x".into() };
    let navidrome = delune_navidrome::Client::new(&url, credentials).ok();
    let app = AppState { navidrome, accounts, ..AppState::default() };
    let untrue = LibraryMatch {
        state: LibraryState::InLibrary,
        album: None,
        artist: None,
        year: None,
        tracks: vec![LibraryTrack { title: "Archangel".into(), track: None, disc: None, duration_secs: None }],
        quality_label: None,
        quality: None,
        navidrome_link: None,
    };
    crate::library::remember(&app, "Burial", "Untrue", untrue);
    let router = crate::router(app.clone());
    World { app, router, open, sam, ann, lee }
}

fn album(name: &str, track: &str) -> Value {
    json!({ "artist": "Burial", "album": name, "tracks": [{ "disc": 1, "position": 1, "title": track, "duration_secs": null }] })
}

impl World {
    /// Answers within a few seconds, or the test fails: nothing may wait on the lookups.
    async fn call(&self, method: &str, uri: &str, token: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let answer = tokio::time::timeout(Duration::from_secs(5), self.router.clone().oneshot(request))
            .await
            .unwrap_or_else(|_| panic!("{method} {uri} waited on the lookups"))
            .unwrap();
        let status = answer.status();
        let bytes = http_body_util::BodyExt::collect(answer.into_body()).await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    fn hunt(&self, album: &str) -> Hunt {
        self.app
            .hunts
            .snapshot()
            .into_iter()
            .find(|h| h.album == album)
            .unwrap_or_else(|| panic!("no hunt for {album}"))
    }

    /// Hunt for `album` once its lookup is over.
    async fn looked_up(&self, album: &str) -> Hunt {
        for _ in 0..250 {
            let hunt = self.hunt(album);
            if !hunt.looking_up {
                return hunt;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{album} was never looked up")
    }
}

#[tokio::test]
async fn a_batch_answers_before_its_albums_are_looked_up() {
    let w = world().await;
    let batch = json!([album("Untrue", "Archangel"), album("Kindred", "Kindred"), album("Rival Dealer", "Loner")]);
    let (status, body) = w.call("POST", "/api/v1/hunts/batch", &w.sam, batch).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "started": 3, "already": 0, "in_library": 0 }), "every album goes in at once");

    // What the library is known to have settles without waiting on Navidrome.
    let untrue = w.looked_up("Untrue").await;
    assert_eq!((untrue.status, untrue.message.as_deref()), (HuntStatus::Done, Some(IN_LIBRARY)));
    assert_eq!(crate::quotas::usage(&w.app, "sam").albums_today, 2, "an album the library had doesn't count");
    for name in ["Kindred", "Rival Dealer"] {
        let hunt = w.hunt(name);
        assert!(hunt.looking_up && hunt.status == HuntStatus::Searching, "{name} is still being looked up");
        assert_eq!(hunt.playlist, None);
    }

    w.open.send(true).unwrap();
    for name in ["Kindred", "Rival Dealer"] {
        let hunt = w.looked_up(name).await;
        assert_eq!(hunt.status, HuntStatus::Watching, "searched for once looked up (no Soulseek here)");
        assert_eq!(hunt.tracks.len(), 1);
    }
}

#[tokio::test]
async fn one_hunt_says_at_once_when_the_library_has_it_and_otherwise_starts() {
    let w = world().await;
    // An owned album is "already in your library", so it can be got anyway, even at the limit.
    w.app.accounts.set_person_quota("sam", delune_core::api::Quota { albums_per_day: Some(0), at_once: None });
    let (status, body) = w.call("POST", "/api/v1/hunts", &w.sam, album("Untrue", "Archangel")).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("in-library")));
    let (status, body) = w.call("POST", "/api/v1/hunts", &w.sam, album("Kindred", "Kindred")).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("quota")), "anything else needs room");
    w.app.accounts.set_person_quota("sam", delune_core::api::Quota { albums_per_day: None, at_once: None });

    // The library is slow to say: it starts anyway, and is looked up after.
    let (status, body) = w.call("POST", "/api/v1/hunts", &w.sam, album("Kindred", "Kindred")).await;
    assert_eq!((status, body["looking_up"].as_bool()), (StatusCode::CREATED, Some(true)));
    let (status, again) = w.call("POST", "/api/v1/hunts", &w.sam, album("Kindred", "Kindred")).await;
    assert_eq!((status, &again["id"]), (StatusCode::OK, &body["id"]), "already going");
    let mut anyway = album("Untrue", "Archangel");
    anyway["again"] = true.into();
    let (status, _) = w.call("POST", "/api/v1/hunts", &w.sam, anyway).await;
    assert_eq!(status, StatusCode::CREATED, "unless asked to get it anyway");
    assert!(w.hunt("Kindred").looking_up, "still waiting on the library");
    assert_eq!(crate::quotas::usage(&w.app, "sam").albums_today, 2);

    w.open.send(true).unwrap();
    assert_eq!(w.looked_up("Kindred").await.status, HuntStatus::Watching);
}

#[tokio::test]
async fn a_lookup_moves_only_its_owners_hunt_and_checks_their_rights_again() {
    let w = world().await;
    let (status, _) = w.call("POST", "/api/v1/hunts", &w.lee, album("Kindred", "Kindred")).await;
    assert_eq!(status, StatusCode::CREATED);
    let lees = w.hunt("Kindred");

    // Someone else's lookup never touches it, nor can they see it.
    let request: HuntRequest = serde_json::from_value(album("Kindred", "Kindred")).unwrap();
    assert_eq!(prepare(&w.app, "sam", &lees.id, request).await, Prepared::Skipped);
    assert_eq!(w.hunt("Kindred"), lees, "untouched");
    let (_, listed) = w.call("GET", "/api/v1/hunts", &w.ann, Value::Null).await;
    assert_eq!(listed, json!([]));

    // lee loses the right to download while it's looked up: nothing is searched for.
    w.app.accounts.set_person_permissions("lee", Permissions { download: false, ..Permissions::MEMBER });
    w.open.send(true).unwrap();
    let stopped = w.looked_up("Kindred").await;
    assert_eq!((stopped.status, stopped.message.as_deref()), (HuntStatus::Cancelled, Some(NOT_ALLOWED)));
    assert!(stopped.attempts.is_empty(), "never searched");
}

#[tokio::test]
async fn getting_a_saved_playlists_missing_albums_answers_at_once() {
    let w = world().await;
    let link: delune_core::api::ResolvedLink = serde_json::from_value(json!({
        "provider": "spotify", "kind": "playlist", "title": "Night bus", "artist": null, "album": null,
        "year": null, "query": "", "tracks": [
            { "title": "Kindred", "artist": "Burial", "album": "Kindred", "duration_secs": null },
            { "title": "Loner", "artist": "Burial", "album": "Rival Dealer", "duration_secs": null },
        ],
    }))
    .unwrap();
    let kept = |name: &str, song: &str| {
        let album = crate::mirrors::MirrorAlbum {
            artist: "Burial".into(),
            album: name.into(),
            year: None,
            cover: None,
            deezer_id: None,
            track_count: None,
        };
        (album, vec![song.to_owned()], false)
    };
    let albums = vec![kept("Kindred", "Kindred"), kept("Rival Dealer", "Loner")];
    let (mirror, _) = w.app.mirrors.keep("sam", "Spotify/Playlist/x", "https://x", &link, albums).unwrap();
    let uri = format!("/api/v1/playlists/saved/{}/get", mirror.id);

    let (status, _) = w.call("POST", &uri, &w.ann, json!({ "albums": [] })).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "only its owner gets it");
    assert!(w.app.hunts.snapshot().is_empty());

    let (status, body) = w.call("POST", &uri, &w.sam, json!({ "albums": [] })).await;
    assert_eq!(status, StatusCode::OK);
    let shown: Vec<&str> = body["albums"].as_array().unwrap().iter().map(|a| a["state"].as_str().unwrap()).collect();
    assert_eq!(shown, ["looking", "looking"]);
    for name in ["Kindred", "Rival Dealer"] {
        let hunt = w.hunt(name);
        assert!(hunt.looking_up, "{name} is looked up after the answer");
        assert_eq!((hunt.requested_by.as_str(), hunt.playlist.as_deref()), ("sam", Some("Night bus")));
    }
    w.open.send(true).unwrap();
    assert_eq!(w.looked_up("Rival Dealer").await.status, HuntStatus::Watching);
}
