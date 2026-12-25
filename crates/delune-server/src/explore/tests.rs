//! Explore over HTTP, against a stand-in for Navidrome, Deezer, ListenBrainz and
//! MusicBrainz: a whole build, and that nobody can read or change someone else's.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, Query};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{Explore as ExploreView, ExploreReason, ExploreRowKind, ExploreStatus, Permissions, PickState};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::{Endpoints, Explore, NavidromeAccount, PlaySource};
use crate::AppState;
use crate::accounts::Accounts;

type Asked = Arc<Mutex<Vec<String>>>;

fn subsonic(body: &Value) -> axum::Json<Value> {
    let mut envelope = json!({ "status": "ok", "version": "1.16.1", "type": "navidrome", "openSubsonic": true });
    for (k, v) in body.as_object().unwrap() {
        envelope[k] = v.clone();
    }
    axum::Json(json!({ "subsonic-response": envelope }))
}

fn played(id: &str, artist: &str, artist_id: &str, name: &str, plays: u32) -> Value {
    json!({ "id": id, "name": name, "artist": artist, "artistId": artist_id, "playCount": plays,
            "played": "2026-12-10T10:00:00Z", "coverArt": format!("al-{id}") })
}

fn deezer_album(id: u64, title: &str, record_type: &str, fans: u64) -> Value {
    json!({ "id": id, "title": title, "record_type": record_type, "fans": fans, "release_date": "2015-05-01",
            "cover_xl": format!("https://cdn-images.dzcdn.net/images/cover/{id}/1000x1000.jpg") })
}

