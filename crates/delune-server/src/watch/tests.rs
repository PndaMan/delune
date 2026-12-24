//! What's watched, over HTTP: each person sees only their own new releases and concerts,
//! only people who may approve see or start upgrades, and nothing is looked up for
//! someone who didn't ask.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Query;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{
    Concerts, Explore as ExploreView, Hunt, HuntBatch, MinQuality, NotificationKind, Permissions, UpgradeAlbum,
    Upgrades,
};
use delune_core::{Codec, Quality};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::Watch;
use super::concerts::{self, Ticketmaster};
use super::releases::{self, Release};
use super::upgrades;
use crate::AppState;
use crate::accounts::Accounts;
use crate::explore::{Endpoints, Explore};

type Asked = Arc<Mutex<Vec<Vec<(String, String)>>>>;

const BURIAL: &str = "9ddce51c-2b75-4b3e-ac8c-1db09e7c89c6";

/// `2026-12-12` for Unix seconds.
fn ymd(secs: u64) -> String {
    jiff::Timestamp::from_second(i64::try_from(secs).unwrap()).unwrap().strftime("%Y-%m-%d").to_string()
}

/// Deezer and Ticketmaster stand-ins. Ticketmaster has a Burial concert, then (from the
/// third question on) a second one too.
async fn stand_in() -> (String, Asked) {
    let asked: Asked = Arc::default();
    let log = asked.clone();
    let router = axum::Router::new()
        // Burial on Deezer: Antidawn, and its deluxe edition.
        .route(
            "/artist/{id}/albums",
            get(|| async {
                let day = ymd(super::now() - 86_400);
                axum::Json(json!({ "data": [
                    { "id": 302_127, "title": "Antidawn", "record_type": "ep", "release_date": day,
                      "cover_xl": "https://cdn-images.dzcdn.net/images/cover/x/1000x1000.jpg" },
                    { "id": 302_128, "title": "Antidawn (Deluxe)", "record_type": "ep", "release_date": day },
                ] }))
            }),
        )
        // Burial on MusicBrainz: Antidawn, a remaster of Untrue, and a Bandcamp-only EP.
        .route(
            "/ws/2/artist",
            get(|| async { axum::Json(json!({ "artists": [{ "id": BURIAL, "name": "Burial", "score": 100 }] })) }),
        )
        .route(
            "/ws/2/release-group",
            get(|Query(q): Query<Vec<(String, String)>>| async move {
                assert!(q.iter().any(|(k, v)| k == "query" && v.starts_with(&format!("arid:{BURIAL} AND"))));
                let day = ymd(super::now() - 86_400);
                let credit = json!([{ "name": "Burial", "joinphrase": "", "artist": { "id": BURIAL, "name": "Burial" } }]);
                axum::Json(json!({ "release-groups": [
                    { "id": "0f0e0d0c-0000-4000-8000-000000000001", "title": "Antidawn", "primary-type": "EP",
                      "first-release-date": day, "artist-credit": credit },
                    { "id": "0f0e0d0c-0000-4000-8000-000000000002", "title": "Untrue (Remastered)", "primary-type": "Album",
                      "first-release-date": day, "artist-credit": credit },
                    { "id": "0f0e0d0c-0000-4000-8000-000000000003", "title": "Streetlands", "primary-type": "EP",
                      "first-release-date": day, "artist-credit": credit },
                    { "id": "0f0e0d0c-0000-4000-8000-000000000004", "title": "Best Of", "primary-type": "Album",
                      "secondary-types": ["Compilation"], "first-release-date": day, "artist-credit": credit },
                ] }))
            }),
        )
        .route(
            "/album/{id}/tracks",
            get(|| async { axum::Json(json!({ "data": [{ "title": "Strange Neighbour", "duration": 300 }] })) }),
        )
        .route(
            "/discovery/v2/events.json",
            get(move |Query(q): Query<Vec<(String, String)>>| {
                let log = log.clone();
                async move {
                    let times = {
                        let mut log = log.lock().unwrap();
                        log.push(q.clone());
                        log.len()
                    };
                    let event = |id: &str, date: &str| {
                        json!({
                            "id": id, "name": "Burial", "url": format!("https://www.ticketmaster.com/event/{id}"),
                            "dates": { "start": { "localDate": date, "localTime": "20:00:00" }, "status": { "code": "onsale" } },
                            "_embedded": {
                                "venues": [{ "name": "Warehouse 7", "city": { "name": "Testville" } }],
                                "attractions": [{ "name": "Burial" }]
                            }
                        })
                    };
                    let mut events = vec![event("A1", "2999-03-29")];
                    if times >= 3 {
                        events.push(event("B2", "2999-04-10"));
                    }
                    axum::Json(json!({ "_embedded": { "events": events } }))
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
    router: axum::Router,
    /// An admin.
    ada: String,
    /// A member.
    sam: String,
    asked: Asked,
}

async fn world(concerts: bool) -> World {
    let (url, asked) = stand_in().await;
    let db = Arc::new(crate::store::Database::in_memory());
    let endpoints = Endpoints {
        deezer: url.clone(),
        listenbrainz: url.clone(),
        listenbrainz_labs: url.clone(),
        musicbrainz: url.clone(),
    };
    let accounts = Arc::new(Accounts::in_memory(Some(url.clone())));
    let ticketmaster = concerts.then(|| Ticketmaster::new(&url, "SeCrEtKeY123"));
    let app = AppState {
        explore: Arc::new(Explore::with(&db, endpoints, None)),
        watch: Arc::new(Watch::with(&db, ticketmaster)),
        db,
        accounts: accounts.clone(),
        ..AppState::default()
    };
    let (ada, _) = accounts.signed_in("ada", true);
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

    async fn explore(&self, token: &str) -> ExploreView {
        let (status, body) = self.call("GET", "/api/v1/explore", token, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_value(body).unwrap()
    }
}

fn antidawn() -> Release {
    Release {
        deezer_id: Some(302_127),
        mbid: None,
        artist: "Burial".into(),
        title: "Antidawn".into(),
        date: "2026-12-12".into(),
        cover: Some("https://cdn-images.dzcdn.net/images/cover/x/1000x1000.jpg".into()),
    }
}

#[tokio::test]
async fn new_releases_are_your_own_and_get_hunts_them() {
    let w = world(false).await;
    releases::add_for_tests(&w.app, "ada", antidawn());

    let ada = w.explore(&w.ada).await;
    assert_eq!(ada.new_releases.len(), 1);
    let pick = &ada.new_releases[0];
    assert_eq!((pick.id.as_str(), pick.album.as_str()), ("release:302127", "Antidawn"));
    assert!(pick.cover.as_deref().is_some_and(|c| c.starts_with("/api/")), "covers come through delune");

    assert!(w.explore(&w.sam).await.new_releases.is_empty(), "none of ada's");
    for (method, uri) in
        [("GET", "/api/v1/explore/picks/release:302127"), ("POST", "/api/v1/explore/picks/release:302127/get")]
    {
        assert_eq!(w.call(method, uri, &w.sam, None).await.0, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    assert!(w.app.hunts.snapshot().is_empty(), "nothing started for sam");

    // A followed artist's album is wished for by itself; hunting it drops that wish.
    crate::automation::queue(
        &w.app,
        "Burial Antidawn".into(),
        Some(("Burial", "Antidawn")),
        None,
        "ada",
        MinQuality::Lossless,
        false,
        "Burial (followed)",
    );
    let (status, body) = w.call("POST", "/api/v1/explore/picks/release:302127/get", &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hunt: Hunt = serde_json::from_value(body["hunt"].clone()).unwrap();
    assert_eq!((hunt.artist.as_str(), hunt.album.as_str()), ("Burial", "Antidawn"));
    assert_eq!(hunt.requested_by, "ada");
    assert!(w.app.wishlist.snapshot().is_empty(), "not got twice");
    assert_eq!(w.explore(&w.ada).await.new_releases[0].state, Some(delune_core::api::PickState::Getting));
}

#[test]
fn only_recent_albums_and_eps_count_and_only_the_newest_push() {
    let today = crate::automation::release_timestamp("2026-12-17").unwrap();
    let album = |id: u64, kind: &str, date: &str| json!({ "id": id, "title": format!("T{id}"), "record_type": kind, "release_date": date });
    let found = releases::recent(
        "Burial",
        &[
            album(1, "album", "2026-12-16"),
            album(2, "ep", "2026-12-01"),
            album(3, "single", "2026-12-16"),
            album(4, "album", "2026-10-01"),
            album(5, "album", "2027-01-20"),
            album(6, "compile", "2026-12-16"),
        ],
        today,
    );
    let ids: Vec<u64> = found.iter().filter_map(|r| r.deezer_id).collect();
    assert_eq!(ids, [1, 2], "newest first; no singles, old, unreleased or compilations");
    assert!(releases::pushable(&found[0], today));
    assert!(!releases::pushable(&found[1], today), "two weeks old is shown, not pushed");
}

#[test]
fn release_pushes_stop_at_the_days_allowance() {
    let watch = Watch::default();
    let pushes = (0..5).filter(|_| watch.may_push("ada", NotificationKind::NewRelease)).count();
    assert_eq!(pushes, 3);
    assert!(watch.may_push("sam", NotificationKind::NewRelease), "each person has their own");
    assert!(watch.may_push("ada", NotificationKind::Concert), "and each kind");
    assert!(watch.may_push("ada", NotificationKind::ReviewReady), "other kinds aren't counted");
}

#[tokio::test]
async fn concerts_are_opt_in_per_person_and_pushed_only_when_new() {
    let w = world(true).await;
    w.app.automation.follow_for_tests("Burial", "ada");
    w.app.automation.follow_for_tests("Burial", "sam");

    // Nothing is looked up for anyone who set no city.
    concerts::check(&w.app, "sam").await;
    assert!(w.asked.lock().unwrap().is_empty());
    let (status, body) = w.call("GET", "/api/v1/concerts", &w.sam, None).await;
    assert_eq!(status, StatusCode::OK);
    let sam: Concerts = serde_json::from_value(body).unwrap();
    assert!(sam.available && sam.city.is_none() && sam.concerts.is_empty());

    let (status, _) = w.call("PUT", "/api/v1/concerts/city", &w.ada, Some(json!({ "city": "<script>" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = w.call("PUT", "/api/v1/concerts/city", &w.ada, Some(json!({ "city": "  Testville " }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["city"], "Testville");

    concerts::check(&w.app, "ada").await;
    let explore = w.explore(&w.ada).await;
    assert_eq!(explore.concert_city.as_deref(), Some("Testville"));
    assert_eq!(explore.concerts.len(), 1);
    let concert = &explore.concerts[0];
    assert_eq!((concert.artist.as_str(), concert.date.as_str()), ("Burial", "2999-03-29"));
    assert_eq!(concert.time.as_deref(), Some("20:00"));
    assert!(w.app.notifications.inbox("ada").items.is_empty(), "what's already announced isn't news");

    // Ada's city and concerts are hers alone.
    let sam: Concerts = serde_json::from_value(w.call("GET", "/api/v1/concerts", &w.sam, None).await.1).unwrap();
    assert!(sam.city.is_none() && sam.concerts.is_empty());
    let explore = w.explore(&w.sam).await;
    assert!(explore.concert_city.is_none() && explore.concerts.is_empty());

    // Each artist and city is asked about once a day, whoever wants it.
    concerts::check(&w.app, "ada").await;
    assert_eq!(w.asked.lock().unwrap().len(), 1);
    let asked = w.asked.lock().unwrap()[0].clone();
    assert!(
        asked.contains(&("city".into(), "Testville".into())) && asked.contains(&("keyword".into(), "Burial".into()))
    );
    assert!(asked.contains(&("apikey".into(), "SeCrEtKeY123".into())));

    // Turning it off forgets the city and what was found.
    let (status, body) = w.call("PUT", "/api/v1/concerts/city", &w.ada, Some(json!({ "city": null }))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["city"].is_null() && body["concerts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_newly_announced_concert_is_pushed() {
    let w = world(true).await;
    w.app.automation.follow_for_tests("Burial", "ada");
    w.call("PUT", "/api/v1/concerts/city", &w.ada, Some(json!({ "city": "Testville" }))).await;
    concerts::check(&w.app, "ada").await;
    // A day on, the cache has gone and Ticketmaster knows one more.
    concerts::forget_for_tests(&w.app);
    w.asked.lock().unwrap().push(Vec::new());
    concerts::check(&w.app, "ada").await;
    let inbox = w.app.notifications.inbox("ada");
    assert_eq!(inbox.items.len(), 1, "{:?}", inbox.items);
    let note = &inbox.items[0];
    assert_eq!(note.kind, NotificationKind::Concert);
    assert_eq!(note.title, "Burial live");
    let detail = format!("{}, Warehouse 7", concerts::short_date("2999-04-10"));
    assert_eq!(note.detail.as_deref(), Some(detail.as_str()));
    assert_eq!(note.link.as_deref(), Some("/artist/Burial"));
    assert!(w.app.notifications.inbox("sam").items.is_empty());
}

#[tokio::test]
async fn without_a_ticketmaster_key_concerts_stay_off() {
    let w = world(false).await;
    let (status, body) = w.call("GET", "/api/v1/concerts", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["available"], false);
    let (status, _) = w.call("PUT", "/api/v1/concerts/city", &w.ada, Some(json!({ "city": "Testville" }))).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[test]
fn concerts_are_the_artists_own_and_tickets_stay_on_the_sellers_site() {
    let found = json!({ "_embedded": { "events": [
        { "id": "ok", "url": "https://www.ticketmaster.nl/event/ok",
          "dates": { "start": { "localDate": "2999-01-02" } },
          "_embedded": { "attractions": [{ "name": "Burial" }, { "name": "Kode9" }], "venues": [{ "name": "Hall" }] } },
        { "id": "tribute", "url": "https://www.ticketmaster.com/x",
          "dates": { "start": { "localDate": "2999-01-02" } },
          "_embedded": { "attractions": [{ "name": "Burial Tribute Night" }] } },
        { "id": "off", "dates": { "start": { "localDate": "2999-01-02" }, "status": { "code": "cancelled" } },
          "_embedded": { "attractions": [{ "name": "Burial" }] } },
        { "id": "past", "dates": { "start": { "localDate": "2001-01-02" } },
          "_embedded": { "attractions": [{ "name": "Burial" }] } },
        { "id": "phish", "url": "https://evil.example/ticketmaster", "dates": { "start": { "localDate": "2999-01-03" } },
          "_embedded": { "attractions": [{ "name": "burial" }] } },
        { "id": "../x", "dates": { "start": { "localDate": "2999-01-03" } },
          "_embedded": { "attractions": [{ "name": "Burial" }] } }
    ] } });
    let concerts = concerts::read_events(&found, "Burial", "2026-12-17");
    let ids: Vec<&str> = concerts.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["tm:ok", "tm:phish"]);
    assert_eq!(concerts[0].tickets.as_deref(), Some("https://www.ticketmaster.nl/event/ok"));
    assert_eq!(concerts[0].venue.as_deref(), Some("Hall"));
    assert!(concerts[1].tickets.is_none(), "a link off the seller's site is dropped");

    assert_eq!(concerts::clean_city("  Den   Haag "), Some("Den Haag".into()));
    assert_eq!(concerts::clean_city("Saint-Étienne"), Some("Saint-Étienne".into()));
    assert_eq!(concerts::clean_city("x/../y"), None);
    assert_eq!(concerts::clean_city(&"a".repeat(61)), None);
    assert_eq!(concerts::short_date("2027-03-14"), "Sun 14 Mar");
    assert_eq!(concerts::short_date("2026-12-17"), "Thu 17 Dec");
}

#[test]
fn the_ticketmaster_key_is_never_printed() {
    let ticketmaster = Ticketmaster::new("https://app.ticketmaster.com", "SeCrEtKeY123");
    assert!(!format!("{ticketmaster:?}").contains("SeCrEtKeY123"));
    let watch = Watch::with(&Arc::new(crate::store::Database::in_memory()), Some(ticketmaster));
    assert!(!format!("{watch:?}").contains("SeCrEtKeY123"));
}

fn dummy() -> UpgradeAlbum {
    UpgradeAlbum {
        id: "al-dummy".into(),
        artist: "Portishead".into(),
        title: "Dummy".into(),
        year: Some(1994),
        cover: None,
        quality: "MP3 320".into(),
        lossy: true,
        target: MinQuality::Lossless,
        better: None,
    }
}

#[tokio::test]
async fn only_people_who_may_approve_see_or_start_upgrades() {
    let w = world(false).await;
    upgrades::add_for_tests(&w.app, dummy());

    for (method, uri) in [
        ("GET", "/api/v1/library/upgrades"),
        ("POST", "/api/v1/library/upgrades/al-dummy"),
        ("POST", "/api/v1/library/upgrades/all"),
    ] {
        assert_eq!(w.call(method, uri, &w.sam, None).await.0, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    // Approving alone isn't enough to start a hunt.
    w.app.accounts.set_person_permissions("sam", Permissions { approve: true, ..Permissions::NONE });
    assert_eq!(w.call("GET", "/api/v1/library/upgrades", &w.sam, None).await.0, StatusCode::OK);
    assert_eq!(w.call("POST", "/api/v1/library/upgrades/al-dummy", &w.sam, None).await.0, StatusCode::FORBIDDEN);
    assert!(w.app.hunts.snapshot().is_empty());

    let (status, body) = w.call("GET", "/api/v1/library/upgrades", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    let list: Upgrades = serde_json::from_value(body).unwrap();
    assert_eq!(list.albums, [dummy()]);

    let (status, body) = w.call("POST", "/api/v1/library/upgrades/al-dummy", &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hunt: Hunt = serde_json::from_value(body).unwrap();
    assert_eq!((hunt.artist.as_str(), hunt.album.as_str()), ("Portishead", "Dummy"));
    assert_eq!(hunt.min_quality, MinQuality::Lossless, "FLAC only");
    assert_eq!(w.call("POST", "/api/v1/library/upgrades/al-dummy", &w.ada, None).await.0, StatusCode::OK, "once");
    assert_eq!(w.call("POST", "/api/v1/library/upgrades/nope", &w.ada, None).await.0, StatusCode::NOT_FOUND);

    let (status, body) = w.call("POST", "/api/v1/library/upgrades/all", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    let batch: HuntBatch = serde_json::from_value(body).unwrap();
    assert_eq!((batch.started, batch.already), (0, 1));
}

#[test]
fn lossy_albums_are_upgraded_to_flac_and_cd_ones_only_when_hi_res_is_wanted() {
    let flac = |depth, rate| Quality {
        codec: Codec::Flac,
        bit_depth: Some(depth),
        sample_rate: Some(rate),
        bitrate_kbps: None,
        vbr: false,
    };
    let mp3 = Quality { codec: Codec::Mp3, bit_depth: None, sample_rate: None, bitrate_kbps: Some(320), vbr: false };
    assert_eq!(upgrades::assess(&[flac(16, 44_100), mp3], false), Some(("MP3 320".into(), true, MinQuality::Lossless)));
    assert_eq!(upgrades::assess(&[flac(16, 44_100)], false), None, "CD quality is fine unless hi-res is wanted");
    assert_eq!(upgrades::assess(&[flac(16, 44_100)], true), Some(("FLAC 16/44.1".into(), false, MinQuality::HiRes)));
    assert_eq!(upgrades::assess(&[flac(24, 96_000)], true), None);
    assert_eq!(upgrades::assess(&[], true), None, "nothing known, nothing claimed");
    assert!(upgrades::song_quality(Some("m4a"), Some(256), None, None).is_some_and(|q| !q.codec.is_lossless()));
}

fn release(mbid: Option<&str>, deezer: Option<u64>, artist: &str, title: &str, date: &str) -> Release {
    Release {
        deezer_id: deezer,
        mbid: mbid.map(str::to_owned),
        artist: artist.into(),
        title: title.into(),
        date: date.into(),
        cover: deezer.map(|id| format!("https://cdn-images.dzcdn.net/images/cover/{id}/1000x1000.jpg")),
    }
}

#[test]
fn musicbrainz_and_deezer_merge_by_release_but_never_across_editions() {
    use super::merge::{editions, merge, same_release};
    let mb =
        |title: &str, date: &str| release(Some("0f0e0d0c-0000-4000-8000-00000000000a"), None, "Burial", title, date);
    let dz = |title: &str, date: &str| release(None, Some(7), "Burial", title, date);

    assert!(same_release(&mb("Untrue", "2026-12-12"), &dz("Untrue", "2026-12-12")));
    assert!(same_release(&mb("Untrue", "2026-12-12"), &dz("UNTRUE!", "2026-12-20")), "case, punctuation, a week apart");
    assert!(
        same_release(&mb("Untrue (Deluxe)", "2026-12"), &dz("Untrue (Deluxe Edition)", "2026-12-12")),
        "same edition"
    );
    assert!(same_release(&mb("Untrue", "2026-12-12"), &release(None, Some(7), "The Burial", "Untrue", "2026-12-12")));

    assert!(!same_release(&mb("Untrue (Remastered)", "2026-12-12"), &dz("Untrue", "2026-12-12")), "remaster");
    assert!(!same_release(&mb("Untrue", "2026-12-12"), &dz("Untrue (Deluxe Edition)", "2026-12-12")), "deluxe");
    assert!(!same_release(&mb("Untrue (2026 Remaster)", "2026-12-12"), &dz("Untrue (Deluxe)", "2026-12-12")));
    assert!(!same_release(&mb("Untrue", "2026-12-12"), &dz("Untrue (Live)", "2026-12-12")), "live");
    assert!(!same_release(&mb("Untrue", "2026-01-12"), &dz("Untrue", "2026-12-12")), "a year apart");
    assert!(!same_release(&mb("Untrue", "2026-12"), &dz("Untrue", "2027-01-02")), "outside the month");
    assert!(!same_release(&mb("Untrue", "2026-12-12"), &release(None, Some(7), "Burial Hex", "Untrue", "2026-12-12")));
    assert!(editions("Untrue (Remastered 2026)").contains("remaster"));
    assert!(
        editions("Untrue (Deluxe Edition)") == editions("Untrue - Expanded"),
        "deluxe and expanded are one edition"
    );

    let merged = merge(
        vec![
            release(Some("0f0e0d0c-0000-4000-8000-000000000001"), None, "Burial", "Antidawn", "2026-12-12"),
            release(Some("0f0e0d0c-0000-4000-8000-000000000002"), None, "Burial", "Untrue (Remastered)", "2026-12-10"),
            release(Some("0f0e0d0c-0000-4000-8000-000000000003"), None, "Burial", "Streetlands", "2026-12"),
        ],
        vec![
            release(None, Some(1), "Burial", "Antidawn", "2026-12-13"),
            release(None, Some(2), "Burial", "Untrue", "2026-12-10"),
            release(None, Some(3), "Burial", "Antidawn (Deluxe)", "2026-12-13"),
        ],
    );
    let ids: Vec<(Option<&str>, Option<u64>)> =
        merged.iter().map(|r| (r.mbid.as_deref().map(|m| &m[34..]), r.deezer_id)).collect();
    assert_eq!(merged.len(), 5, "{ids:?}");
    let antidawn = merged.iter().find(|r| r.title == "Antidawn").unwrap();
    assert_eq!(antidawn.deezer_id, Some(1), "one release, both ids");
    assert!(antidawn.cover.is_some(), "with Deezer's cover");
    assert!(
        merged.iter().any(|r| r.deezer_id == Some(2) && r.mbid.is_none()),
        "the original stays apart from the remaster"
    );
    assert!(merged.iter().any(|r| r.deezer_id == Some(3) && r.mbid.is_none()), "and the deluxe from the plain one");
    assert!(merged.iter().any(|r| r.title == "Streetlands" && r.deezer_id.is_none()), "MusicBrainz alone");
    assert_eq!(merged[0].date, "2026-12-13", "newest first");
}

#[test]
fn musicbrainz_answers_keep_new_albums_and_eps_by_the_artist_only() {
    use super::musicbrainz::{is_mbid, query, read};
    assert!(is_mbid(BURIAL));
    assert!(!is_mbid("9ddce51c-2b75-4b3e-ac8c-1db09e7c89c6 OR x"));
    assert!(!is_mbid("9ddce51c_2b75_4b3e_ac8c_1db09e7c89c6"));
    assert_eq!(
        query(BURIAL, "2026-11-20"),
        format!("arid:{BURIAL} AND firstreleasedate:[2026-11-20 TO *] AND (primarytype:album OR primarytype:ep)")
    );
    let credit =
        |id: &str| json!([{ "name": "Burial", "joinphrase": " & ", "artist": { "id": id } }, { "name": "Four Tet" }]);
    let found = json!({ "release-groups": [
        { "id": "0f0e0d0c-0000-4000-8000-000000000001", "title": " Antidawn ", "primary-type": "EP", "first-release-date": "2026-12-12", "artist-credit": credit(BURIAL) },
        { "id": "0f0e0d0c-0000-4000-8000-000000000002", "title": "Single", "primary-type": "Single", "first-release-date": "2026-12-12", "artist-credit": credit(BURIAL) },
        { "id": "0f0e0d0c-0000-4000-8000-000000000003", "title": "Hits", "primary-type": "Album", "secondary-types": ["Compilation"], "first-release-date": "2026-12-12", "artist-credit": credit(BURIAL) },
        { "id": "0f0e0d0c-0000-4000-8000-000000000004", "title": "Someone else's", "primary-type": "Album", "first-release-date": "2026-12-12", "artist-credit": credit("0f0e0d0c-0000-4000-8000-0000000000ff") },
        { "id": "not an id", "title": "Bad", "primary-type": "Album", "first-release-date": "2026-12-12", "artist-credit": credit(BURIAL) },
        { "id": "0f0e0d0c-0000-4000-8000-000000000005", "title": "Live at Home", "primary-type": "Album", "secondary-types": ["Live"], "first-release-date": "2026-12", "artist-credit": credit(BURIAL) },
    ] });
    let read = read(&found, "Burial", BURIAL);
    let titles: Vec<&str> = read.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Antidawn", "Live at Home"]);
    assert_eq!(read[0].artist, "Burial & Four Tet");
    let today = crate::automation::release_timestamp("2026-12-13").unwrap();
    assert!(releases::pushable(&read[0], today));
    assert!(!releases::pushable(&read[1], today), "a month alone isn't pushed: it could be weeks old");
    assert!(releases::in_window("2026-12", today) && !releases::in_window("2026-10-01", today));
    assert!(!releases::in_window("2027-01-02", today), "not out yet");
    assert_eq!(releases::window_start(today), "2026-11-13");
}

#[test]
fn the_musicbrainz_limiter_spaces_requests_and_stops_at_the_days_allowance() {
    use std::time::{Duration, Instant};

    use super::musicbrainz::{Limiter, Spent};
    let limiter = Limiter::new(Duration::from_secs(1), 3);
    let start = Instant::now();
    let day = 20_000 * 86_400;
    assert_eq!(limiter.book(day, start), Ok(Duration::ZERO));
    assert_eq!(limiter.book(day, start), Ok(Duration::from_secs(1)), "a second after the first");
    assert_eq!(limiter.book(day, start + Duration::from_millis(500)), Ok(Duration::from_millis(1500)), "in line");
    assert_eq!(limiter.book(day + 60, start + Duration::from_secs(10)), Err(Spent), "three a day");
    assert_eq!(
        limiter.book(day + 86_400, start + Duration::from_secs(20)),
        Ok(Duration::ZERO),
        "a new day, a new allowance"
    );
}

#[tokio::test]
async fn out_now_merges_musicbrainz_with_deezer_and_gets_a_musicbrainz_only_release() {
    let w = world(false).await;
    w.app.automation.follow_for_tests("Burial", "ada");
    releases::check(&w.app, "ada").await;

    let ada = w.explore(&w.ada).await;
    let mut got: Vec<(String, String)> = ada.new_releases.iter().map(|p| (p.id.clone(), p.album.clone())).collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("release:302127".to_owned(), "Antidawn".to_owned()),
            ("release:302128".to_owned(), "Antidawn (Deluxe)".to_owned()),
            ("release:mb:0f0e0d0c-0000-4000-8000-000000000002".to_owned(), "Untrue (Remastered)".to_owned()),
            ("release:mb:0f0e0d0c-0000-4000-8000-000000000003".to_owned(), "Streetlands".to_owned()),
        ],
        "Antidawn once, its deluxe apart, MusicBrainz's own, no compilation"
    );
    assert!(ada.new_releases.iter().all(|p| p.cover.as_deref().is_some_and(|c| c.starts_with("/api/"))));
    let pushed: Vec<String> = w.app.notifications.inbox("ada").items.iter().filter_map(|n| n.pick.clone()).collect();
    assert_eq!(pushed.len(), 4, "each told about once: {pushed:?}");

    // A second look tells nothing again.
    releases::check(&w.app, "ada").await;
    assert_eq!(w.app.notifications.inbox("ada").items.len(), 4);

    // Not sam's, and Get works for one only MusicBrainz knows.
    let uri = "/api/v1/explore/picks/release:mb:0f0e0d0c-0000-4000-8000-000000000003/get";
    assert_eq!(w.call("POST", uri, &w.sam, None).await.0, StatusCode::NOT_FOUND);
    let (status, body) = w.call("POST", uri, &w.ada, None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hunt: Hunt = serde_json::from_value(body["hunt"].clone()).unwrap();
    assert_eq!((hunt.artist.as_str(), hunt.album.as_str(), hunt.deezer_id), ("Burial", "Streetlands", None));
}

#[test]
fn a_release_answers_to_its_musicbrainz_id_once_deezer_has_it_too() {
    let app = AppState::default();
    releases::add_for_tests(
        &app,
        "ada",
        release(Some("0f0e0d0c-0000-4000-8000-000000000001"), Some(302_127), "Burial", "Antidawn", "2026-12-12"),
    );
    for id in ["release:302127", "release:mb:0f0e0d0c-0000-4000-8000-000000000001"] {
        assert_eq!(releases::pick(&app, "ada", id).map(|p| p.id), Some("release:302127".into()), "{id}");
    }
    assert!(releases::pick(&app, "sam", "release:302127").is_none());
    assert!(releases::pick(&app, "ada", "release:mb:0f0e0d0c-0000-4000-8000-000000000009").is_none());
}

fn upgrade(id: &str, lossy: bool, better: Option<&str>) -> UpgradeAlbum {
    UpgradeAlbum { id: id.into(), title: id.into(), lossy, better: better.map(str::to_owned), ..dummy() }
}

#[test]
fn looking_ahead_for_upgrades_is_bounded() {
    use std::collections::BTreeMap;

    use super::ahead::{AGAIN_AFTER, Ahead, FOUND_AGAIN_AFTER, PER_DAY, ROUND, due};
    let albums: BTreeMap<String, UpgradeAlbum> = (0..100)
        .map(|i| upgrade(&format!("al-{i:03}"), i % 2 == 0, None))
        .chain([upgrade("al-hunted", true, None)])
        .map(|a| (a.id.clone(), a))
        .collect();
    let mut ahead = Ahead::default();
    let day = 20_000 * 86_400;
    let hunting = |a: &UpgradeAlbum| a.id == "al-hunted";

    let first = due(&albums, &mut ahead, day, hunting);
    assert_eq!(first.len(), ROUND, "a few at a time");
    assert!(first.iter().all(|a| a.lossy), "lossy ones first");

    let mut looked: Vec<String> = first.iter().map(|a| a.id.clone()).collect();
    for round in 1..100 {
        let next = due(&albums, &mut ahead, day + round * 60, hunting);
        assert!(next.iter().all(|a| !looked.contains(&a.id)), "nothing twice in a day");
        looked.extend(next.into_iter().map(|a| a.id));
    }
    assert_eq!(looked.len(), PER_DAY as usize, "the day's allowance, and no more");
    assert!(!looked.contains(&"al-hunted".to_owned()), "an album being hunted is left alone");

    // The next day carries on with ones never looked at, before any looked at again.
    let tomorrow = due(&albums, &mut ahead, day + 86_400, hunting);
    assert_eq!(tomorrow.len(), ROUND);
    assert!(tomorrow.iter().all(|a| !looked.contains(&a.id)));

    // An album is looked at again after a week, or three days once a copy was found.
    let few: BTreeMap<String, UpgradeAlbum> =
        [upgrade("al-a", true, None), upgrade("al-b", true, Some("FLAC 16/44.1"))]
            .into_iter()
            .map(|a| (a.id.clone(), a))
            .collect();
    let mut ahead = Ahead::default();
    assert_eq!(due(&few, &mut ahead, day, |_| false).len(), 2);
    assert!(due(&few, &mut ahead, day + 86_400, |_| false).is_empty());
    let again: Vec<String> =
        due(&few, &mut ahead, day + FOUND_AGAIN_AFTER, |_| false).into_iter().map(|a| a.id).collect();
    assert_eq!(again, ["al-b"]);
    let again: Vec<String> = due(&few, &mut ahead, day + AGAIN_AFTER, |_| false).into_iter().map(|a| a.id).collect();
    assert_eq!(again, ["al-a", "al-b"], "the longest ago first");
}

#[tokio::test]
async fn upgrades_with_a_better_copy_found_come_first() {
    let w = world(false).await;
    upgrades::add_for_tests(&w.app, upgrade("al-a", true, None));
    upgrades::add_for_tests(&w.app, upgrade("al-b", false, Some("FLAC 24/96")));
    let (status, body) = w.call("GET", "/api/v1/library/upgrades", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    let list: Upgrades = serde_json::from_value(body).unwrap();
    let order: Vec<(&str, Option<&str>)> = list.albums.iter().map(|a| (a.id.as_str(), a.better.as_deref())).collect();
    assert_eq!(order, [("al-b", Some("FLAC 24/96")), ("al-a", None)]);
}

/// Navidrome holding `albums` albums, each one MP3.
async fn navidrome(albums: usize) -> delune_navidrome::Client {
    let subsonic = |mut body: Value| {
        body["status"] = json!("ok");
        body["version"] = json!("1.16.1");
        axum::Json(json!({ "subsonic-response": body }))
    };
    let router = axum::Router::new()
        .route(
            "/rest/getAlbumList2",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let number =
                    |key: &str| q.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
                let (from, size): (usize, usize) = (number("offset"), number("size"));
                let page: Vec<Value> = (from..albums.min(from + size))
                    .map(|n| json!({ "id": format!("al-{n}"), "name": format!("Album {n}"), "artist": "Marrowby" }))
                    .collect();
                subsonic(json!({ "albumList2": { "album": page } }))
            }),
        )
        .route(
            "/rest/getAlbum",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let id = q.iter().find(|(k, _)| k == "id").map(|(_, v)| v.clone()).unwrap_or_default();
                let song = json!({ "id": format!("{id}-1"), "title": "One", "suffix": "mp3", "bitRate": 320 });
                subsonic(json!({ "album": { "id": id, "name": id, "artist": "Marrowby", "song": [song] } }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let credentials = delune_navidrome::Credentials { username: "ada".into(), password: "x".into() };
    delune_navidrome::Client::new(&url, credentials).unwrap()
}

#[tokio::test]
async fn the_first_look_for_upgrades_says_how_far_it_has_got() {
    let mut w = world(false).await;
    w.app.navidrome = Some(navidrome(1_230).await);
    w.router = crate::router(w.app.clone());
    let progress = async || {
        let (_, body) = w.call("GET", "/api/v1/library/upgrades", &w.ada, None).await;
        let list: Upgrades = serde_json::from_value(body).unwrap();
        (list.albums.len(), list.progress.map(|p| (p.done, p.total)))
    };
    assert_eq!(progress().await, (0, None), "nothing known yet");
    upgrades::walk(&w.app).await;
    assert_eq!(progress().await, (100, Some((100, 1_230))), "the list is partial, and says so");
    for _ in 0..11 {
        upgrades::walk(&w.app).await;
    }
    assert_eq!(progress().await, (1_200, Some((1_200, 1_230))));
    upgrades::walk(&w.app).await;
    assert_eq!(progress().await, (1_230, None), "whole: nothing left to say");
}
