//! The rules around daily limits, password resets, server settings, preferences and
//! the Navidrome keys delune makes for Explore, checked over HTTP against a stand-in
//! Navidrome: who may do what, and that secrets stay out of responses and logs.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{delete, get, post};
use delune_core::api::{HuntStatus, JobStatus, Me, NewPassword, Permissions, Quota, Role};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;
use crate::navidrome_keys::NavidromeKeys;
use crate::quotas::tests::{hunt, job};

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

// ---- A stand-in Navidrome ---------------------------------------------------------

#[derive(Default)]
struct Fake {
    users: Vec<Value>,
    /// Players: (id, owner, API key).
    players: Vec<(String, String, String)>,
    /// Bodies sent to change an account.
    changes: Vec<Value>,
    deleted_players: Vec<String>,
    /// Like Navidrome before 0.65: it says 0.64, and keys don't sign anyone in.
    no_keys: bool,
    /// A new enough Navidrome whose keys fail anyway, as on a bad day.
    broken_keys: bool,
    next: u32,
}

type Shared = Arc<Mutex<Fake>>;

fn subsonic(body: &Value) -> axum::Json<Value> {
    let mut response = json!({ "status": "ok", "version": "1.16.1", "type": "navidrome" });
    if let (Some(response), Some(body)) = (response.as_object_mut(), body.as_object()) {
        response.extend(body.clone());
    }
    axum::Json(json!({ "subsonic-response": response }))
}

fn subsonic_error(code: u32) -> axum::Json<Value> {
    axum::Json(json!({ "subsonic-response": {
        "status": "failed", "version": "1.16.1", "error": { "code": code, "message": "no" }
    }}))
}

/// Whose session a native-API request carries: logins answer `tok-<username>`.
fn session_owner(headers: &HeaderMap) -> String {
    headers
        .get("x-nd-authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer tok-"))
        .unwrap_or_default()
        .to_owned()
}

/// Whether a Subsonic request signs in with a key that works.
fn key_works(fake: &Fake, query: &std::collections::HashMap<String, String>) -> Option<bool> {
    let key = query.get("apiKey")?;
    Some(!fake.no_keys && !fake.broken_keys && fake.players.iter().any(|(_, _, k)| k == key))
}

#[allow(clippy::too_many_lines, reason = "one route per endpoint the stand-in answers")]
async fn fake_navidrome(users: &[(&str, bool)]) -> (String, Shared) {
    type Q = Query<std::collections::HashMap<String, String>>;
    let shared: Shared = Arc::default();
    {
        let mut fake = shared.lock().unwrap();
        for (name, admin) in users {
            fake.next += 1;
            let id = format!("u{}", fake.next);
            fake.users.push(json!({ "id": id, "userName": name, "name": name, "isAdmin": admin }));
        }
    }
    let router = axum::Router::new()
        .route(
            "/auth/login",
            post(|axum::Json(body): axum::Json<Value>| async move {
                axum::Json(json!({ "token": format!("tok-{}", body["username"].as_str().unwrap_or_default()) }))
            }),
        )
        .route(
            "/rest/getUser",
            get(|State(s): State<Shared>, Query(q): Q| async move {
                let fake = s.lock().unwrap();
                let name = q.get("username").cloned().unwrap_or_default();
                match fake.users.iter().find(|u| u["userName"] == name.as_str()) {
                    Some(u) => subsonic(&json!({ "user": { "username": name, "adminRole": u["isAdmin"] } })),
                    None => subsonic_error(70),
                }
            }),
        )
        .route(
            "/rest/ping",
            get(|State(s): State<Shared>, Query(q): Q| async move {
                let fake = s.lock().unwrap();
                let version = if fake.no_keys { "0.64.0 (abc)" } else { "0.65.0 (def)" };
                match key_works(&fake, &q) {
                    Some(false) => subsonic_error(44),
                    _ => subsonic(&json!({ "serverVersion": version })),
                }
            }),
        )
        .route(
            "/rest/getAlbumList2",
            get(|State(s): State<Shared>, Query(q): Q| async move {
                match key_works(&s.lock().unwrap(), &q) {
                    Some(false) => subsonic_error(44),
                    _ => subsonic(&json!({ "albumList2": { "album": [] } })),
                }
            }),
        )
        .route(
            "/api/player",
            post(|State(s): State<Shared>, headers: HeaderMap, axum::Json(body): axum::Json<Value>| async move {
                let mut fake = s.lock().unwrap();
                fake.next += 1;
                let id = format!("p{}", fake.next);
                let key = body["apiKey"].as_str().unwrap_or_default().to_owned();
                fake.players.push((id.clone(), session_owner(&headers), key));
                axum::Json(json!({ "id": id }))
            }),
        )
        .route(
            "/api/player/{id}",
            delete(|State(s): State<Shared>, Path(id): Path<String>| async move {
                let mut fake = s.lock().unwrap();
                fake.players.retain(|(p, _, _)| *p != id);
                fake.deleted_players.push(id);
                StatusCode::OK
            }),
        )
        .route(
            "/api/user",
            get(|State(s): State<Shared>| async move { axum::Json(Value::from(s.lock().unwrap().users.clone())) }),
        )
        .route(
            "/api/user/{id}",
            get(|State(s): State<Shared>, Path(id): Path<String>| async move {
                let fake = s.lock().unwrap();
                match fake.users.iter().find(|u| u["id"] == id.as_str()) {
                    Some(u) => (StatusCode::OK, axum::Json(u.clone())),
                    None => (StatusCode::NOT_FOUND, axum::Json(Value::Null)),
                }
            })
            .put(|State(s): State<Shared>, Path(id): Path<String>, axum::Json(body): axum::Json<Value>| async move {
                let mut fake = s.lock().unwrap();
                fake.changes.push(body.clone());
                if let Some(u) = fake.users.iter_mut().find(|u| u["id"] == id.as_str()) {
                    let mut kept = body;
                    kept.as_object_mut().unwrap().remove("password");
                    *u = kept;
                }
                StatusCode::OK
            })
            .delete(|State(s): State<Shared>, Path(id): Path<String>| async move {
                s.lock().unwrap().users.retain(|u| u["id"] != id.as_str());
                StatusCode::OK
            }),
        )
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, shared)
}

// ---- Logs ---------------------------------------------------------------------------