/// Everything Explore asks, in one server. Records the paths asked.
#[allow(clippy::too_many_lines, reason = "one route per outside call, with its fixtures")]
async fn stand_in(library: bool) -> (String, Asked) {
    let asked: Asked = Arc::default();
    let log = asked.clone();
    let router = axum::Router::new()
        .route(
            "/rest/getAlbumList2",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let kind = q.iter().find(|(k, _)| k == "type").map(|(_, v)| v.as_str()).unwrap_or_default();
                let offset = q.iter().find(|(k, _)| k == "offset").map_or("0", |(_, v)| v.as_str());
                let plays = vec![
                    played("nd-untrue", "Burial", "ar-burial", "Untrue", 50),
                    played("nd-kindred", "Burial", "ar-burial", "Kindred", 30),
                    played("nd-rounds", "Four Tet", "ar-fourtet", "Rounds", 40),
                    played("nd-love", "Four Tet", "ar-fourtet", "There Is Love in You", 20),
                ];
                let album = match (kind, offset) {
                    ("frequent", "0") => plays,
                    // The library as delune's own account sees it.
                    ("starred", "0") if library => {
                        let mut starred = plays[0].clone();
                        starred["starred"] = json!("2026-01-01T00:00:00Z");
                        vec![starred]
                    }
                    ("highest", "0") if library => vec![plays[2].clone()],
                    ("newest", "0") if library => plays,
                    ("alphabeticalByName", "0") => {
                        let mut all = plays;
                        all.push(json!({ "id": "nd-motf", "name": "Memories of the Future", "artist": "Kode9" }));
                        all
                    }
                    _ => Vec::new(),
                };
                subsonic(&json!({ "albumList2": { "album": album } }))
            }),
        )
        .route(
            "/rest/getArtist",
            get(|Query(q): Query<Vec<(String, String)>>| async move {
                let id = q.iter().find(|(k, _)| k == "id").map(|(_, v)| v.clone()).unwrap_or_default();
                let mbid = (id == "ar-burial").then_some("mb-burial");
                subsonic(&json!({ "artist": { "id": id, "name": "?", "musicBrainzId": mbid } }))
            }),
        )
        .route(
            "/ws/2/artist",
            get(|| async { axum::Json(json!({ "artists": [{ "id": "mb-fourtet", "name": "Four Tet", "score": 100 }] })) }),
        )
        .route(
            "/similar-artists/json",
            get(|Query(q): Query<Vec<(String, String)>>| async move {
                let mbid = q.iter().find(|(k, _)| k == "artist_mbids").map(|(_, v)| v.as_str()).unwrap_or_default();
                axum::Json(match mbid {
                    "mb-burial" => json!([
                        { "artist_mbid": "mb-kode9", "name": "Kode9", "score": 200 },
                        { "artist_mbid": "mb-zomby", "name": "Zomby", "score": 100 }
                    ]),
                    "mb-fourtet" => json!([{ "data": [
                        { "artist_mbid": "mb-fp", "name": "Floating Points", "score": 50 },
                        { "artist_mbid": "mb-kode9", "name": "Kode9", "score": 40 }
                    ] }]),
                    _ => json!([]),
                })
            }),
        )
        .route(
            "/search/artist",
            get(|Query(q): Query<Vec<(String, String)>>| async move {
                let name = q.iter().find(|(k, _)| k == "q").map(|(_, v)| v.clone()).unwrap_or_default();
                let id = match name.as_str() {
                    "Burial" => 1,
                    "Four Tet" => 2,
                    "Kode9" => 3,
                    "Zomby" => 4,
                    "Floating Points" => 5,
                    "Caribou" => 6,
                    _ => return axum::Json(json!({ "data": [] })),
                };
                axum::Json(json!({ "data": [{ "id": id, "name": name, "nb_fan": 1000 }] }))
            }),
        )
        .route(
            "/artist/{id}/related",
            get(|Path(id): Path<u64>| async move {
                let artist = |id: u64, name: &str| json!({ "id": id, "name": name, "nb_fan": 5000 });
                axum::Json(match id {
                    1 => json!({ "data": [artist(3, "Kode9"), artist(4, "Zomby"), artist(6, "Caribou")] }),
                    2 => json!({ "data": [artist(5, "Floating Points"), artist(6, "Caribou")] }),
                    _ => json!({ "data": [] }),
                })
            }),
        )
        .route(
            "/artist/{id}/albums",
            get(|Path(id): Path<u64>| async move {
                axum::Json(json!({ "data": match id {
                    1 => vec![deezer_album(101, "Untrue", "album", 900), deezer_album(102, "Rival Dealer", "ep", 800), deezer_album(103, "Burial", "album", 700)],
                    2 => vec![deezer_album(201, "Rounds", "album", 900), deezer_album(202, "Pink", "album", 500), deezer_album(203, "New Energy", "album", 400)],
                    3 => vec![deezer_album(301, "Memories of the Future", "album", 900), deezer_album(302, "Nothing", "album", 500), deezer_album(303, "Black Sun", "album", 400), deezer_album(304, "Live at Fabric", "album", 300)],
                    4 => vec![deezer_album(401, "Dedication", "album", 900)],
                    5 => vec![deezer_album(501, "Elaenia", "album", 900), deezer_album(502, "Crush", "album", 800), deezer_album(503, "Cascade", "album", 700)],
                    6 => vec![deezer_album(601, "Swim", "album", 900)],
                    _ => vec![],
                } }))
            }),
        )
        .route(
            "/chart/0/albums",
            get(|| async {
                let album = |id: u64, title: &str| {
                    let mut a = deezer_album(id, title, "album", 100);
                    a["artist"] = json!({ "name": format!("Chart Artist {id}") });
                    a
                };
                axum::Json(json!({ "data": (900..906).map(|id| album(id, &format!("Chart {id}"))).collect::<Vec<_>>() }))
            }),
        )
        .route(
            "/album/{id}",
            get(|Path(id): Path<u64>| async move {
                axum::Json(json!({ "id": id, "nb_tracks": 9, "duration": 2400, "record_type": "album" }))
            }),
        )
        .route(
            "/album/{id}/tracks",
            get(|| async {
                axum::Json(json!({ "data": [
                    { "title": "One", "duration": 200, "track_position": 1, "disk_number": 1 },
                    { "title": "Two", "duration": 300, "track_position": 2, "disk_number": 1 }
                ] }))
            }),
        )
        .layer(axum::middleware::from_fn(move |request: axum::extract::Request, next: axum::middleware::Next| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(request.uri().path().to_owned());
                next.run(request).await
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, asked)
}

struct World {
    app: AppState,
    router: axum::Router,
    /// Has plays: the Navidrome account in the config.
    ada: String,
    /// Signed in, but delune can't see his plays.
    sam: String,
    asked: Asked,
}

