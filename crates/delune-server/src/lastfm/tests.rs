//! Last.fm: signatures, the scrobble rules, and links being each person's own.

use super::*;

#[test]
fn signatures_follow_the_lastfm_spec() {
    // `format` is left out; the rest sorted by name, then the secret.
    let params = [("token", "TOK"), ("method", "auth.getSession"), ("format", "json"), ("api_key", "KEY")];
    assert_eq!(sign(&params, "SECRET"), "0bf279e021f3a81b4553dd7e76cf72ad");
    // Values are signed as UTF-8.
    let params = [
        ("track", "Jóga"),
        ("artist", "Björk"),
        ("method", "track.updateNowPlaying"),
        ("api_key", "KEY"),
        ("sk", "SESS"),
    ];
    assert_eq!(sign(&params, "SECRET"), "d8cd48abd5d372ec5a0f1cfddfa05cd4");
}

#[test]
fn scrobbles_follow_the_lastfm_rules() {
    assert!(!counts(Some(30), 30), "30 seconds is too short");
    assert!(counts(Some(31), 16) && !counts(Some(31), 15), "half of a short song");
    assert!(counts(Some(200), 100) && !counts(Some(200), 99), "half");
    assert!(counts(Some(900), 240) && !counts(Some(900), 239), "or 4 minutes");
    assert!(!counts(None, 10_000), "not knowing the length, never");
}

fn play(song: &str, started: u64) -> Heard {
    let track =
        Track { artist: "Burial".into(), title: song.into(), album: Some("Untrue".into()), duration: Some(240) };
    Heard { song: song.into(), track, started }
}

#[test]
fn a_play_is_now_playing_then_scrobbled_once() {
    let mut playing = None;
    let sends = step(&mut playing, Some(play("archangel", 1000)), 1000);
    assert!(matches!(sends.as_slice(), [Tell::NowPlaying(t)] if t.title == "archangel"));
    assert!(step(&mut playing, Some(play("archangel", 1000)), 1119).is_empty(), "not half yet");
    // Navidrome rounds down to minutes: a later look that seems to start later is the same play.
    let sends = step(&mut playing, Some(play("archangel", 1060)), 1120);
    assert!(matches!(sends.as_slice(), [Tell::Scrobble(t, 1000)] if t.title == "archangel"));
    assert!(step(&mut playing, Some(play("archangel", 1060)), 1200).is_empty(), "only once");

    // Skipped before it counts: now playing, never scrobbled.
    let sends = step(&mut playing, Some(play("near-dark", 1240)), 1240);
    assert!(matches!(sends.as_slice(), [Tell::NowPlaying(_)]));
    let sends = step(&mut playing, Some(play("ghost-hardware", 1300)), 1300);
    assert!(matches!(sends.as_slice(), [Tell::NowPlaying(t)] if t.title == "ghost-hardware"));

    // Played again later: a new play.
    step(&mut playing, None, 1500);
    let sends = step(&mut playing, Some(play("ghost-hardware", 1600)), 1600);
    assert!(matches!(sends.as_slice(), [Tell::NowPlaying(_)]));
}

#[test]
fn keys_are_never_printed() {
    let api = Api::new("http://lastfm.invalid/2.0/", "KeY123", "SeCrEt456");
    let lastfm = Lastfm::with(None, &[7; 32], Some(api));
    assert!(lastfm.set("sam", "sam_fm", "SeSsIoN789"));
    let printed = format!("{lastfm:?}");
    assert!(!printed.contains("KeY123") && !printed.contains("SeCrEt456") && !printed.contains("SeSsIoN789"));
    assert!(!lastfm.stored_json().contains("SeSsIoN789"));
}

// Over HTTP, against stand-ins for Last.fm and Navidrome.

use std::sync::atomic::{AtomicU32, Ordering};

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt as _;
use serde_json::json;
use tower::ServiceExt as _;

use crate::accounts::Accounts;

const KEY: &str = "0123456789abcdef0123456789abcdef";
const SECRET: &str = "fedcba9876543210fedcba9876543210";

/// What the Last.fm stand-in saw and knows.
#[derive(Default)]
struct Fake {
    tokens: AtomicU32,
    /// Tokens someone approved on "last.fm", with whose account.
    approved: Mutex<HashMap<String, String>>,
    /// Signed calls: method and parameters.
    calls: Mutex<Vec<(String, HashMap<String, String>)>>,
}

