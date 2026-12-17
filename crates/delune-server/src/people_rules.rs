//! The rules for who may change whom, checked over HTTP: deny by default, each refusal a
//! 403 (409 for admins, whom only Navidrome changes), plus quotas and Navidrome accounts.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use delune_core::api::{HuntStatus, JobStatus, Me, People, Permissions, Quota, Role};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::AppState;
use crate::accounts::Accounts;
use crate::quotas::tests::{hunt, job};

const DAY: u64 = 24 * 60 * 60;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

struct World {
    app: AppState,
    router: axum::Router,
    /// Navidrome admin.
    ada: String,
    /// Has the Manager role.
    max: String,
    /// Another manager.
    mia: String,
    /// Members.
    sam: String,
    ann: String,
}

fn world_with(app: AppState) -> World {
    let accounts = app.accounts.clone();
    let (ada, _) = accounts.signed_in("ada", true);
    let (max, _) = accounts.signed_in("max", false);
    let (mia, _) = accounts.signed_in("mia", false);
    let (sam, _) = accounts.signed_in("sam", false);
    let (ann, _) = accounts.signed_in("ann", false);
    let manager = Role::Manager.permissions().unwrap();
    accounts.set_person_permissions("max", manager);
    accounts.set_person_permissions("mia", manager);
    let router = crate::router(app.clone());
    World { app, router, ada, max, mia, sam, ann }
}

fn world() -> World {
    let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
    world_with(AppState { accounts, ..AppState::default() })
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

    async fn status(&self, method: &str, uri: &str, token: &str, body: Value) -> StatusCode {
        self.call(method, uri, token, Some(body)).await.0
    }

    fn permissions(&self, username: &str) -> Permissions {
        self.app.accounts.person(username).unwrap().permissions
    }
}

fn perms(p: Permissions) -> Value {
    json!({ "permissions": p })
}