/// Plays for the account in the config; anyone else's key is gone, so signing in
/// again would help them.
#[derive(Debug)]
struct KeyGone(NavidromeAccount);

impl PlaySource for KeyGone {
    fn serves(&self, username: &str) -> bool {
        self.0.serves(username)
    }

    fn sign_in_helps(&self, username: &str) -> bool {
        !self.0.serves(username)
    }

    fn people(&self) -> Vec<String> {
        self.0.people()
    }

    fn albums_for<'a>(&'a self, username: &'a str) -> super::sources::Plays<'a> {
        self.0.albums_for(username)
    }
}

async fn world() -> World {
    world_with(false, false).await
}

/// `library`: delune's Navidrome account has starred, rated and new albums.
/// `key_gone`: signing in again would let delune see sam's plays.
async fn world_with(library: bool, key_gone: bool) -> World {
    let (url, asked) = stand_in(library).await;
    let credentials = delune_navidrome::Credentials { username: "ada".into(), password: "x".into() };
    let navidrome = delune_navidrome::Client::new(&url, credentials).unwrap();
    let account = NavidromeAccount { client: navidrome.clone(), username: "ada".into() };
    let plays: Arc<dyn PlaySource> = if key_gone { Arc::new(KeyGone(account)) } else { Arc::new(account) };
    let db = Arc::new(crate::store::Database::in_memory());
    let endpoints = Endpoints {
        deezer: url.clone(),
        listenbrainz: url.clone(),
        listenbrainz_labs: url.clone(),
        musicbrainz: url.clone(),
    };
    let accounts = Arc::new(Accounts::in_memory(Some(url)));
    let app = AppState {
        explore: Arc::new(Explore::with(&db, endpoints, Some(plays))),
        db,
        accounts: accounts.clone(),
        navidrome: Some(navidrome),
        ..AppState::default()
    };
    let (ada, _) = accounts.signed_in("ada", false);
    let (sam, _) = accounts.signed_in("sam", false);
    World { router: crate::router(app.clone()), app, ada, sam, asked }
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
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    /// `token`'s Explore once no build is going.
    async fn built(&self, token: &str) -> ExploreView {
        for _ in 0..600 {
            let (status, body) = self.call("GET", "/api/v1/explore", token, None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let view: ExploreView = serde_json::from_value(body).unwrap();
            if view.status != ExploreStatus::Building {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the build never finished");
    }

    /// `username`'s Explore once no build is going, whatever its status.
    async fn settled(&self, token: &str, username: &str) -> ExploreView {
        for _ in 0..600 {
            let (status, body) = self.call("GET", "/api/v1/explore", token, None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let view: ExploreView = serde_json::from_value(body).unwrap();
            if view.status != ExploreStatus::Building && !self.app.explore.is_building_for_tests(username) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the build never finished");
    }

    fn permit(&self, username: &str, permissions: Permissions) {
        self.app.accounts.set_person_permissions(username, permissions);
    }
}

fn all_picks(view: &ExploreView) -> Vec<&delune_core::api::Pick> {
    view.hero.iter().chain(view.rows.iter().flat_map(|r| r.picks.iter())).collect()
}

#[tokio::test]
async fn a_build_suggests_new_studio_albums_by_trusted_similar_artists() {
    let w = world().await;
    let mut changes = w.app.changes.subscribe();
    let view = w.built(&w.ada).await;
    assert_eq!(view.status, ExploreStatus::Ready);
    assert!(view.generated_at > 0);

    let titles: Vec<&str> = all_picks(&view).iter().map(|p| p.album.as_str()).collect();
    for owned in ["Memories of the Future", "Untrue", "Rounds"] {
        assert!(!titles.contains(&owned), "{owned} is in the library: {titles:?}");
    }
    assert!(!titles.contains(&"Live at Fabric"), "live albums are left out");
    assert!(!titles.contains(&"Rival Dealer"), "EPs are left out");
    assert!(!titles.contains(&"Swim"), "Caribou only came from one weak source");
    assert!(titles.contains(&"Elaenia") && titles.contains(&"Nothing") && titles.contains(&"Dedication"), "{titles:?}");
    let floating = all_picks(&view).iter().filter(|p| p.artist == "Floating Points").count();
    assert_eq!(floating, 2, "two per artist at most");

    let hero = view.hero.as_ref().expect("a hero");
    assert!(hero.id.starts_with("deezer:") && hero.tracks == Some(9));
    for pick in all_picks(&view) {
        let cover = pick.cover.as_deref().unwrap_or_default();
        assert!(cover.starts_with("/api/v1/artwork/image?src=https%3A%2F%2Fcdn-images.dzcdn.net"), "{cover}");
    }
    assert!(!hero.because.is_empty());
    let because: Vec<_> = view.rows.iter().filter(|r| r.kind == ExploreRowKind::Because).collect();
    assert!(!because.is_empty());
    assert!(because.iter().all(|r| r.seed.is_some() && r.picks.len() >= 2));
    let more: Vec<&str> = view
        .rows
        .iter()
        .filter(|r| r.kind == ExploreRowKind::MoreFrom)
        .flat_map(|r| r.picks.iter().map(|p| p.album.as_str()))
        .collect();
    assert!(more.contains(&"Pink") && more.contains(&"Burial"), "{more:?}");
    assert_eq!(view.seeds.len(), 4);
    assert_eq!(view.seeds[0].album, "Untrue");
    assert_eq!(view.seeds[0].cover.as_deref(), Some("/api/v1/library/cover/al-nd-untrue"));

    let mut heard = false;
    while let Ok(topic) = changes.try_recv() {
        heard |= topic == crate::events::Topic::Explore;
    }
    assert!(heard, "clients are told");

    // The second build asks nothing new of the outside services: answers are kept.
    let outside = |asked: &Asked| asked.lock().unwrap().iter().filter(|p| !p.starts_with("/rest/")).count();
    let before = outside(&w.asked);
    assert_eq!(w.call("POST", "/api/v1/explore/refresh", &w.ada, None).await.0, StatusCode::ACCEPTED);
    let again = w.built(&w.ada).await;
    assert_eq!(outside(&w.asked), before);
    assert_eq!(all_picks(&again).len(), all_picks(&view).len());
    assert_eq!(
        w.call("POST", "/api/v1/explore/refresh", &w.ada, None).await.0,
        StatusCode::TOO_MANY_REQUESTS,
        "once every ten minutes"
    );
}

#[tokio::test]
async fn nobody_can_read_or_change_someone_elses_explore() {
    let w = world().await;
    let ada = w.built(&w.ada).await;
    let pick = ada.hero.clone().unwrap();
    let seed = ada.seeds[0].key.clone();

    let (status, body) = w.call("GET", "/api/v1/explore", &w.sam, None).await;
    assert_eq!(status, StatusCode::OK);
    let _: ExploreView = serde_json::from_value(body).unwrap();
    let sam = w.settled(&w.sam, "sam").await;
    assert_eq!(sam.status, ExploreStatus::NotEnough, "an empty library leaves Explore empty");
    assert!(sam.from_library);
    assert!(sam.hero.is_none() && sam.rows.is_empty() && sam.seeds.is_empty(), "none of ada's");

    let pick_uri = format!("/api/v1/explore/picks/{}", pick.id);
    for (method, uri, body) in [
        ("GET", pick_uri.clone(), None),
        ("POST", format!("{pick_uri}/dismiss"), None),
        ("POST", format!("{pick_uri}/undismiss"), None),
        ("POST", format!("{pick_uri}/get"), None),
        ("PUT", format!("/api/v1/explore/seeds/{seed}"), Some(json!({ "left_out": true }))),
    ] {
        let (status, _) = w.call(method, &uri, &w.sam, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    assert!(w.app.hunts.snapshot().is_empty() && w.app.requests.snapshot().is_empty(), "nothing started");

    let after = w.built(&w.ada).await;
    assert_eq!(after.hero.as_ref().map(|h| &h.id), Some(&pick.id), "ada's pick is untouched");
    assert!(!after.seeds[0].left_out);
    assert_eq!(w.call("GET", &pick_uri, &w.ada, None).await.0, StatusCode::OK);

    // Someone who may neither search nor request can't use Explore at all.
    w.permit("sam", Permissions::NONE);
    assert_eq!(w.call("GET", "/api/v1/explore", &w.sam, None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn dismissing_takes_a_pick_away_for_good_until_taken_back() {
    let w = world().await;
    let view = w.built(&w.ada).await;
    let hero = view.hero.clone().unwrap();
    let uri = format!("/api/v1/explore/picks/{}", hero.id);
    assert_eq!(w.call("POST", &format!("{uri}/dismiss"), &w.ada, None).await.0, StatusCode::NO_CONTENT);
    let now = w.built(&w.ada).await;
    assert!(all_picks(&now).iter().all(|p| p.id != hero.id));
    assert!(now.hero.is_some(), "another pick takes the hero's place");
    assert_eq!(w.call("GET", &uri, &w.ada, None).await.0, StatusCode::NOT_FOUND);

    let saved = w.app.explore.get("ada");
    assert_eq!(saved.dismissed.len(), 1);
    assert!(!saved.dismissed[0].seeds.is_empty(), "the seeds it came from are remembered");

    super::rebuild(&w.app, "ada");
    let rebuilt = w.built(&w.ada).await;
    assert!(all_picks(&rebuilt).iter().all(|p| p.id != hero.id), "still gone after a rebuild");

    assert_eq!(w.call("POST", &format!("{uri}/undismiss"), &w.ada, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(w.call("POST", &format!("{uri}/undismiss"), &w.ada, None).await.0, StatusCode::NOT_FOUND);
    super::rebuild(&w.app, "ada");
    let back = w.built(&w.ada).await;
    assert!(all_picks(&back).iter().any(|p| p.id == hero.id), "back after the next build");
}

#[tokio::test]
async fn leaving_a_seed_out_rebuilds_without_it() {
    let w = world().await;
    w.built(&w.ada).await;
    let (status, seed) =
        w.call("PUT", "/api/v1/explore/seeds/nd-untrue", &w.ada, Some(json!({ "left_out": true }))).await;
    assert_eq!((status, seed["left_out"].as_bool()), (StatusCode::OK, Some(true)));
    let view = w.built(&w.ada).await;
    assert!(view.seeds.iter().any(|s| s.key == "nd-untrue" && s.left_out), "still listed, to put back");
    assert!(all_picks(&view).iter().all(|p| !p.because.contains(&"Untrue".to_owned())));
}

#[tokio::test]
async fn getting_a_pick_hunts_it_or_requests_it() {
    let w = world().await;
    let view = w.built(&w.ada).await;
    let picks = all_picks(&view);
    let (first, second) = (picks[0].clone(), picks[1].clone());

    // Only allowed to ask: a request is filed.
    w.permit("ada", Permissions { search: true, request: true, ..Permissions::NONE });
    let (status, got) = w.call("POST", &format!("/api/v1/explore/picks/{}/get", first.id), &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    assert!(got["hunt"].is_null());
    assert_eq!(got["request"]["title"].as_str(), Some(first.album.as_str()));
    assert_eq!(got["request"]["cover"].as_str(), first.cover.as_deref(), "the cover delune serves");
    assert!(w.app.hunts.snapshot().is_empty());

    // Allowed to download: a hunt starts, from the Deezer album and its tracklist.
    w.permit("ada", Permissions::MEMBER);
    let (status, got) = w.call("POST", &format!("/api/v1/explore/picks/{}/get", second.id), &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    assert_eq!(got["hunt"]["deezer_id"].as_u64(), second.deezer_album);
    assert_eq!(got["hunt"]["tracks"].as_array().map(Vec::len), Some(2));
    let (status, _) = w.call("POST", &format!("/api/v1/explore/picks/{}/get", second.id), &w.ada, None).await;
    assert_eq!(status, StatusCode::OK, "the same hunt, not a second");

    let view = w.built(&w.ada).await;
    let state = |id: &str| all_picks(&view).iter().find(|p| p.id == id).and_then(|p| p.state);
    assert_eq!(state(&first.id), Some(PickState::Requested));
    assert_eq!(state(&second.id), Some(PickState::Getting));

    // At the next build both drop out.
    super::rebuild(&w.app, "ada");
    let next = w.built(&w.ada).await;
    assert!(all_picks(&next).iter().all(|p| p.id != first.id && p.id != second.id));
}

#[tokio::test]
async fn a_pick_the_library_already_has_is_got_again_only_when_asked() {
    use delune_core::api::{LibraryMatch, LibraryState, LibraryTrack};
    let w = world().await;
    let view = w.built(&w.ada).await;
    let pick = all_picks(&view)[1].clone();
    let flac = delune_core::Quality::lossless(delune_core::Codec::Flac, 16, 44_100);
    let had = LibraryMatch {
        state: LibraryState::InLibrary,
        album: Some(pick.album.clone()),
        artist: Some(pick.artist.clone()),
        year: None,
        tracks: ["One", "Two"]
            .iter()
            .map(|t| LibraryTrack { title: (*t).into(), track: None, disc: None, duration_secs: None })
            .collect(),
        quality_label: Some(flac.to_string()),
        quality: Some(flac),
        navidrome_link: None,
    };
    crate::library::remember(&w.app, &pick.artist, &pick.album, had);
    w.permit("ada", Permissions::MEMBER);
    let uri = format!("/api/v1/explore/picks/{}/get", pick.id);
    let (status, got) = w.call("POST", &uri, &w.ada, None).await;
    assert_eq!((status, got["code"].as_str()), (StatusCode::CONFLICT, Some("in-library")), "{got}");
    let (status, got) = w.call("POST", &format!("{uri}?again=true"), &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
}

#[tokio::test]
async fn a_pick_shows_its_songs() {
    let w = world().await;
    let view = w.built(&w.ada).await;
    let id = view.hero.unwrap().id;
    let (status, detail) = w.call("GET", &format!("/api/v1/explore/picks/{id}"), &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["pick"]["id"].as_str(), Some(id.as_str()));
    assert_eq!(
        detail["songs"],
        json!([{ "title": "One", "duration_secs": 200 }, { "title": "Two", "duration_secs": 300 }])
    );
}

#[tokio::test]
async fn with_no_plays_the_library_seeds_the_picks() {
    let w = world_with(true, false).await;
    let sam = w.settled(&w.sam, "sam").await;
    assert_eq!(sam.status, ExploreStatus::Ready);
    assert!(sam.from_library);
    assert_eq!(sam.reason, Some(ExploreReason::NoKey));
    let keys: Vec<&str> = sam.seeds.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(&keys[..2], ["nd-untrue", "nd-rounds"], "starred first, then best rated: {keys:?}");
    assert!(sam.seeds.iter().all(|s| s.plays == 0));
    let titles: Vec<&str> = all_picks(&sam).iter().map(|p| p.album.as_str()).collect();
    assert!(titles.contains(&"Elaenia") && titles.contains(&"Dedication"), "the same pipeline: {titles:?}");
    for owned in ["Untrue", "Rounds", "Memories of the Future"] {
        assert!(!titles.contains(&owned), "the same filters: {owned} is in the library");
    }
    assert!(sam.rows.iter().any(|r| r.kind == ExploreRowKind::Because && r.seed.is_some()));

    // Someone whose plays delune sees gets picks from plays, not the library.
    let ada = w.built(&w.ada).await;
    assert!(!ada.from_library && ada.reason.is_none());
    assert_eq!(ada.seeds[0].plays, 50);
}

#[tokio::test]
async fn needing_to_sign_in_again_still_shows_library_picks() {
    let w = world_with(true, true).await;
    let sam = w.settled(&w.sam, "sam").await;
    assert_eq!(sam.status, ExploreStatus::NeedsSignIn);
    assert!(sam.from_library);
    assert!(sam.hero.is_some() && !sam.rows.is_empty(), "picks come along");
    let id = sam.hero.unwrap().id;
    assert_eq!(w.call("GET", &format!("/api/v1/explore/picks/{id}"), &w.sam, None).await.0, StatusCode::OK);
    assert_eq!(w.call("POST", "/api/v1/explore/refresh", &w.sam, None).await.0, StatusCode::ACCEPTED);
}

#[test]
fn delunes_own_account_with_few_plays_says_so() {
    let client = delune_navidrome::Client::new(
        "http://127.0.0.1:9",
        delune_navidrome::Credentials { username: "ada".into(), password: "x".into() },
    )
    .unwrap();
    let account = NavidromeAccount { client, username: "ada".into() };
    assert_eq!(account.reason("ada"), ExploreReason::OwnAccountNoPlays);
    assert_eq!(account.reason("sam"), ExploreReason::NoKey);
}

fn pick_with(cover: Option<&str>) -> delune_core::api::Pick {
    delune_core::api::Pick {
        id: "deezer:1".into(),
        artist: "Von Wegen Lisbeth".into(),
        album: "Grande".into(),
        year: None,
        cover: cover.map(str::to_owned),
        deezer_album: Some(1),
        because: Vec::new(),
        tracks: None,
        duration_secs: None,
        state: None,
    }
}

#[test]
fn a_deezer_cover_is_sent_through_delunes_proxy() {
    let raw = "https://cdn-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg";
    let served = super::served_cover(&pick_with(Some(raw)));
    assert_eq!(served, crate::artwork::proxy(raw));
    assert!(served.starts_with("/api/v1/artwork/image?src="), "{served}");
    // Already proxied (a pick saved by this version): unchanged.
    assert_eq!(super::served_cover(&pick_with(Some(&served))), served);
}

#[test]
fn a_pick_without_a_cover_gets_the_album_lookup() {
    let expected = crate::artwork::album_address(Some("Von Wegen Lisbeth"), "Grande");
    assert_eq!(super::served_cover(&pick_with(None)), expected);
    assert!(expected.starts_with("/api/v1/artwork/image?artist="), "{expected}");
}

#[test]
fn a_cover_on_any_other_host_is_never_passed_on() {
    let lookup = crate::artwork::album_address(Some("Von Wegen Lisbeth"), "Grande");
    for cover in [
        "https://evil.example/cover.jpg",
        "http://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg",
        "https://cdn-images.dzcdn.net.evil.example/cover.jpg",
        "/api/v1/artwork/image?src=https%3A%2F%2Fevil.example%2Fx.jpg",
        "//evil.example/cover.jpg",
        "javascript:alert(1)",
    ] {
        let served = super::served_cover(&pick_with(Some(cover)));
        assert_eq!(served, lookup, "{cover}");
        assert!(!served.contains("evil"), "{served}");
    }
}

#[tokio::test]
async fn shelves_build_behind_the_picks_and_open_as_pages() {
    let w = world().await;
    w.app.explore.shelves.set_on(true);
    w.built(&w.ada).await;
    let mut view = w.built(&w.ada).await;
    for _ in 0..600 {
        if !view.shelves.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        view = w.built(&w.ada).await;
    }
    let chart = view.shelves.iter().find(|s| s.id == "chart").expect("a chart shelf");
    assert_eq!(chart.title, "Charts");
    assert!(
        chart
            .items
            .iter()
            .all(|i| i.id.starts_with("deezer:") && i.cover.as_deref().is_some_and(|c| c.starts_with("/api/")))
    );
    let picks: Vec<&str> = all_picks(&view).iter().map(|p| p.id.as_str()).collect();
    for shelf in &view.shelves {
        assert!(shelf.items.iter().all(|i| !picks.contains(&i.id.as_str())), "never one of the picks");
    }
    // A shelf's album opens like a pick, for ada only.
    let id = &chart.items[0].id;
    assert_eq!(w.call("GET", &format!("/api/v1/explore/picks/{id}"), &w.ada, None).await.0, StatusCode::OK);
    assert_eq!(w.call("GET", &format!("/api/v1/explore/picks/{id}"), &w.sam, None).await.0, StatusCode::NOT_FOUND);
    // A "because" row keeps going as a page.
    let row = view.rows.iter().find_map(|r| r.seed.as_ref()).expect("a because row");
    let (status, page) = w.call("GET", &format!("/api/v1/explore/shelf/because:{}", row.key), &w.ada, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page["title"].as_str().unwrap().starts_with("Because you play"));
    let (status, _) = w.call("GET", &format!("/api/v1/explore/shelf/because:{}", row.key), &w.sam, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

fn a_pick(album: &str) -> delune_core::api::Pick {
    delune_core::api::Pick {
        id: format!("deezer:{album}"),
        artist: "Bruckner".into(),
        album: album.into(),
        year: None,
        cover: None,
        deezer_album: None,
        because: Vec::new(),
        tracks: None,
        duration_secs: None,
        state: None,
    }
}

/// An album got since Explore was built leaves it: the next pick becomes the big one,
/// and a row with nothing left goes.
#[test]
fn picks_you_got_give_way_to_the_next() {
    use delune_core::api::ExploreRow;
    let row = |albums: &[&str]| ExploreRow {
        kind: ExploreRowKind::Because,
        seed: None,
        picks: albums.iter().map(|a| a_pick(a)).collect(),
    };
    let mut hero = Some(a_pick("Hier"));
    let mut rows = vec![row(&["Zerrissen"]), row(&["Lieder", "Hier"])];
    let mut new_releases = vec![a_pick("Zerrissen"), a_pick("Neu")];
    let got = |p: &delune_core::api::Pick| p.album == "Hier" || p.album == "Zerrissen";
    super::drop_got(&mut hero, &mut rows, &mut new_releases, got);
    assert_eq!(hero.map(|p| p.album).as_deref(), Some("Lieder"), "the next pick moves up");
    assert!(rows.is_empty(), "rows left empty go");
    assert_eq!(new_releases.iter().map(|p| p.album.as_str()).collect::<Vec<_>>(), ["Neu"]);
}

/// A shelf page's album after a restart: the server no longer remembers it by id, but
/// the app names it, so it still opens and can still be got, and nothing else answers.
#[tokio::test]
async fn a_forgotten_shelf_album_still_opens_by_name() {
    let w = world().await;
    w.built(&w.ada).await;
    let uri = "/api/v1/explore/picks/deezer:777001";
    assert_eq!(w.call("GET", uri, &w.ada, None).await.0, StatusCode::NOT_FOUND, "no name, no pick");
    let named = format!("{uri}?artist=Burial&album=Antidawn&year=2022");
    let (status, detail) = w.call("GET", &named, &w.ada, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["pick"]["album"].as_str(), Some("Antidawn"));
    assert_eq!(detail["pick"]["deezer_album"].as_u64(), Some(777_001));

    w.permit("ada", Permissions::MEMBER);
    let (status, got) =
        w.call("POST", &format!("{uri}/get?artist=Burial&album=Antidawn&year=2022"), &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    assert_eq!(got["hunt"]["deezer_id"].as_u64(), Some(777_001));
    assert_eq!(got["hunt"]["album"].as_str(), Some("Antidawn"));

    let (status, _) = w.call("POST", &format!("{uri}/dismiss?artist=Burial&album=Antidawn"), &w.ada, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Only Deezer ids, and only with both names.
    for bad in [
        "/api/v1/explore/picks/library:nd-untrue?artist=Burial&album=Untrue",
        "/api/v1/explore/picks/release:mb:x?artist=Burial&album=Untrue",
        "/api/v1/explore/picks/deezer:777002?artist=Burial",
        "/api/v1/explore/picks/deezer:777002?artist=%20&album=Antidawn",
    ] {
        assert_eq!(w.call("GET", bad, &w.ada, None).await.0, StatusCode::NOT_FOUND, "{bad}");
    }
}

#[test]
fn a_pick_hint_names_only_a_deezer_album() {
    let hint = |artist: &str, album: &str| super::PickHint {
        artist: Some(artist.into()),
        album: Some(album.into()),
        year: Some(2007),
    };
    let pick = hint(" Burial ", "Untrue").pick("deezer:42").expect("a pick");
    assert_eq!((pick.id.as_str(), pick.artist.as_str(), pick.deezer_album), ("deezer:42", "Burial", Some(42)));
    assert!(pick.cover.is_none(), "never a cover from the app");
    assert!(hint("Burial", "Untrue").pick("deezer:x").is_none());
    assert!(hint("Burial", "Untrue").pick("library:42").is_none());
    assert!(hint("", "Untrue").pick("deezer:42").is_none());
    assert!(hint("Burial", &"x".repeat(301)).pick("deezer:42").is_none());
    assert!(super::PickHint::default().pick("deezer:42").is_none());
}