/// Everything logged while it's held, on this test's thread (which runs its tasks too).
#[derive(Clone, Default)]
pub(crate) struct Logs(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Logs {
    pub(crate) fn capture() -> (Self, tracing::subscriber::DefaultGuard) {
        // With only one subscriber alive, tracing decides whether a log line is wanted
        // by the thread that first meets it, and other tests' threads want nothing. A
        // second one that lives forever makes it ask every subscriber instead.
        static KEEP_ASKING: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
        KEEP_ASKING
            .get_or_init(|| tracing::Dispatch::new(tracing_subscriber::fmt().with_writer(std::io::sink).finish()));
        let logs = Self::default();
        let writer = logs.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        // Other tests may have met these log lines first, with nobody listening.
        tracing::callsite::rebuild_interest_cache();
        (logs, guard)
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

// ---- The world ----------------------------------------------------------------------

pub(crate) struct World {
    pub(crate) app: AppState,
    pub(crate) router: axum::Router,
    fake: Shared,
    /// Navidrome admin, and delune's own Navidrome account; Eve is another admin.
    pub(crate) ada: String,
    /// A manager; Mia is another.
    pub(crate) max: String,
    /// Members.
    pub(crate) sam: String,
    pub(crate) ann: String,
}

pub(crate) async fn world() -> World {
    let users = [("ada", true), ("eve", true), ("max", false), ("mia", false), ("sam", false), ("ann", false)];
    let (url, fake) = fake_navidrome(&users).await;
    let credentials = delune_navidrome::Credentials { username: "ada".into(), password: "x".into() };
    let navidrome = delune_navidrome::Client::new(&url, credentials).unwrap();
    let accounts = Arc::new(Accounts::in_memory(Some(url.clone())));
    let keys = Arc::new(NavidromeKeys::default());
    let db: Arc<crate::store::Database> = Arc::default();
    let plays: Arc<dyn crate::explore::PlaySource> =
        Arc::new(crate::explore::NavidromePlays { url: url.clone(), keys: keys.clone(), account: None });
    let app = AppState {
        accounts: accounts.clone(),
        navidrome: Some(navidrome),
        navidrome_account: Some((url, "ada".into())),
        navidrome_keys: keys,
        explore: Arc::new(crate::explore::Explore::open(&db, Some(plays))),
        db,
        ..AppState::default()
    };
    let (ada, _) = accounts.signed_in("ada", true);
    accounts.signed_in("eve", true);
    let (max, _) = accounts.signed_in("max", false);
    accounts.signed_in("mia", false);
    let (sam, _) = accounts.signed_in("sam", false);
    let (ann, _) = accounts.signed_in("ann", false);
    let manager = Role::Manager.permissions().unwrap();
    accounts.set_person_permissions("max", manager);
    accounts.set_person_permissions("mia", manager);
    let router = crate::router(app.clone());
    World { app, router, fake, ada, max, sam, ann }
}

impl World {
    pub(crate) async fn call(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, String) {
        let mut request = Request::builder().method(method).uri(uri).header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let request = request.body(body.map_or_else(Body::empty, |b| Body::from(b.to_string()))).unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    pub(crate) async fn json(&self, method: &str, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (status, text) = self.call(method, uri, Some(token), body).await;
        (status, serde_json::from_str(&text).unwrap_or_default())
    }

    pub(crate) async fn status(&self, method: &str, uri: &str, token: &str, body: Value) -> StatusCode {
        self.call(method, uri, Some(token), Some(body)).await.0
    }

    async fn me(&self, token: &str) -> Me {
        let (_, me) = self.json("GET", "/api/v1/session", token, None).await;
        serde_json::from_value(me).unwrap()
    }

    async fn sign_in(&self, username: &str, password: &str) -> String {
        let body = json!({ "username": username, "password": password, "token": true });
        let (status, me) = self.call("POST", "/api/v1/session", None, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{me}");
        serde_json::from_str::<Value>(&me).unwrap()["token"].as_str().unwrap().to_owned()
    }

    /// Wait for the background work signing in starts.
    pub(crate) async fn until(&self, done: impl Fn(&Self) -> bool) {
        for _ in 0..200 {
            if done(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out");
    }
}

// ---- Daily limits -------------------------------------------------------------------

#[tokio::test]
async fn new_members_get_five_new_albums_a_day_and_each_can_differ() {
    let w = world().await;
    assert_eq!(w.me(&w.sam).await.quota, Quota { albums_per_day: Some(5), at_once: None });
    let (_, defaults) = w.json("GET", "/api/v1/users/defaults", &w.max, None).await;
    assert_eq!(defaults["quota"], json!({ "albums_per_day": 5, "at_once": null }));

    // Five today (yesterday's don't count) and Sam is at the limit, on hunts and downloads.
    let now = now();
    for i in 0..4 {
        w.app.downloads.insert_checked(job(&format!("j{i}"), "sam", now - 60, JobStatus::Imported, None), None);
    }
    w.app.downloads.insert_checked(job("old", "sam", now - 25 * 60 * 60, JobStatus::Imported, None), None);
    w.app.hunts.insert(hunt("h1", "sam", now - 60, HuntStatus::Done));
    let hunt_body = json!({ "artist": "Burial", "album": "Untrue" });
    let (status, body) = w.json("POST", "/api/v1/hunts", &w.sam, Some(hunt_body.clone())).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("quota")));
    assert_eq!(body["message"], "You've had 5 new albums today.");
    let download = json!({ "username": "peer", "folder": "Music\\A", "title": "A", "files": [{ "path": "Music\\A\\1.flac", "size": 1 }] });
    let (status, _) = w.json("POST", "/api/v1/downloads", &w.sam, Some(download.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(w.me(&w.sam).await.albums_today, 5);

    // Ann, at the same default, isn't held back by Sam's albums.
    let (status, _) = w.json("POST", "/api/v1/downloads", &w.ann, Some(download.clone())).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "only Soulseek being off stops Ann");

    // Raising Sam's own limit lets Sam go on; nobody else's changes.
    let raise = json!({ "quota": { "albums_per_day": 6 } });
    assert_eq!(w.status("PUT", "/api/v1/users/sam/quota", &w.sam, raise.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/sam/quota", &w.max, raise).await, StatusCode::OK);
    let (status, _) = w.json("POST", "/api/v1/downloads", &w.sam, Some(download)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(w.app.accounts.quota_of("ann").unwrap().albums_per_day, Some(5));
}

#[test]
fn weekly_limits_saved_before_become_daily() {
    let db = Arc::new(crate::store::Database::in_memory());
    db.save(
        "accounts",
        &json!({
            "member_defaults": { "role": "member", "permissions": Permissions::MEMBER, "quota": { "albums_per_week": null, "at_once": 2 } },
            "users": {
                "sam": { "username": "sam", "admin": false, "permissions": Permissions::MEMBER, "created_at": 0, "last_login": 0,
                         "quota": { "albums_per_week": 10, "at_once": null } },
                "ann": { "username": "ann", "admin": false, "permissions": Permissions::MEMBER, "created_at": 0, "last_login": 0,
                         "quota": { "albums_per_week": null, "at_once": null } },
            },
        }),
    );
    let dir = std::env::temp_dir();
    let accounts = Accounts::open(&db, &dir, Some("http://navidrome.invalid".into()));
    assert_eq!(
        accounts.quota_of("sam"),
        Some(Quota { albums_per_day: Some(2), at_once: None }),
        "10 a week is 2 a day"
    );
    assert_eq!(accounts.quota_of("ann"), Some(Quota::default()), "no limit stays no limit");
    let (_, zoe) = accounts.signed_in("zoe", false);
    assert_eq!(zoe.permissions, Permissions::MEMBER);
    assert_eq!(accounts.quota_of("zoe"), Some(Quota { albums_per_day: Some(5), at_once: Some(2) }));
    assert!(!accounts.stored_json().contains("albums_per_week"));
}

// ---- Password resets ----------------------------------------------------------------

#[tokio::test]
async fn resetting_passwords_needs_people_and_a_higher_rank() {
    let (logs, _guard) = Logs::capture();
    let w = world().await;
    let reset = |who: &str| format!("/api/v1/users/{who}/password");
    let none = json!({});
    for (token, target, why) in [
        (&w.sam, "ann", "members lack people"),
        (&w.max, "ada", "managers can't reset an admin"),
        (&w.max, "mia", "managers can't reset another manager"),
        (&w.max, "max", "nobody resets themselves here"),
        (&w.ada, "eve", "admins don't reset other admins"),
    ] {
        assert_eq!(w.status("POST", &reset(target), token, none.clone()).await, StatusCode::FORBIDDEN, "{why}");
    }
    assert!(w.fake.lock().unwrap().changes.is_empty(), "nothing reached Navidrome");

    // A manager resets a member: three words, shown once, not cached.
    let (status, text) = w.call("POST", &reset("sam"), Some(&w.max), Some(none.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let new: NewPassword = serde_json::from_str(&text).unwrap();
    assert_eq!(new.username, "sam");
    assert_eq!(new.password.split('-').count(), 3);
    let sent = w.fake.lock().unwrap().changes[0].clone();
    assert_eq!(sent["password"].as_str(), Some(new.password.as_str()));
    assert_eq!(sent["userName"], "sam");

    // An admin picks one; too short is refused.
    let (status, body) = w.json("POST", &reset("mia"), &w.ada, Some(json!({ "password": "short" }))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("short-password")));
    let (status, body) = w.json("POST", &reset("mia"), &w.ada, Some(json!({ "password": "a long one" }))).await;
    assert_eq!((status, body["password"].as_str()), (StatusCode::OK, Some("a long one")));
    assert_eq!(w.status("POST", &reset("nobody"), &w.ada, none).await, StatusCode::NOT_FOUND);

    let logged = logs.text();
    assert!(logged.contains("reset a Navidrome password"), "the reset itself is logged: {logged}");
    assert!(!logged.contains(&new.password) && !logged.contains("a long one"), "passwords aren't");
    assert!(!w.app.accounts.stored_json().contains(&new.password), "nor kept");
}

#[tokio::test]
async fn reset_responses_are_never_cached() {
    let w = world().await;
    let request = Request::post("/api/v1/users/sam/password")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {}", w.ada))
        .body(Body::from("{}"))
        .unwrap();
    let response = w.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
}

// ---- Server settings ----------------------------------------------------------------

#[tokio::test]
async fn server_settings_need_settings_to_change() {
    let w = world().await;
    let addresses = json!({
        "public_url": "https://delune.example.com/",
        "navidrome_url": "https://music.example.com",
        "ios_app_url": "https://testflight.apple.com/join/abc",
        "trash_days": 14,
    });
    let uri = "/api/v1/settings/server";
    assert_eq!(w.call("GET", uri, Some(&w.sam), None).await.0, StatusCode::FORBIDDEN, "members see nothing");
    assert_eq!(w.call("GET", uri, Some(&w.max), None).await.0, StatusCode::OK, "people managers read, for invites");
    assert_eq!(w.status("PUT", uri, &w.max, addresses.clone()).await, StatusCode::FORBIDDEN, "but can't change");
    assert_eq!(w.status("PUT", uri, &w.sam, addresses.clone()).await, StatusCode::FORBIDDEN);
    w.app.accounts.set_person_permissions("ann", Permissions { settings: true, ..Permissions::MEMBER });
    let (status, saved) = w.json("PUT", uri, &w.ann, Some(addresses)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["public_url"], "https://delune.example.com");
    assert_eq!((saved["trash_days"].as_u64(), saved["public_url_locked"].as_bool()), (Some(14), Some(false)));
    assert_eq!(w.app.server_settings.trash_days(), 14);

    // Only what's sent changes; empty clears; junk is refused.
    let (_, saved) = w.json("PUT", uri, &w.ada, Some(json!({ "ios_app_url": "" }))).await;
    assert_eq!(
        (saved["ios_app_url"].clone(), saved["navidrome_url"].as_str()),
        (Value::Null, Some("https://music.example.com"))
    );
    for bad in [
        json!({ "navidrome_url": "javascript:alert(1)" }),
        json!({ "trash_days": 0 }),
        json!({ "ios_app_url": "http://x.example" }),
    ] {
        assert_eq!(w.status("PUT", uri, &w.ada, bad).await, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn the_environment_wins_for_delunes_address() {
    let mut w = world().await;
    w.app.public_url = Some("https://from-env.example.com".into());
    w.router = crate::router(w.app.clone());
    let uri = "/api/v1/settings/server";
    let (status, _) = w.json("PUT", uri, &w.ada, Some(json!({ "public_url": "https://other.example.com" }))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, saved) = w.json("GET", uri, &w.ada, None).await;
    assert_eq!(
        (saved["public_url"].as_str(), saved["public_url_locked"].as_bool()),
        (Some("https://from-env.example.com"), Some(true))
    );
}

// ---- Preferences --------------------------------------------------------------------

#[tokio::test]
async fn preferences_are_your_own_or_a_people_managers() {
    let w = world().await;
    let sources = json!([{ "source": "bandcamp", "enabled": true }, { "source": "soulseek", "enabled": false }]);
    let (status, prefs) = w
        .json("PUT", "/api/v1/session/preferences", &w.sam, Some(json!({ "quality": "hi-res", "sources": sources })))
        .await;
    assert_eq!(status, StatusCode::OK, "{prefs}");
    assert_eq!(prefs["quality"], "hi-res");
    assert_eq!(
        prefs["sources"],
        json!([
            { "source": "bandcamp", "enabled": true },
            { "source": "soulseek", "enabled": false },
            { "source": "sound-cloud", "enabled": true },
        ]),
        "every known source once, in the order given"
    );
    // An app that only knows one setting doesn't wipe the others.
    let (_, prefs) =
        w.json("PUT", "/api/v1/session/preferences", &w.sam, Some(json!({ "auto_playlists": true }))).await;
    assert_eq!((prefs["auto_playlists"].as_bool(), prefs["quality"].as_str()), (Some(true), Some("hi-res")));
    let all_off = json!({ "sources": [{ "source": "soulseek", "enabled": false }, { "source": "bandcamp", "enabled": false }, { "source": "sound-cloud", "enabled": false }] });
    assert_eq!(w.status("PUT", "/api/v1/session/preferences", &w.sam, all_off).await, StatusCode::BAD_REQUEST);

    let change = json!({ "quality": "any" });
    assert_eq!(w.status("PUT", "/api/v1/users/sam/preferences", &w.ann, change.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/ada/preferences", &w.max, change.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/mia/preferences", &w.max, change.clone()).await, StatusCode::FORBIDDEN);
    let (_, me) = w.json("GET", "/api/v1/session", &w.sam, None).await;
    assert_eq!(me["preferences"]["quality"], "hi-res", "refusals changed nothing");
    assert_eq!(w.status("PUT", "/api/v1/users/sam/preferences", &w.max, change).await, StatusCode::OK);
    let (_, me) = w.json("GET", "/api/v1/session", &w.sam, None).await;
    assert_eq!(me["preferences"]["quality"], "any");
}

// ---- Navidrome keys for Explore -----------------------------------------------------

#[tokio::test]
async fn signing_in_makes_a_key_that_never_leaves_delune() {
    let (logs, _guard) = Logs::capture();
    let w = world().await;
    // Ann signed in before keys: one clear state to sign in again.
    let (_, explore) = w.json("GET", "/api/v1/explore", &w.ann, None).await;
    assert_eq!(explore["status"], "needs-sign-in");
    w.until(|w| !w.app.explore.is_building_for_tests("ann")).await;
    let (_, explore) = w.json("GET", "/api/v1/explore", &w.ann, None).await;
    assert_eq!((explore["status"].as_str(), explore["from_library"].as_bool()), (Some("needs-sign-in"), Some(true)));

    let password = &crate::passwords::three_words();
    let sam = w.sign_in("sam", password).await;
    w.until(|w| w.app.navidrome_keys.has("sam")).await;
    let (player, owner, key) = w.fake.lock().unwrap().players[0].clone();
    assert_eq!(owner, "sam", "made as Sam, the only one Navidrome lets make Sam a key");
    assert!(delune_navidrome::is_api_key(&key));
    assert_eq!(w.app.navidrome_keys.key("sam").as_deref(), Some(key.as_str()));
    assert!(!w.app.navidrome_keys.has("ada"), "delune's own account needs no key");

    // Explore now reads Sam's plays with it.
    w.until(|w| !w.app.explore.is_building_for_tests("sam")).await;
    let (_, explore) = w.json("GET", "/api/v1/explore", &sam, None).await;
    assert_ne!(explore["status"], "needs-sign-in");
    assert_ne!(explore["status"], "needs-plays");

    // No response anyone can ask for carries it, and nothing logged does.
    for (uri, token) in [
        ("/api/v1/session", &sam),
        ("/api/v1/session/devices", &sam),
        ("/api/v1/explore", &sam),
        ("/api/v1/users", &w.ada),
        ("/api/v1/users/defaults", &w.ada),
        ("/api/v1/settings/server", &w.ada),
        ("/api/v1/diagnostics", &w.ada),
        ("/api/v1/openapi.json", &w.ada),
    ] {
        let (_, text) = w.call("GET", uri, Some(token), None).await;
        assert!(!text.contains(&key) && !text.contains("nds_"), "{uri} leaks the key");
        assert!(!text.contains(password), "{uri} leaks the password");
    }
    let logged = logs.text();
    assert!(logged.contains("made a Navidrome API key"), "it is logged that one was made");
    assert!(!logged.contains(&key) && !logged.contains(password), "but never the key or password");

    // Signing in again doesn't make another.
    let again = w.sign_in("sam", password).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(w.fake.lock().unwrap().players.len(), 1);

    // Signing out everywhere drops it from delune and revokes it in Navidrome.
    assert_eq!(w.call("DELETE", "/api/v1/session", Some(&sam), None).await.0, StatusCode::NO_CONTENT);
    assert!(w.app.navidrome_keys.has("sam"), "still signed in on the other device");
    assert_eq!(w.call("DELETE", "/api/v1/session", Some(&again), None).await.0, StatusCode::NO_CONTENT);
    assert!(w.app.navidrome_keys.has("sam"));
    assert_eq!(w.call("DELETE", "/api/v1/session", Some(&w.sam), None).await.0, StatusCode::NO_CONTENT);
    assert!(!w.app.navidrome_keys.has("sam"));
    w.until(|w| w.fake.lock().unwrap().deleted_players.contains(&player)).await;
}

#[tokio::test]
async fn removing_or_signing_someone_out_drops_their_key() {
    let w = world().await;
    w.sign_in("sam", &crate::passwords::three_words()).await;
    w.sign_in("ann", &crate::passwords::three_words()).await;
    w.until(|w| w.app.navidrome_keys.has("sam") && w.app.navidrome_keys.has("ann")).await;

    assert_eq!(w.status("DELETE", "/api/v1/users/sam/sessions", &w.max, Value::Null).await, StatusCode::OK);
    assert!(!w.app.navidrome_keys.has("sam"), "signed out everywhere by a manager");
    assert_eq!(w.status("DELETE", "/api/v1/users/ann", &w.ada, Value::Null).await, StatusCode::OK);
    assert!(!w.app.navidrome_keys.has("ann"), "removed");
    w.until(|w| w.fake.lock().unwrap().deleted_players.len() == 2).await;
}

#[tokio::test]
async fn a_revoked_key_asks_for_another_sign_in() {
    let w = world().await;
    let sam = w.sign_in("sam", &crate::passwords::three_words()).await;
    w.until(|w| w.app.navidrome_keys.has("sam")).await;
    w.until(|w| !w.app.explore.is_building_for_tests("sam")).await;
    // Sam revokes it under "Players & API keys".
    w.fake.lock().unwrap().players.clear();
    crate::explore::rebuild(&w.app, "sam");
    w.until(|w| !w.app.navidrome_keys.has("sam")).await;
    w.until(|w| !w.app.explore.is_building_for_tests("sam")).await;
    let (_, explore) = w.json("GET", "/api/v1/explore", &sam, None).await;
    assert_eq!(explore["status"], "needs-sign-in");
    assert_eq!(explore["reason"], "key-rejected-on-read");
    let detail = explore["reason_detail"].as_str().unwrap_or_default();
    assert!(detail.starts_with("key-rejected-on-read: ") && detail.contains("44"), "{detail}");
    assert!(!detail.contains("nds_") && explore["reason_at"].as_u64().is_some());
}

#[tokio::test]
async fn a_navidrome_without_keys_leaves_no_player_behind() {
    let w = world().await;
    w.fake.lock().unwrap().no_keys = true;
    let sam = w.sign_in("sam", &crate::passwords::three_words()).await;
    w.until(|w| w.app.navidrome_keys.failure("sam").is_some()).await;
    assert!(w.fake.lock().unwrap().players.is_empty(), "0.64 is too old: no player is made");
    assert!(!w.app.navidrome_keys.has("sam"));
    // Signing in again wouldn't help: Explore builds from the library instead.
    w.json("GET", "/api/v1/explore", &sam, None).await;
    w.until(|w| !w.app.explore.is_building_for_tests("sam")).await;
    let (_, explore) = w.json("GET", "/api/v1/explore", &sam, None).await;
    assert_ne!(explore["status"], "needs-sign-in");
    assert_eq!(
        (explore["from_library"].as_bool(), explore["reason"].as_str()),
        (Some(true), Some("navidrome-too-old"))
    );
    assert_eq!(explore["reason_detail"], "navidrome-too-old: 0.64.0 (abc)");
}

#[tokio::test]
async fn a_key_that_fails_once_is_tried_again_at_the_next_sign_in() {
    let w = world().await;
    w.fake.lock().unwrap().broken_keys = true;
    let password = crate::passwords::three_words();
    let sam = w.sign_in("sam", &password).await;
    w.until(|w| w.app.navidrome_keys.failure("sam").is_some()).await;
    assert_eq!(w.app.navidrome_keys.failure("sam"), Some(delune_core::api::ExploreReason::KeyCheckFailed));
    assert_ne!(w.app.navidrome_keys.support(), crate::navidrome_keys::Support::No, "one failure isn't for good");
    w.json("GET", "/api/v1/explore", &sam, None).await;
    w.until(|w| !w.app.explore.is_building_for_tests("sam")).await;
    let (_, explore) = w.json("GET", "/api/v1/explore", &sam, None).await;
    assert_eq!(
        (explore["status"].as_str(), explore["reason"].as_str()),
        (Some("needs-sign-in"), Some("key-check-failed"))
    );
    assert_eq!(explore["from_library"], true);
    assert!(explore["reason_detail"].as_str().unwrap_or_default().starts_with("ping-failed: "), "{explore}");

    // Navidrome's better now: signing in again makes the key.
    w.fake.lock().unwrap().broken_keys = false;
    w.sign_in("sam", &password).await;
    w.until(|w| w.app.navidrome_keys.has("sam")).await;
    assert_eq!(w.app.navidrome_keys.failure("sam"), None);
}

#[tokio::test]
async fn startup_forgets_an_old_no_when_navidrome_is_new_enough() {
    let w = world().await;
    // Saved while Navidrome was 0.64; it's 0.65 now.
    w.app.navidrome_keys.set_support(crate::navidrome_keys::Support::No);
    let (_, explore) = w.json("GET", "/api/v1/explore", &w.sam, None).await;
    assert_ne!(explore["status"], "needs-sign-in");
    crate::navidrome_keys::start(&w.app);
    w.until(|w| w.app.navidrome_keys.support() != crate::navidrome_keys::Support::No).await;
    let (_, explore) = w.json("GET", "/api/v1/explore", &w.sam, None).await;
    assert_eq!(explore["status"], "needs-sign-in", "Sign in again shows again");
}

// ---- Live Soulseek settings ---------------------------------------------------------

/// The world with a Soulseek client pointed at a server that never answers, so its
/// settings can be read back without the network.
async fn world_with_soulseek(data_dir: &std::path::Path) -> (World, tokio::net::TcpListener) {
    let slsk = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = delune_soulseek::Config::new("delune", test_password());
    config.server = slsk.local_addr().unwrap().to_string();
    config.listen_port = Some(0);
    let mut w = world().await;
    w.app = AppState {
        soulseek: Some(delune_soulseek::Client::start(config)),
        data_dir: data_dir.to_path_buf(),
        ..w.app.clone()
    };
    w.router = crate::router(w.app.clone());
    // Wait for the listener, bound as the client starts.
    w.until(|w| w.app.soulseek.as_ref().unwrap().listen_port().is_some()).await;
    (w, slsk)
}

/// A throwaway Soulseek password, made per run so no real-looking secret sits in the source.
fn test_password() -> String {
    format!("test-{}", std::process::id())
}

pub(crate) fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("delune-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn soulseek_settings_apply_without_a_restart() {
    let dir = temp_dir("apply");
    let (w, _slsk) = world_with_soulseek(&dir).await;
    let client = w.app.soulseek.clone().unwrap();
    let (_, status) = w.json("GET", "/api/v1/sharing", &w.ada, None).await;
    let mut settings = status["settings"].clone();
    assert_eq!(settings["auto_reconnect"], true, "on unless turned off");

    settings["slots"] = json!(7);
    settings["queue_per_user"] = json!(40);
    settings["speed_limit_kib"] = json!(100);
    settings["download_limit_kib"] = json!(2000);
    settings["downloads_at_once"] = json!(2);
    settings["refuse_leechers"] = json!(true);
    settings["distributed_children"] = json!(5);
    settings["away"] = json!(true);
    settings["auto_reconnect"] = json!(false);
    settings["description"] = json!("  hello  ");
    let (status, saved) = w.json("PUT", "/api/v1/sharing", &w.ada, Some(settings.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["settings"]["description"], "hello");

    let applied = client.applied();
    assert_eq!(
        (applied.upload_limits.slots, applied.upload_limits.queue_per_user, applied.upload_limits.bytes_per_second),
        (7, 40, Some(100 * 1024))
    );
    assert!(applied.upload_limits.refuse_leechers);
    assert_eq!(applied.download_limit, Some(2000 * 1024));
    assert_eq!((applied.away, applied.auto_reconnect), (true, false));
    assert_eq!(applied.description, "hello");
    assert_eq!(w.app.downloads.slots(), Some(2));

    // Clearing limits lifts them, also at once.
    settings["speed_limit_kib"] = Value::Null;
    settings["download_limit_kib"] = json!(0);
    settings["downloads_at_once"] = Value::Null;
    settings["away"] = json!(false);
    assert_eq!(w.status("PUT", "/api/v1/sharing", &w.ada, settings).await, StatusCode::OK);
    let applied = client.applied();
    assert_eq!((applied.upload_limits.bytes_per_second, applied.download_limit), (None, None));
    assert!(!applied.away);
    assert_eq!(w.app.downloads.slots(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn soulseek_settings_are_for_people_who_manage_settings() {
    let dir = temp_dir("rules");
    let (w, _slsk) = world_with_soulseek(&dir).await;
    let (_, status) = w.json("GET", "/api/v1/sharing", &w.ada, None).await;
    let mut settings = status["settings"].clone();
    settings["slots"] = json!(9);
    for who in [&w.sam, &w.max] {
        assert_eq!(w.call("GET", "/api/v1/sharing", Some(who), None).await.0, StatusCode::FORBIDDEN);
        assert_eq!(w.status("PUT", "/api/v1/sharing", who, settings.clone()).await, StatusCode::FORBIDDEN);
        assert_eq!(w.status("PUT", "/api/v1/sharing/port", who, json!({ "port": 40000 })).await, StatusCode::FORBIDDEN);
    }
    assert_eq!(w.call("PUT", "/api/v1/sharing", None, Some(settings)).await.0, StatusCode::UNAUTHORIZED);
    assert_ne!(w.app.soulseek.as_ref().unwrap().applied().upload_limits.slots, 9, "nothing applied");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn soulseek_settings_say_what_is_wrong() {
    let dir = temp_dir("bad");
    let (w, _slsk) = world_with_soulseek(&dir).await;
    let (_, status) = w.json("GET", "/api/v1/sharing", &w.ada, None).await;
    let good = status["settings"].clone();
    let bad = |key: &str, value: Value| {
        let mut s = good.clone();
        s[key] = value;
        s
    };
    for (settings, code) in [
        (bad("slots", json!(0)), "out-of-range"),
        (bad("slots", json!(21)), "out-of-range"),
        (bad("queue_per_user", json!(0)), "out-of-range"),
        (bad("downloads_at_once", json!(0)), "out-of-range"),
        (bad("distributed_children", json!(51)), "out-of-range"),
        (bad("speed_limit_kib", json!(u32::MAX)), "out-of-range"),
        (bad("share_name", json!("  ")), "bad-share-name"),
        (bad("description", json!("x".repeat(1001))), "too-long"),
    ] {
        let (status, body) = w.json("PUT", "/api/v1/sharing", &w.ada, Some(settings)).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some(code)), "{body}");
        assert!(!body["message"].as_str().unwrap_or_default().is_empty());
    }
    assert_eq!(w.app.sharing.settings(), serde_json::from_value(good).unwrap(), "a refusal changes nothing");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_soulseek_port_changes_live_and_is_saved() {
    let dir = temp_dir("port");
    let file = crate::setup::FileConfig {
        soulseek: Some(crate::setup::SoulseekFile { username: "delune".into(), password: test_password(), port: None }),
        ..crate::setup::FileConfig::default()
    };
    file.save(&crate::setup::FileConfig::path(&dir)).unwrap();
    let (w, _slsk) = world_with_soulseek(&dir).await;
    let client = w.app.soulseek.clone().unwrap();
    let old = client.listen_port().unwrap();
    let (logs, _guard) = Logs::capture();

    // Pick a free port by binding and releasing it.
    let free = std::net::TcpListener::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
    let (status, body) = w.json("PUT", "/api/v1/sharing/port", &w.ada, Some(json!({ "port": free }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["listen_port"], free);
    assert_eq!(client.listen_port(), Some(free));
    let saved = crate::setup::FileConfig::load(&crate::setup::FileConfig::path(&dir)).unwrap();
    assert_eq!(saved.soulseek.unwrap().port, Some(free), "kept for the next start");
    assert!(logs.text().contains("port: "), "{}", logs.text());
    assert!(!logs.text().contains(&test_password()), "no password in logs");

    // A port that's taken, or out of range, is refused and changes nothing.
    let taken = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let busy = taken.local_addr().unwrap().port();
    let (status, body) = w.json("PUT", "/api/v1/sharing/port", &w.ada, Some(json!({ "port": busy }))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("port-in-use")));
    let (status, body) = w.json("PUT", "/api/v1/sharing/port", &w.ada, Some(json!({ "port": 80 }))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("bad-port")));
    assert_eq!(client.listen_port(), Some(free));
    assert_ne!(old, free);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn settings_changes_are_logged_with_who_but_not_secrets() {
    let dir = temp_dir("audit");
    let (w, _slsk) = world_with_soulseek(&dir).await;
    let (logs, _guard) = Logs::capture();
    let (_, status) = w.json("GET", "/api/v1/sharing", &w.ada, None).await;
    let mut settings = status["settings"].clone();
    settings["slots"] = json!(6);
    settings["description"] = json!("my secret profile");
    assert_eq!(w.status("PUT", "/api/v1/sharing", &w.ada, settings).await, StatusCode::OK);
    let text = logs.text();
    assert!(text.contains("by=ada") && text.contains("slots: 3 -> 6"), "{text}");
    assert!(text.contains("description") && !text.contains("my secret profile"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

// ---- Services -------------------------------------------------------------------------

#[tokio::test]
async fn services_are_for_people_who_run_delune_and_never_show_a_secret() {
    let w = world().await;

    // Members are refused, whatever they ask for.
    assert_eq!(w.call("GET", "/api/v1/services", Some(&w.sam), None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.call("POST", "/api/v1/services/navidrome/test", Some(&w.sam), None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.call("POST", "/api/v1/services/nope/test", Some(&w.sam), None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.call("GET", "/api/v1/services", None, None).await.0, StatusCode::UNAUTHORIZED);

    // An unknown service isn't there.
    assert_eq!(w.call("POST", "/api/v1/services/nope/test", Some(&w.ada), None).await.0, StatusCode::NOT_FOUND);

    // A stand-in ntfy, and a Discord webhook (never called), both with secret addresses.
    let got = Arc::new(Mutex::new(0));
    let ntfy = axum::Router::new()
        .route(
            "/{topic}",
            post(|State(got): State<Arc<Mutex<u32>>>| async move {
                *got.lock().unwrap() += 1;
                "{}"
            }),
        )
        .with_state(got.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ntfy_url = format!("http://{}/topic-sekrit-123", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, ntfy).await.unwrap() });
    let discord = "https://discord.com/api/webhooks/1/sekrit-webhook-token";
    let channels = json!({ "ntfy": ntfy_url, "discord": discord, "muted": [] });
    assert_eq!(w.status("PUT", "/api/v1/notifications/settings", &w.ada, channels).await, StatusCode::OK);

    let (status, text) = w.call("GET", "/api/v1/services", Some(&w.ada), None).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let listed: Value = serde_json::from_str(&text).unwrap();
    let ids: Vec<&str> = listed.as_array().unwrap().iter().filter_map(|s| s["id"].as_str()).collect();
    assert_eq!(ids, ["navidrome", "soulseek", "musicbrainz", "deezer", "ntfy", "discord"]);
    let state = |id: &str| listed.as_array().unwrap().iter().find(|s| s["id"] == id).unwrap()["state"].clone();
    assert_eq!(state("soulseek"), "not-set-up");
    assert_eq!(state("navidrome"), "connected");

    // Testing asks for real.
    let (status, navidrome) = w.call("POST", "/api/v1/services/navidrome/test", Some(&w.ada), None).await;
    assert_eq!(status, StatusCode::OK);
    let navidrome: Value = serde_json::from_str(&navidrome).unwrap();
    assert_eq!(navidrome["state"], "connected");
    assert!(navidrome["checked_at"].as_u64().is_some());
    let (_, sent) = w.call("POST", "/api/v1/services/ntfy/test", Some(&w.ada), None).await;
    assert_eq!(serde_json::from_str::<Value>(&sent).unwrap()["state"], "connected", "{sent}");
    assert_eq!(*got.lock().unwrap(), 1, "one test message, to ntfy only");
    let (_, soulseek) = w.call("POST", "/api/v1/services/soulseek/test", Some(&w.ada), None).await;
    assert_eq!(serde_json::from_str::<Value>(&soulseek).unwrap()["state"], "not-set-up");

    // Someone else's channels are theirs: Max manages delune but set none up.
    let max = w.me(&w.max).await;
    if max.permissions.settings {
        let (_, theirs) = w.call("GET", "/api/v1/services", Some(&w.max), None).await;
        assert!(!theirs.contains("ntfy") && !theirs.contains("discord"), "{theirs}");
    }

    // Nothing anyone gets back carries an address, a key or a token.
    let (_, after) = w.call("GET", "/api/v1/services", Some(&w.ada), None).await;
    let navidrome_url = w.app.navidrome_account.as_ref().unwrap().0.clone();
    for text in [&text, &after, &sent, &soulseek, &navidrome.to_string()] {
        assert!(!text.contains("sekrit"), "leaks a secret address: {text}");
        assert!(!text.contains("127.0.0.1") && !text.contains(&navidrome_url), "leaks an address: {text}");
        assert!(!text.contains("http"), "carries an address: {text}");
    }
}
// ---- The outside downloader ----------------------------------------------------------

/// What a webhook was sent: the bearer, and the body.
type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// A webhook downloader: answers 202 and keeps what it was sent, with its bearer.
async fn fake_webhook() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let router = axum::Router::new()
        .route(
            "/hook",
            post(|State(seen): State<Seen>, headers: HeaderMap, body: String| async move {
                let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
                seen.lock().unwrap().push((bearer, serde_json::from_str(&body).unwrap_or_default()));
                StatusCode::ACCEPTED
            }),
        )
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, seen)
}

#[tokio::test]
async fn the_outside_downloader_is_for_people_who_manage_settings() {
    let w = world().await;
    let hook =
        json!({ "enabled": true, "mode": "webhook", "webhook_url": "https://hooks.example.com/x", "secret": "s" });
    let fetch = json!({ "url": "https://example.com/a", "title": "A" });
    for (method, uri, body) in [
        ("GET", "/api/v1/external", None),
        ("PUT", "/api/v1/external", Some(hook.clone())),
        ("POST", "/api/v1/external/test", None),
        ("POST", "/api/v1/external/fetch", Some(fetch)),
    ] {
        assert_eq!(w.call(method, uri, Some(&w.sam), body.clone()).await.0, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(w.call(method, uri, Some(&w.max), body).await.0, StatusCode::FORBIDDEN, "people managers too");
    }
    assert_eq!(w.call("PUT", "/api/v1/external", None, Some(hook.clone())).await.0, StatusCode::UNAUTHORIZED);
    assert!(!w.app.external.settings().enabled, "nothing was saved");
    w.app.accounts.set_person_permissions("ann", Permissions { settings: true, ..Permissions::MEMBER });
    assert_eq!(w.status("PUT", "/api/v1/external", &w.ann, hook).await, StatusCode::OK);
}

#[tokio::test]
async fn only_people_who_manage_settings_switch_on_the_fallback() {
    let w = world().await;
    let fallback = json!({ "enabled": false, "fallback": true, "fallback_per_day": 3, "name": "My tool" });
    for who in [&w.sam, &w.max] {
        let (status, _) = w.call("PUT", "/api/v1/external", Some(who), Some(fallback.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    assert!(!w.app.external.settings().fallback, "off by default, and nothing was saved");
    let (status, saved) = w.json("PUT", "/api/v1/external", &w.ada, Some(fallback)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!((saved["fallback"].as_bool(), saved["fallback_per_day"].as_u64()), (Some(true), Some(3)));
    assert_eq!(saved["name"], "My tool");
    let path = json!({ "enabled": false, "name": "/usr/local/bin/tool" });
    assert_eq!(w.json("PUT", "/api/v1/external", &w.ada, Some(path)).await.0, StatusCode::BAD_REQUEST);
    let greedy = json!({ "enabled": false, "fallback": true, "fallback_per_day": 5000 });
    assert_eq!(w.json("PUT", "/api/v1/external", &w.ada, Some(greedy)).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_hunt_that_found_nothing_falls_back_once_within_the_daily_limit() {
    let dir = temp_dir("fallback");
    let mut w = world().await;
    // Deezer can't be reached: the barcode and ISRCs are just left out.
    let endpoints = crate::explore::sources::Endpoints { deezer: "http://127.0.0.1:9".into(), ..Default::default() };
    let explore = Arc::new(crate::explore::Explore::with(&w.app.db, endpoints, None));
    w.app = AppState { data_dir: dir.clone(), explore, ..w.app.clone() };
    w.router = crate::router(w.app.clone());
    let waiting = |id: &str| crate::quotas::tests::hunt(id, "sam", 0, HuntStatus::Watching);
    let tool = |fallback: bool| {
        json!({
            "enabled": true, "mode": "command", "program": "sh", "name": "Getter",
            "arguments": ["-c", "echo nothing found", "delune", "{url}", "{output}", "{artist}"],
            "fallback": fallback, "fallback_per_day": 1,
        })
    };
    w.app.hunts.insert(delune_core::api::Hunt { deezer_id: Some(7), ..waiting("first") });
    w.app.hunts.insert(delune_core::api::Hunt { deezer_id: Some(8), ..waiting("second") });

    // Off: nothing happens.
    assert_eq!(w.json("PUT", "/api/v1/external", &w.ada, Some(tool(false))).await.0, StatusCode::OK);
    crate::hunts::fall_back(&w.app, "first").await;
    let first = w.app.hunts.get("first").unwrap();
    assert!(first.attempts.is_empty() && !first.fallback_tried);

    // On: one fetch, once.
    assert_eq!(w.json("PUT", "/api/v1/external", &w.ada, Some(tool(true))).await.0, StatusCode::OK);
    crate::hunts::fall_back(&w.app, "first").await;
    crate::hunts::fall_back(&w.app, "first").await;
    let first = w.app.hunts.get("first").unwrap();
    assert_eq!(first.attempts.len(), 1, "once per hunt");
    assert_eq!(first.attempts[0].external.as_deref(), Some("Getter"));
    let job_id = first.attempts[0].job_id.clone();
    assert_eq!(first.download_id.as_deref(), Some(job_id.as_str()));

    // The day's limit is used up: refused, said so, and not tried again.
    crate::hunts::fall_back(&w.app, "second").await;
    crate::hunts::fall_back(&w.app, "second").await;
    let second = w.app.hunts.get("second").unwrap();
    assert_eq!(second.attempts.len(), 1, "{:?}", second.attempts);
    assert_eq!(second.attempts[0].reason.as_deref(), Some("Over today's limit of 1"));
    assert_eq!((second.status, second.download_id), (HuntStatus::Watching, None));

    // The fetch left nothing: the job says how the command ended.
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Failed)).await;
    let job = w.app.downloads.get(&job_id).unwrap();
    assert_eq!(job.username, "Getter");
    assert_eq!(job.error.as_deref(), Some("Getter couldn't find this album."));
    assert_eq!(job.last_line.as_deref(), Some("nothing found"), "its own words, kept apart");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn webhooks_to_metadata_and_link_local_addresses_are_refused() {
    let w = world().await;
    for url in [
        "http://169.254.169.254/latest/meta-data/",
        "https://169.254.169.254/",
        "https://[fd00:ec2::254]/",
        "https://[fe80::1]/",
        "http://metadata.google.internal/computeMetadata/v1/",
        "http://8.8.8.8/hook",
        "ftp://example.com/",
    ] {
        let body = json!({ "enabled": true, "mode": "webhook", "webhook_url": url });
        let (status, answer) = w.json("PUT", "/api/v1/external", &w.ada, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{url}: {answer}");
    }
    assert!(w.app.external.settings().webhook_url.is_empty());
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one webhook fetch, from settings to callback")]
async fn the_webhook_secret_stays_out_of_responses_and_logs_and_signs_callbacks() {
    const SECRET: &str = "sw0rdf1sh-never-shown";
    let dir = temp_dir("webhook");
    let w = world().await;
    let app = AppState { data_dir: dir.clone(), ..w.app.clone() };
    let router = crate::router(app.clone());
    let (hook_url, seen) = fake_webhook().await;
    let (logs, _guard) = Logs::capture();

    let settings = json!({ "enabled": true, "mode": "webhook", "webhook_url": hook_url, "secret": SECRET });
    let (status, saved) = w.call("PUT", "/api/v1/external", Some(&w.ada), Some(settings)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(!saved.contains(SECRET) && saved.contains(r#""secret_set":true"#), "{saved}");
    let (_, shown) = w.call("GET", "/api/v1/external", Some(&w.ada), None).await;
    assert!(!shown.contains(SECRET) && shown.contains(r#""secret_set":true"#), "{shown}");
    // Leaving the secret out keeps it.
    let again = json!({ "enabled": true, "mode": "webhook", "webhook_url": hook_url });
    let (_, kept) = w.call("PUT", "/api/v1/external", Some(&w.ada), Some(again)).await;
    assert!(kept.contains(r#""secret_set":true"#), "{kept}");

    // Test pings with {"test": true}, and says how it went on one line.
    let (status, tested) = w.call("POST", "/api/v1/external/test", Some(&w.ada), None).await;
    assert_eq!(status, StatusCode::OK);
    let tested: Value = serde_json::from_str(&tested).unwrap();
    assert_eq!(tested["ok"], true, "{tested}");
    assert!(tested["line"].as_str().unwrap().starts_with("202 in "), "{tested}");
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0], (format!("Bearer {SECRET}"), json!({ "test": true })));
    }

    // A fetch hands the link over with a single-use callback address.
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/external/fetch")
        .header("content-type", "application/json")
        .header("host", "delune.lan:8080")
        .header("authorization", format!("Bearer {}", w.ada))
        .body(Body::from(json!({ "url": "https://example.com/a", "title": "A" }).to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut payload = Value::Null;
    for _ in 0..500 {
        if let Some((_, p)) = seen.lock().unwrap().get(1) {
            payload = p.clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let callback = payload["callback"].as_str().expect("the webhook was called").to_owned();
    let path = callback.strip_prefix("http://delune.lan:8080").expect("calls back where delune was reached");
    let id = payload["job_id"].as_str().unwrap().to_owned();
    assert!(path.starts_with(&format!("/api/v1/external/callback/{id}/")));
    assert_eq!(payload["url"], "https://example.com/a");
    assert!(std::path::Path::new(payload["output"].as_str().unwrap()).starts_with(&dir));

    let callback_with = |path: &str, signature: Option<String>, body: Vec<u8>| {
        let mut request = Request::builder().method("POST").uri(path);
        if let Some(signature) = signature {
            request = request.header(crate::external::SIGNATURE_HEADER, signature);
        }
        router.clone().oneshot(request.body(Body::from(body)).unwrap())
    };
    let sign = |key: &[u8], body: &[u8]| {
        let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, key);
        format!("sha256={}", hex::encode(aws_lc_rs::hmac::sign(&key, body).as_ref()))
    };
    assert_eq!(payload["album"], "A", "the album's details go along: {payload}");
    assert_eq!(payload["isrcs"], json!([]));
    let done = b"status=failed&error=nothing+there".to_vec();
    // A bad signature, or none, is refused, and the job keeps waiting.
    for signature in [None, Some(sign(b"guess", &done)), Some("sha256=00".to_owned())] {
        let response = callback_with(path, signature, done.clone()).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    // A wrong token is refused however it's signed.
    let wrong = format!("/api/v1/external/callback/{id}/{}", "0".repeat(64));
    let response = callback_with(&wrong, Some(sign(SECRET.as_bytes(), &done)), done.clone()).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // Too big to read.
    let huge = vec![b' '; crate::external::CALLBACK_LIMIT + 1];
    let response = callback_with(path, Some(sign(SECRET.as_bytes(), &huge)), huge).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(app.downloads.list().iter().find(|j| j.id == id).unwrap().status, JobStatus::Downloading);

    let response = callback_with(path, Some(sign(SECRET.as_bytes(), &done)), done.clone()).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // Used once, it's stale.
    let response = callback_with(path, Some(sign(SECRET.as_bytes(), &done)), done.clone()).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    for _ in 0..500 {
        if app.downloads.list().iter().any(|j| j.id == id && j.status == JobStatus::Failed) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let job = app.downloads.list().into_iter().find(|j| j.id == id).unwrap();
    assert_eq!(job.status, JobStatus::Failed);

    let text = logs.text();
    assert!(text.contains("outside downloader changed"), "{text}");
    assert!(!text.contains(SECRET), "the secret was logged: {text}");
    let _ = std::fs::remove_dir_all(dir);
}