/// A Last.fm stand-in that checks every signature.
async fn lastfm(fake: Arc<Fake>) -> String {
    fn answer(fake: &Fake, raw: &str) -> axum::Json<Value> {
        let params: Vec<(String, String)> = url::form_urlencoded::parse(raw.as_bytes()).into_owned().collect();
        let pairs: Vec<(&str, &str)> =
            params.iter().filter(|(k, _)| k != "api_sig").map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let map: HashMap<String, String> = params.iter().cloned().collect();
        if map.get("api_sig") != Some(&sign(&pairs, SECRET)) || map.get("api_key").map(String::as_str) != Some(KEY) {
            return axum::Json(json!({ "error": 13, "message": "Invalid method signature supplied" }));
        }
        let method = map.get("method").cloned().unwrap_or_default();
        lock(&fake.calls).push((method.clone(), map.clone()));
        axum::Json(match method.as_str() {
            "auth.getToken" => json!({ "token": format!("tok{}", fake.tokens.fetch_add(1, Ordering::Relaxed)) }),
            "auth.getSession" => {
                let token = map.get("token").cloned().unwrap_or_default();
                match lock(&fake.approved).get(&token) {
                    Some(name) => {
                        json!({ "session": { "name": name, "key": format!("SeSsIoN-{name}"), "subscriber": 0 } })
                    }
                    None => json!({ "error": 14, "message": "Unauthorized Token" }),
                }
            }
            _ => json!({}),
        })
    }
    let (get_fake, post_fake) = (fake.clone(), fake);
    let router = axum::Router::new().route(
        "/2.0/",
        axum::routing::get(move |axum::extract::RawQuery(q): axum::extract::RawQuery| {
            let fake = get_fake.clone();
            async move { answer(&fake, &q.unwrap_or_default()) }
        })
        .post(move |body: String| {
            let fake = post_fake.clone();
            async move { answer(&fake, &body) }
        }),
    );
    serve(router).await
}

async fn serve(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

struct World {
    app: AppState,
    sam: String,
    kim: String,
    alex: String,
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

    async fn linked(&self, token: &str) -> Option<String> {
        let (_, body, _) = self.call("GET", "/api/v1/session/lastfm", token, None).await;
        serde_json::from_value::<LastfmAccount>(body).unwrap().username
    }

    /// Connect, and return the state and Last.fm token it's for.
    async fn connect(&self, token: &str) -> (String, String) {
        let (status, body, _) = self.call("POST", "/api/v1/session/lastfm/connect", token, None).await;
        assert_eq!(status, StatusCode::OK);
        let url = url::Url::parse(body["url"].as_str().unwrap()).unwrap();
        assert!(url.as_str().starts_with(AUTH_PAGE));
        let lastfm_token = url.query_pairs().find(|(k, _)| k == "token").unwrap().1.into_owned();
        (body["state"].as_str().unwrap().to_owned(), lastfm_token)
    }

    async fn finish(&self, token: &str, state: &str) -> (StatusCode, Value, String) {
        self.call("POST", "/api/v1/session/lastfm/finish", token, Some(json!({ "state": state }))).await
    }
}

/// sam and kim are members, alex an admin.
fn world(api: Option<Api>, navidrome: Option<delune_navidrome::Client>) -> World {
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (sam, _) = accounts.signed_in("sam", false);
    let (kim, _) = accounts.signed_in("kim", false);
    let (alex, _) = accounts.signed_in("alex", true);
    let db = Arc::new(Database::in_memory());
    let lastfm = Lastfm::with(Some(db.clone()), &[9; 32], api).asking_every(Duration::ZERO);
    let app = AppState { accounts, db, navidrome, lastfm: Arc::new(lastfm), ..AppState::default() };
    World { app, sam, kim, alex }
}

#[tokio::test]
async fn without_a_server_key_lastfm_stays_hidden() {
    let world = world(None, None);
    let (status, body, _) = world.call("GET", "/api/v1/session/lastfm", &world.sam, None).await;
    assert_eq!((status, body["enabled"].as_bool()), (StatusCode::OK, Some(false)));
    let (status, _, _) = world.call("POST", "/api/v1/session/lastfm/connect", &world.sam, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn links_are_each_persons_own() {
    let fake = Arc::new(Fake::default());
    let url = lastfm(fake.clone()).await;
    let world = world(Some(Api::new(&format!("{url}/2.0/"), KEY, SECRET)), None);

    let (state, token) = world.connect(&world.sam).await;
    // Not approved on last.fm yet: keep waiting.
    let (status, _, _) = world.finish(&world.sam, &state).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    lock(&fake.approved).insert(token.clone(), "sam_fm".into());

    // kim can't finish sam's sign-in, even knowing its state, and it stays sam's.
    let (status, refused, _) = world.finish(&world.kim, &state).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("bad-state")));
    let (status, _, _) = world.finish(&world.alex, &state).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "nor can an admin");
    let (status, _, _) = world.finish(&world.sam, "not-a-state").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, linked, text) = world.finish(&world.sam, &state).await;
    assert_eq!((status, linked["username"].as_str()), (StatusCode::OK, Some("sam_fm")));
    assert!(!text.contains("SeSsIoN"), "the session key never goes back");
    let (status, _, _) = world.finish(&world.sam, &state).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a state works once");

    assert_eq!(world.linked(&world.sam).await.as_deref(), Some("sam_fm"));
    assert_eq!(world.linked(&world.kim).await, None, "kim doesn't see sam's link");
    assert_eq!(world.linked(&world.alex).await, None, "nor does an admin");
    let (_, _, text) = world.call("GET", "/api/v1/session/lastfm", &world.sam, None).await;
    assert!(!text.contains("SeSsIoN"));

    // The key is kept sealed, and only opens as sam's.
    let stored = world.app.lastfm.stored_json();
    assert!(stored.contains("sam_fm") && !stored.contains("SeSsIoN"));
    assert_eq!(world.app.lastfm.key_for_tests("sam").as_deref(), Some("SeSsIoN-sam_fm"));

    // kim linking theirs leaves sam's alone.
    let (state, token) = world.connect(&world.kim).await;
    lock(&fake.approved).insert(token, "kim_fm".into());
    world.finish(&world.kim, &state).await;
    assert_eq!(world.linked(&world.kim).await.as_deref(), Some("kim_fm"));
    assert_eq!(world.linked(&world.sam).await.as_deref(), Some("sam_fm"));

    // Unlinking is for yourself only.
    world.call("DELETE", "/api/v1/session/lastfm", &world.kim, None).await;
    assert_eq!(world.linked(&world.kim).await, None);
    assert_eq!(world.linked(&world.sam).await.as_deref(), Some("sam_fm"));

    // A sealed key moved to someone else's name doesn't open.
    world.app.lastfm.move_link_for_tests("sam", "kim");
    assert_eq!(world.app.lastfm.key_for_tests("kim"), None);
}