#[tokio::test]
async fn members_cant_change_anyone() {
    let w = world();
    let member = Permissions::MEMBER;
    for (method, uri, body) in [
        ("PUT", "/api/v1/users/ann/permissions", perms(member)),
        ("PUT", "/api/v1/users/ann/role", json!({ "role": "listener" })),
        ("PUT", "/api/v1/users/ann/quota", json!({ "quota": { "albums_per_week": 1 } })),
        ("PUT", "/api/v1/users/defaults", json!({ "role": "listener" })),
        ("DELETE", "/api/v1/users/ann/sessions", Value::Null),
        ("GET", "/api/v1/users", Value::Null),
        ("GET", "/api/v1/users/defaults", Value::Null),
        ("POST", "/api/v1/users", json!({ "username": "zoe", "password": "long enough" })),
        ("DELETE", "/api/v1/users/ann", Value::Null),
        ("PUT", "/api/v1/users/ann/navidrome-admin", json!({ "admin": true })),
    ] {
        assert_eq!(w.status(method, uri, &w.sam, body).await, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    assert_eq!(w.permissions("ann"), member, "nothing changed");
}

#[tokio::test]
async fn managers_grant_only_what_they_hold_and_never_people_or_settings() {
    let w = world();
    let uri = "/api/v1/users/sam/permissions";
    let with = |change: fn(&mut Permissions)| {
        let mut p = Permissions::MEMBER;
        change(&mut p);
        perms(p)
    };

    assert_eq!(w.status("PUT", uri, &w.max, with(|p| p.approve = true)).await, StatusCode::OK);
    assert!(w.permissions("sam").approve);
    assert_eq!(w.status("PUT", uri, &w.max, with(|p| p.delete = true)).await, StatusCode::OK, "and take away");
    assert!(!w.permissions("sam").approve && w.permissions("sam").delete);

    assert_eq!(w.status("PUT", uri, &w.max, with(|p| p.people = true)).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", uri, &w.max, with(|p| p.settings = true)).await, StatusCode::FORBIDDEN);
    assert!(!w.permissions("sam").people && !w.permissions("sam").settings);

    // A manager without Soulseek can't hand it out, or take it from someone who has it.
    let no_soulseek = Permissions { soulseek: false, ..Role::Manager.permissions().unwrap() };
    w.app.accounts.set_person_permissions("max", no_soulseek);
    assert_eq!(w.status("PUT", uri, &w.max, with(|p| p.soulseek = true)).await, StatusCode::FORBIDDEN);
    w.app.accounts.set_person_permissions("ann", Permissions { soulseek: true, ..Permissions::MEMBER });
    let (status, body) = w.call("PUT", "/api/v1/users/ann/permissions", &w.max, Some(perms(Permissions::MEMBER))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "not-allowed");
    assert!(w.permissions("ann").soulseek);

    // Nor take away settings from someone a Navidrome admin gave it to.
    w.app.accounts.set_person_permissions("ann", Permissions { settings: true, ..Permissions::MEMBER });
    let status = w.status("PUT", "/api/v1/users/ann/permissions", &w.max, perms(Permissions::MEMBER)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn managers_cant_edit_themselves_admins_or_other_managers() {
    let w = world();
    let p = perms(Permissions::MEMBER);
    assert_eq!(w.status("PUT", "/api/v1/users/max/permissions", &w.max, p.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/ada/permissions", &w.max, p.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/mia/permissions", &w.max, p.clone()).await, StatusCode::FORBIDDEN);
    let quota = json!({ "quota": { "albums_per_week": 100 } });
    assert_eq!(w.status("PUT", "/api/v1/users/max/quota", &w.max, quota.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/mia/quota", &w.max, quota.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("PUT", "/api/v1/users/ada/quota", &w.max, quota).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("DELETE", "/api/v1/users/mia/sessions", &w.max, Value::Null).await, StatusCode::FORBIDDEN);
    assert_eq!(w.status("DELETE", "/api/v1/users/ada/sessions", &w.max, Value::Null).await, StatusCode::FORBIDDEN);
    assert!(w.app.accounts.authenticate(Some(&w.mia)).is_some() && w.app.accounts.authenticate(Some(&w.ada)).is_some());
    assert_eq!(w.permissions("mia"), Role::Manager.permissions().unwrap());

    // Signing a member out is fine.
    assert_eq!(w.status("DELETE", "/api/v1/users/ann/sessions", &w.max, Value::Null).await, StatusCode::OK);
    assert!(w.app.accounts.authenticate(Some(&w.ann)).is_none());
}

#[tokio::test]
async fn admins_may_grant_anything_but_admins_stay_navidromes() {
    let w = world();
    let all_but_admin = perms(Permissions::ALL);
    assert_eq!(w.status("PUT", "/api/v1/users/sam/permissions", &w.ada, all_but_admin).await, StatusCode::OK);
    assert!(w.permissions("sam").people && w.permissions("sam").settings && w.permissions("sam").manage);
    assert_eq!(
        w.status("PUT", "/api/v1/users/mia/permissions", &w.ada, perms(Permissions::MEMBER)).await,
        StatusCode::OK
    );
    let (bea, _) = w.app.accounts.signed_in("bea", true);
    let (status, body) = w.call("PUT", "/api/v1/users/bea/permissions", &w.ada, Some(perms(Permissions::NONE))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("admin")));
    assert_eq!(
        w.status("PUT", "/api/v1/users/ada/permissions", &bea, perms(Permissions::NONE)).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        w.status("PUT", "/api/v1/users/nobody/permissions", &w.ada, perms(Permissions::NONE)).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn roles_are_presets() {
    let w = world();
    let role = |r: &str| json!({ "role": r });
    assert_eq!(w.status("PUT", "/api/v1/users/sam/role", &w.max, role("listener")).await, StatusCode::OK);
    assert_eq!(w.permissions("sam"), Role::Listener.permissions().unwrap());
    assert_eq!(w.status("PUT", "/api/v1/users/sam/role", &w.max, role("member")).await, StatusCode::OK);
    assert_eq!(
        w.status("PUT", "/api/v1/users/sam/role", &w.max, role("manager")).await,
        StatusCode::FORBIDDEN,
        "has people"
    );
    assert_eq!(w.status("PUT", "/api/v1/users/sam/role", &w.ada, role("admin")).await, StatusCode::CONFLICT);
    assert_eq!(w.status("PUT", "/api/v1/users/sam/role", &w.ada, role("custom")).await, StatusCode::BAD_REQUEST);
    let (status, people) = w.call("PUT", "/api/v1/users/sam/role", &w.ada, Some(role("manager"))).await;
    assert_eq!(status, StatusCode::OK);
    let people: People = serde_json::from_value(people).unwrap();
    let role_of = |name: &str| people.people.iter().find(|p| p.username == name).unwrap().role;
    assert_eq!((role_of("sam"), role_of("ada"), role_of("ann")), (Role::Manager, Role::Admin, Role::Member));
    assert!(people.people.iter().find(|p| p.username == "sam").unwrap().permissions.manage, "old clients see manage");
}

#[tokio::test]
async fn member_defaults_shape_whoever_comes_next() {
    let w = world();
    let defaults = |body: Value| ("PUT", "/api/v1/users/defaults", body);
    let (m, u, b) = defaults(json!({ "permissions": Permissions { people: true, ..Permissions::MEMBER } }));
    assert_eq!(w.status(m, u, &w.max, b).await, StatusCode::FORBIDDEN, "managers can't hand out people");
    let (m, u, b) = defaults(json!({ "role": "admin" }));
    assert_eq!(w.status(m, u, &w.ada, b).await, StatusCode::BAD_REQUEST);
    let (m, u, b) = defaults(json!({ "role": "listener", "quota": { "albums_per_week": 5, "at_once": 2 } }));
    assert_eq!(w.status(m, u, &w.max, b).await, StatusCode::OK);

    let (_, defaults) = w.call("GET", "/api/v1/users/defaults", &w.max, None).await;
    assert_eq!(defaults["role"], "listener");
    let (zoe, _) = w.app.accounts.signed_in("zoe", false);
    let (_, me) = w.call("GET", "/api/v1/session", &zoe, None).await;
    let me: Me = serde_json::from_value(me).unwrap();
    assert_eq!((me.role, me.quota), (Role::Listener, Quota { albums_per_week: Some(5), at_once: Some(2) }));
    assert_eq!(w.permissions("sam"), Permissions::MEMBER, "people already here keep theirs");
}

#[tokio::test]
async fn quotas_refuse_with_what_was_used() {
    let w = world();
    let quota = json!({ "quota": { "albums_per_week": 2, "at_once": 1 } });
    assert_eq!(w.status("PUT", "/api/v1/users/sam/quota", &w.max, quota).await, StatusCode::OK);
    let now = now();
    // One finished this week, one from last week that no longer counts.
    w.app.downloads.insert_checked(job("j1", "sam", now - DAY, JobStatus::Imported, None), None);
    w.app.downloads.insert_checked(job("j0", "sam", now - 8 * DAY, JobStatus::Imported, None), None);

    let download = json!({ "username": "peer", "folder": "Music\\A", "title": "A", "files": [{ "path": "Music\\A\\1.flac", "size": 1 }] });
    let hunt_body = json!({ "artist": "Burial", "album": "Untrue" });
    let (status, body) = w.call("POST", "/api/v1/downloads", &w.sam, Some(download.clone())).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "within quota, so only Soulseek being off stops it: {body}");

    // A hunt on the way uses up "at once".
    w.app.hunts.insert(hunt("h1", "sam", now, HuntStatus::Searching));
    let (status, body) = w.call("POST", "/api/v1/hunts", &w.sam, Some(hunt_body.clone())).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("quota")));
    assert_eq!(body["message"], "You've had 2 albums this week.");
    let (status, body) = w.call("POST", "/api/v1/downloads", &w.sam, Some(download.clone())).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("quota")));

    let (_, me) = w.call("GET", "/api/v1/session", &w.sam, None).await;
    let me: Me = serde_json::from_value(me).unwrap();
    assert_eq!((me.albums_this_week, me.active), (2, 1));
    let (_, people) = w.call("GET", "/api/v1/users", &w.max, None).await;
    let sam = people["people"].as_array().unwrap().iter().find(|p| p["username"] == "sam").unwrap().clone();
    assert_eq!((sam["albums_this_week"].as_u64(), sam["active"].as_u64()), (Some(2), Some(1)));

    // Raising the weekly limit still leaves "at once".
    let quota = json!({ "quota": { "albums_per_week": 10, "at_once": 1 } });
    assert_eq!(w.status("PUT", "/api/v1/users/sam/quota", &w.max, quota).await, StatusCode::OK);
    let (status, body) = w.call("POST", "/api/v1/hunts", &w.sam, Some(hunt_body.clone())).await;
    assert_eq!((status, body["message"].as_str()), (StatusCode::FORBIDDEN, Some("1 already on the way.")));

    // Others, and admins, aren't held back by Sam's quota.
    let (status, _) = w.call("POST", "/api/v1/downloads", &w.ann, Some(download.clone())).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    w.app.accounts.set_person_quota("ada", Quota { albums_per_week: Some(0), at_once: Some(0) });
    let (status, _) = w.call("POST", "/api/v1/downloads", &w.ada, Some(download)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "admins have no quota");
}

#[tokio::test]
async fn split_permissions_gate_their_own_areas() {
    let w = world();
    // Approve without delete: sees Sam's download but can't cancel it.
    w.app.accounts.set_person_permissions("ann", Permissions { approve: true, ..Permissions::MEMBER });
    w.app.downloads.insert_checked(job("j1", "sam", now(), JobStatus::Ready, None), None);
    let (_, list) = w.call("GET", "/api/v1/downloads", &w.ann, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(w.status("DELETE", "/api/v1/downloads/j1", &w.ann, Value::Null).await, StatusCode::NOT_FOUND);
    // Delete without approve: can cancel it.
    w.app.accounts.set_person_permissions("ann", Permissions { delete: true, ..Permissions::MEMBER });
    assert_eq!(w.status("DELETE", "/api/v1/downloads/j1", &w.ann, Value::Null).await, StatusCode::NO_CONTENT);

    // Settings and Soulseek areas.
    let manager = &w.max;
    assert_eq!(w.call("GET", "/api/v1/setup", manager, None).await.0, StatusCode::FORBIDDEN, "managers lack settings");
    assert_eq!(w.call("GET", "/api/v1/diagnostics", manager, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        w.status("PUT", "/api/v1/users/approval", manager, json!({ "require_approval": true })).await,
        StatusCode::FORBIDDEN
    );
    assert_ne!(
        w.call("GET", "/api/v1/soulseek/uploads", manager, None).await.0,
        StatusCode::FORBIDDEN,
        "managers have soulseek"
    );
    assert_eq!(w.call("GET", "/api/v1/soulseek/uploads", &w.sam, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.call("GET", "/api/v1/soulseek/chat", &w.sam, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.call("GET", "/api/v1/library/health", &w.sam, None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn open_mode_keeps_its_single_admin() {
    let app = AppState::default();
    let router = crate::router(app);
    let call = |method: &str, uri: &str, body: Value| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let response = router.clone().oneshot(call("GET", "/api/v1/users", Value::Null)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let invite = json!({ "username": "zoe", "password": "long enough" });
    let response = router.clone().oneshot(call("POST", "/api/v1/users", invite)).await.unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT, "nothing to invite into");
    let response = router.oneshot(call("PUT", "/api/v1/users/defaults", json!({ "role": "member" }))).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

// ---- Navidrome's accounts, against a stand-in for its own API ----------------------

#[derive(Default)]
struct Fake {
    users: Vec<Value>,
    /// Every body Navidrome was sent when making or changing an account.
    received: Vec<Value>,
    next: u32,
}

type Shared = Arc<Mutex<Fake>>;

async fn fake_navidrome(users: &[(&str, bool)]) -> (String, Shared) {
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
        .route("/auth/login", post(|| async { axum::Json(json!({ "token": "t" })) }))
        .route(
            "/api/user",
            get(|State(s): State<Shared>| async move { axum::Json(Value::from(s.lock().unwrap().users.clone())) })
                .post(|State(s): State<Shared>, axum::Json(body): axum::Json<Value>| async move {
                    let mut fake = s.lock().unwrap();
                    if fake.users.iter().any(|u| u["userName"] == body["userName"]) {
                        return (
                            StatusCode::BAD_REQUEST,
                            axum::Json(json!({ "errors": { "userName": "ra.validation.unique" } })),
                        );
                    }
                    fake.next += 1;
                    let id = format!("u{}", fake.next);
                    fake.received.push(body.clone());
                    let mut stored = body;
                    stored["id"] = id.clone().into();
                    stored.as_object_mut().unwrap().remove("password");
                    fake.users.push(stored);
                    (StatusCode::OK, axum::Json(json!({ "id": id })))
                }),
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
                fake.received.push(body.clone());
                if let Some(u) = fake.users.iter_mut().find(|u| u["id"] == id.as_str()) {
                    *u = body;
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

async fn navidrome_world(extra: &[(&str, bool)]) -> (World, Shared) {
    let mut users = vec![("ada", true), ("max", false), ("mia", false), ("sam", false), ("ann", false)];
    users.extend_from_slice(extra);
    let (url, fake) = fake_navidrome(&users).await;
    let credentials = delune_navidrome::Credentials { username: "ada".into(), password: "x".into() };
    let navidrome = delune_navidrome::Client::new(&url, credentials).unwrap();
    let accounts = Arc::new(Accounts::in_memory(Some(url)));
    (world_with(AppState { accounts, navidrome: Some(navidrome), ..AppState::default() }), fake)
}

#[tokio::test]
async fn people_lists_navidrome_accounts_before_they_sign_in() {
    let (w, _) = navidrome_world(&[("tom", false)]).await;
    let (status, people) = w.call("GET", "/api/v1/users", &w.max, None).await;
    assert_eq!(status, StatusCode::OK);
    let people: People = serde_json::from_value(people).unwrap();
    let tom = people.people.iter().find(|p| p.username == "tom").expect("listed from Navidrome");
    assert_eq!((tom.last_login, tom.sessions, tom.role), (0, 0, Role::Member));

    // Their access can be set before they ever sign in, and sticks when they do.
    assert_eq!(w.status("PUT", "/api/v1/users/tom/role", &w.max, json!({ "role": "listener" })).await, StatusCode::OK);
    let (tom, _) = w.app.accounts.signed_in("tom", false);
    assert_eq!(w.app.accounts.authenticate(Some(&tom)).unwrap().permissions, Role::Listener.permissions().unwrap());
}

#[tokio::test]
async fn only_admins_invite_and_the_password_goes_only_to_navidrome() {
    let (w, fake) = navidrome_world(&[]).await;
    let invite = |password: &str| json!({ "username": "zoe", "name": "Zoe", "password": password });
    assert_eq!(w.status("POST", "/api/v1/users", &w.max, invite("correct horse")).await, StatusCode::FORBIDDEN);
    let (status, body) = w.call("POST", "/api/v1/users", &w.ada, Some(invite("short"))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("short-password")));
    assert!(fake.lock().unwrap().received.is_empty(), "nothing reached Navidrome");

    let (status, people) = w.call("POST", "/api/v1/users", &w.ada, Some(invite("correct horse"))).await;
    assert_eq!(status, StatusCode::CREATED);
    let sent = fake.lock().unwrap().received[0].clone();
    assert_eq!((sent["userName"].as_str(), sent["password"].as_str()), (Some("zoe"), Some("correct horse")));
    assert_eq!(sent["isAdmin"], false);
    let people: People = serde_json::from_value(people).unwrap();
    let zoe = people.people.iter().find(|p| p.username == "zoe").unwrap();
    assert_eq!((zoe.last_login, zoe.name.as_deref(), zoe.role), (0, Some("Zoe"), Role::Member));
    assert!(!w.app.accounts.stored_json().contains("correct horse"), "delune keeps no password");

    let (status, body) = w.call("POST", "/api/v1/users", &w.ada, Some(invite("correct horse"))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("taken")));
}

#[tokio::test]
async fn only_admins_change_admin_roles_and_never_their_own() {
    let (w, fake) = navidrome_world(&[]).await;
    let admin = json!({ "admin": true });
    assert_eq!(
        w.status("PUT", "/api/v1/users/sam/navidrome-admin", &w.max, admin.clone()).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.status("PUT", "/api/v1/users/ada/navidrome-admin", &w.ada, json!({ "admin": false })).await,
        StatusCode::FORBIDDEN
    );
    assert!(fake.lock().unwrap().received.is_empty());

    assert_eq!(w.status("PUT", "/api/v1/users/sam/navidrome-admin", &w.ada, admin).await, StatusCode::OK);
    let sent = fake.lock().unwrap().received[0].clone();
    assert_eq!((sent["userName"].as_str(), sent["isAdmin"].as_bool()), (Some("sam"), Some(true)));
    assert!(sent.get("password").is_none(), "the password is left alone");
    assert!(w.app.accounts.authenticate(Some(&w.sam)).unwrap().admin);
    assert_eq!(
        w.status("PUT", "/api/v1/users/nobody/navidrome-admin", &w.ada, json!({ "admin": true })).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn removing_someone_signs_them_out_and_only_admins_may() {
    let (w, fake) = navidrome_world(&[]).await;
    assert_eq!(w.status("DELETE", "/api/v1/users/sam", &w.max, Value::Null).await, StatusCode::FORBIDDEN);
    assert_eq!(
        w.status("DELETE", "/api/v1/users/ada", &w.ada, Value::Null).await,
        StatusCode::FORBIDDEN,
        "not yourself"
    );
    assert!(w.app.accounts.authenticate(Some(&w.sam)).is_some());

    assert_eq!(w.status("DELETE", "/api/v1/users/sam", &w.ada, Value::Null).await, StatusCode::OK);
    assert!(w.app.accounts.authenticate(Some(&w.sam)).is_none(), "signed out");
    assert!(!fake.lock().unwrap().users.iter().any(|u| u["userName"] == "sam"), "gone from Navidrome");
    assert_eq!(w.status("DELETE", "/api/v1/users/sam", &w.ada, Value::Null).await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn someone_deleted_in_navidrome_is_signed_out() {
    let (w, fake) = navidrome_world(&[]).await;
    fake.lock().unwrap().users.retain(|u| u["userName"] != "ann");
    assert!(w.app.accounts.authenticate(Some(&w.ann)).is_some());
    let (_, people) = w.call("GET", "/api/v1/users", &w.max, None).await;
    assert!(!people["people"].as_array().unwrap().iter().any(|p| p["username"] == "ann"));
    assert!(w.app.accounts.authenticate(Some(&w.ann)).is_none(), "their session ended");
    assert!(w.app.accounts.authenticate(Some(&w.sam)).is_some(), "everyone else's didn't");
}