#[tokio::test]
async fn plays_in_navidrome_are_scrobbled() {
    let fake = Arc::new(Fake::default());
    let url = lastfm(fake.clone()).await;
    let navidrome = serve(axum::Router::new().route(
        "/rest/getNowPlaying",
        axum::routing::get(|| async {
            axum::Json(json!({ "subsonic-response": { "status": "ok", "version": "1.16.1", "nowPlaying": { "entry": [
                { "id": "s1", "title": "Archangel", "artist": "Burial", "album": "Untrue", "duration": 238,
                  "username": "sam", "minutesAgo": 3 },
                { "id": "s2", "title": "Hands", "artist": "Four Tet", "duration": 300, "username": "kim", "minutesAgo": 0 },
            ] } } }))
        }),
    ))
    .await;
    let client = delune_navidrome::Client::new(
        &navidrome,
        delune_navidrome::Credentials { username: "delune".into(), password: "pw".into() },
    )
    .unwrap();
    let world = world(Some(Api::new(&format!("{url}/2.0/"), KEY, SECRET)), Some(client));
    let (state, token) = world.connect(&world.sam).await;
    lock(&fake.approved).insert(token, "sam_fm".into());
    world.finish(&world.sam, &state).await;
    lock(&fake.calls).clear();

    tick(&world.app).await;
    tick(&world.app).await;
    let calls = lock(&fake.calls).clone();
    let methods: Vec<&str> = calls.iter().map(|(m, _)| m.as_str()).collect();
    // sam's song, three minutes in: now playing, then scrobbled, once. kim has no link.
    assert_eq!(methods, ["track.updateNowPlaying", "track.scrobble"]);
    let scrobble = &calls[1].1;
    assert_eq!(scrobble["artist"], "Burial");
    assert_eq!(scrobble["track"], "Archangel");
    assert_eq!(scrobble["album"], "Untrue");
    assert_eq!(scrobble["sk"], "SeSsIoN-sam_fm");
    let at: u64 = scrobble["timestamp"].parse().unwrap();
    assert!(now() - at >= 180 && now() - at < 200);
}
