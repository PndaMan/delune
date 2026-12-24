//! A push relay, so delune servers without the app's APNs key can still reach the
//! delune iPhone app.
//!
//! Apple only takes pushes for an app from the team that signed it. Whoever holds that
//! key runs `delune relay` somewhere public; everyone else sets `DELUNE_PUSH_RELAY` to its
//! address. A server registers itself the first time it needs to push and gets its own
//! secret; after that it sends the relay a device token and the notification's text, and
//! the relay signs and forwards it. The relay keeps no device tokens and no messages:
//! only which servers registered and how much they sent.
//!
//! Relay settings: the same `DELUNE_APNS_*` key settings as a server, plus
//! `DELUNE_RELAY_INVITE` to require a shared code to register (open when unset).
//! Server settings: `DELUNE_PUSH_RELAY` (its address) and `DELUNE_PUSH_RELAY_INVITE`.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use delune_core::api::ApiError;
use serde::{Deserialize, Serialize};

use crate::apns::{self, Environment, Key, Outcome};
use crate::store::Database;

/// Pushes one server may send an hour.
const PUSHES_PER_HOUR: u32 = 600;
/// Registrations one address may make an hour, and all addresses together.
const REGISTRATIONS_PER_ADDRESS: u32 = 5;
const REGISTRATIONS_PER_HOUR: u32 = 100;
const MAX_TITLE: usize = 200;
const MAX_BODY: usize = 1000;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn sha256_hex(value: &str) -> String {
    hex(digest(&SHA256, value.as_bytes()).as_ref())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// One notification, as a server hands it to the relay. The relay builds Apple's
/// payload itself, so a server can't send anything but a delune notification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub token: String,
    pub environment: Environment,
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    /// The inbox notification's id, so the app can remove it once read.
    #[serde(default)]
    pub id: Option<String>,
    /// The Explore pick it offers Get best copy for.
    #[serde(default)]
    pub pick: Option<String>,
}

impl Message {
    fn check(&self) -> Result<(), &'static str> {
        let token_ok = (32..=200).contains(&self.token.len()) && self.token.chars().all(|c| c.is_ascii_hexdigit());
        if !token_ok {
            return Err("That isn't an Apple device token.");
        }
        if self.title.trim().is_empty() || self.title.chars().count() > MAX_TITLE {
            return Err("The title is empty or too long.");
        }
        if self.body.as_ref().is_some_and(|b| b.chars().count() > MAX_BODY) {
            return Err("The body is too long.");
        }
        let kind_ok = |k: &String| k.len() <= 40 && k.chars().all(|c| c.is_ascii_lowercase() || c == '-');
        if self.kind.as_ref().is_some_and(|k| !kind_ok(k)) {
            return Err("That isn't a notification kind.");
        }
        if self.id.as_deref().is_some_and(|id| !apns::valid_id(id)) {
            return Err("That isn't a notification id.");
        }
        if self.pick.as_deref().is_some_and(|pick| !apns::valid_pick(pick)) {
            return Err("That isn't a pick.");
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Registered {
    id: String,
    secret: String,
    topic: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Registration {
    #[serde(default)]
    invite: Option<String>,
    #[serde(default)]
    label: Option<String>,
}

// ---------------------------------------------------------------- server side --

/// What this server was given when it registered with a relay.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Credentials {
    url: String,
    id: String,
    secret: String,
    #[serde(default)]
    topic: Option<String>,
}

/// A delune server's connection to a push relay.
#[derive(Debug)]
pub struct RelayClient {
    url: String,
    invite: Option<String>,
    db: Arc<Database>,
    credentials: Mutex<Option<Credentials>>,
    /// Only one registration at a time.
    registering: tokio::sync::Mutex<()>,
}

impl RelayClient {
    /// From `DELUNE_PUSH_RELAY`, when it's set and usable.
    #[must_use]
    pub fn from_env(db: &Arc<Database>) -> Option<Self> {
        let var = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let url = var("DELUNE_PUSH_RELAY")?;
        match Self::new(&url, var("DELUNE_PUSH_RELAY_INVITE"), db) {
            Ok(client) => {
                tracing::info!(relay = %client.url, "iPhone push notifications go through a relay");
                Some(client)
            }
            Err(problem) => {
                tracing::error!("iPhone push notifications are off: {problem}");
                None
            }
        }
    }

    fn new(url: &str, invite: Option<String>, db: &Arc<Database>) -> Result<Self, String> {
        let parsed = url::Url::parse(url).map_err(|_| format!("DELUNE_PUSH_RELAY (“{url}”) isn't a web address"))?;
        let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        if parsed.scheme() != "https" && !(local && parsed.scheme() == "http") {
            return Err("DELUNE_PUSH_RELAY must be an https:// address".into());
        }
        let url = url.trim_end_matches('/').to_owned();
        let saved: Option<Credentials> = db.load("push-relay");
        Ok(Self {
            credentials: Mutex::new(saved.filter(|c| c.url == url)),
            url,
            invite,
            db: db.clone(),
            registering: tokio::sync::Mutex::new(()),
        })
    }

    fn saved(&self) -> Option<Credentials> {
        self.credentials.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set(&self, credentials: Option<Credentials>) {
        match &credentials {
            Some(c) => {
                self.db.save("push-relay", c);
            }
            None => {
                self.db.save("push-relay", &serde_json::Value::Null);
            }
        }
        *self.credentials.lock().unwrap_or_else(PoisonError::into_inner) = credentials;
    }

    /// Whether the relay answers, for the services page.
    pub(crate) async fn reachable(&self, http: &reqwest::Client) -> Result<(), String> {
        let response = http
            .get(format!("{}/relay/v1", self.url))
            .send()
            .await
            .map_err(|e| crate::services::http_reason(&e.without_url()))?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("The push relay answered {}", response.status().as_u16()))
        }
    }

    /// The bundle ID the relay pushes for, once registered.
    #[must_use]
    pub fn topic(&self) -> Option<String> {
        self.saved().and_then(|c| c.topic)
    }

    async fn register(&self, http: &reqwest::Client) -> Result<Credentials, String> {
        let _one = self.registering.lock().await;
        if let Some(c) = self.saved() {
            return Ok(c);
        }
        let label = std::env::var("HOSTNAME").ok();
        let response = http
            .post(format!("{}/relay/v1/servers", self.url))
            .timeout(Duration::from_secs(15))
            .json(&Registration { invite: self.invite.clone(), label })
            .send()
            .await
            .map_err(|e| format!("couldn't reach the push relay: {e}"))?;
        let status = response.status();
        if !status.is_success() {
            let message = response.json::<ApiError>().await.map(|e| e.message).unwrap_or_default();
            return Err(format!("the push relay refused to register this server ({status}): {message}"));
        }
        let registered: Registered =
            response.json().await.map_err(|_| "the push relay answered something unexpected".to_owned())?;
        let credentials = Credentials {
            url: self.url.clone(),
            id: registered.id,
            secret: registered.secret,
            topic: registered.topic,
        };
        self.set(Some(credentials.clone()));
        tracing::info!(relay = %self.url, "registered with the push relay");
        Ok(credentials)
    }

    /// Hand one notification to the relay.
    pub(crate) async fn send(&self, http: &reqwest::Client, message: &Message) -> Outcome {
        for attempt in 0..2 {
            let credentials = match self.saved() {
                Some(c) => c,
                None => match self.register(http).await {
                    Ok(c) => c,
                    Err(problem) => return Outcome::Failed(problem),
                },
            };
            let response = http
                .post(format!("{}/relay/v1/push", self.url))
                .timeout(Duration::from_secs(20))
                .bearer_auth(format!("{}.{}", credentials.id, credentials.secret))
                .json(message)
                .send()
                .await;
            match response {
                Ok(r) if r.status().is_success() => {
                    return r
                        .json::<Outcome>()
                        .await
                        .unwrap_or_else(|_| Outcome::Failed("the push relay answered something unexpected".into()));
                }
                // The relay doesn't know us (any more): register again, once.
                Ok(r) if r.status() == StatusCode::UNAUTHORIZED && attempt == 0 => self.set(None),
                Ok(r) if r.status() == StatusCode::TOO_MANY_REQUESTS => {
                    return Outcome::Failed("the push relay is limiting this server; try again later".into());
                }
                Ok(r) => return Outcome::Failed(format!("the push relay answered {}", r.status())),
                Err(e) => return Outcome::Failed(format!("couldn't reach the push relay: {e}")),
            }
        }
        Outcome::Failed("the push relay didn't accept this server".into())
    }
}

// ----------------------------------------------------------------- relay side --

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Member {
    /// SHA-256 of the secret; the secret itself is only ever sent once.
    secret_sha256: String,
    label: Option<String>,
    registered_at: u64,
    #[serde(default)]
    sent: u64,
    #[serde(default)]
    last_used: Option<u64>,
}

/// Counts per hour, for rate limits.
#[derive(Debug, Default)]
struct Counter {
    counts: HashMap<String, (u64, u32)>,
}

impl Counter {
    /// Count one for `key` this hour; false once it's over `limit`.
    fn take(&mut self, key: &str, limit: u32, now: u64) -> bool {
        let hour = now / 3600;
        self.counts.retain(|_, (h, _)| *h == hour);
        let entry = self.counts.entry(key.to_owned()).or_insert((hour, 0));
        if entry.1 >= limit {
            return false;
        }
        entry.1 += 1;
        true
    }
}

#[derive(Debug)]
struct RelayState {
    key: Key,
    db: Database,
    invite: Option<String>,
    http: reqwest::Client,
    members: Mutex<BTreeMap<String, Member>>,
    limits: Mutex<Counter>,
}

type Shared = Arc<RelayState>;

impl RelayState {
    fn save(&self, members: &BTreeMap<String, Member>) {
        self.db.save("relay-members", members);
    }

    /// Who's asking, from `Authorization: Bearer <id>.<secret>`.
    fn member(&self, headers: &HeaderMap) -> Option<String> {
        let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")?;
        let (id, secret) = value.trim().split_once('.')?;
        let members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        let member = members.get(id)?;
        let given = sha256_hex(secret);
        aws_lc_rs::constant_time::verify_slices_are_equal(given.as_bytes(), member.secret_sha256.as_bytes())
            .ok()
            .map(|()| id.to_owned())
    }
}

#[derive(Debug, Serialize)]
struct Info {
    name: &'static str,
    topic: String,
    invite_only: bool,
}

async fn info(State(relay): State<Shared>) -> Json<Info> {
    Json(Info { name: "delune-relay", topic: relay.key.topic().to_owned(), invite_only: relay.invite.is_some() })
}

async fn health() -> Json<delune_core::api::Health> {
    Json(delune_core::api::Health {
        name: "delune".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        commit: None,
        status: delune_core::api::HealthStatus::Ok,
    })
}

async fn register(
    State(relay): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<Registration>,
) -> Response {
    if let Some(invite) = &relay.invite {
        let given = sha256_hex(request.invite.as_deref().unwrap_or(""));
        if aws_lc_rs::constant_time::verify_slices_are_equal(given.as_bytes(), sha256_hex(invite).as_bytes()).is_err() {
            return error(StatusCode::FORBIDDEN, "invite-required", "This relay needs an invite code to register.");
        }
    }
    let at = now();
    {
        let ip: IpAddr = peer.ip();
        let mut limits = relay.limits.lock().unwrap_or_else(PoisonError::into_inner);
        if !limits.take(&format!("reg:{ip}"), REGISTRATIONS_PER_ADDRESS, at)
            || !limits.take("reg:all", REGISTRATIONS_PER_HOUR, at)
        {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "too-many-registrations",
                "Too many registrations; try later.",
            );
        }
    }
    let mut bytes = [0u8; 32];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "no-randomness", "Couldn't make a secret.");
    }
    let secret = URL_SAFE_NO_PAD.encode(bytes);
    let id = crate::store::new_id("s");
    let label = request.label.map(|l| l.chars().take(80).collect());
    {
        let mut members = relay.members.lock().unwrap_or_else(PoisonError::into_inner);
        members.insert(
            id.clone(),
            Member { secret_sha256: sha256_hex(&secret), label, registered_at: at, sent: 0, last_used: None },
        );
        relay.save(&members);
    }
    tracing::info!(server = %id, "a server registered");
    (StatusCode::CREATED, Json(Registered { id, secret, topic: Some(relay.key.topic().to_owned()) })).into_response()
}

async fn push(State(relay): State<Shared>, headers: HeaderMap, Json(message): Json<Message>) -> Response {
    let Some(id) = relay.member(&headers) else {
        return error(StatusCode::UNAUTHORIZED, "unknown-server", "Register this server first.");
    };
    if let Err(problem) = message.check() {
        return error(StatusCode::BAD_REQUEST, "bad-message", problem);
    }
    let at = now();
    if !relay.limits.lock().unwrap_or_else(PoisonError::into_inner).take(&id, PUSHES_PER_HOUR, at) {
        return error(StatusCode::TOO_MANY_REQUESTS, "too-many-pushes", "This server has sent too many this hour.");
    }
    let link = message.link.as_deref().filter(|l| l.starts_with('/'));
    let body = apns::payload(
        message.id.as_deref(),
        &message.title,
        message.body.as_deref(),
        link,
        message.kind.as_deref(),
        message.pick.as_deref(),
    );
    let token = message.token.to_ascii_lowercase();
    let outcome = apns::push(&relay.http, &relay.key, &token, message.environment, &body).await;
    {
        let mut members = relay.members.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(member) = members.get_mut(&id) {
            member.sent += u64::from(outcome == Outcome::Delivered);
            member.last_used = Some(at);
        }
        relay.save(&members);
    }
    Json(outcome).into_response()
}

fn router(state: Shared) -> Router {
    Router::new()
        .route("/relay/v1", get(info))
        .route("/relay/v1/servers", post(register))
        .route("/relay/v1/push", post(push))
        .route("/api/v1/health", get(health))
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .with_state(state)
}

/// Run a push relay on `addr`, keeping its list of servers in `data_dir`.
///
/// # Errors
///
/// When the APNs key isn't set up, the data folder can't be opened, or the address is taken.
pub async fn serve(addr: SocketAddr, data_dir: &Path) -> std::io::Result<()> {
    let key = Key::from_env().map_err(std::io::Error::other)?.ok_or_else(|| {
        std::io::Error::other("a relay needs DELUNE_APNS_KEY_FILE, DELUNE_APNS_KEY_ID and DELUNE_APNS_TEAM_ID")
    })?;
    std::fs::create_dir_all(data_dir)?;
    let db = Database::open(data_dir).map_err(std::io::Error::other)?;
    let members = db.load("relay-members").unwrap_or_default();
    let invite = std::env::var("DELUNE_RELAY_INVITE").ok().filter(|v| !v.trim().is_empty());
    let http = reqwest::Client::builder()
        .user_agent(concat!("delune-relay/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(std::io::Error::other)?;
    let state = Arc::new(RelayState {
        key,
        db,
        invite,
        http,
        members: Mutex::new(members),
        limits: Mutex::new(Counter::default()),
    });
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(address = %listener.local_addr()?, topic = %state.key.topic(), "delune push relay listening");
    axum::serve(listener, router(state).into_make_service_with_connect_info::<SocketAddr>()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> Message {
        Message {
            token: "ab".repeat(32),
            environment: Environment::Production,
            title: "OK Computer is ready".into(),
            body: None,
            link: Some("/review".into()),
            kind: Some("review-ready".into()),
            id: Some("n19a2b3c40001".into()),
            pick: None,
        }
    }

    #[test]
    fn only_delune_shaped_messages_are_relayed() {
        assert!(message().check().is_ok());
        assert!(Message { token: "nothex".into(), ..message() }.check().is_err());
        assert!(Message { title: " ".into(), ..message() }.check().is_err());
        assert!(Message { title: "x".repeat(MAX_TITLE + 1), ..message() }.check().is_err());
        assert!(Message { kind: Some("<script>".into()), ..message() }.check().is_err());
        assert!(Message { id: Some("<script>".into()), ..message() }.check().is_err());
        assert!(Message { id: None, ..message() }.check().is_ok(), "older servers send no id");
        assert!(Message { pick: Some("release:302127".into()), ..message() }.check().is_ok());
        assert!(Message { pick: Some("../x".into()), ..message() }.check().is_err());
    }

    #[test]
    fn rate_limits_reset_each_hour() {
        let mut counter = Counter::default();
        assert!(counter.take("s1", 2, 3600));
        assert!(counter.take("s1", 2, 3601));
        assert!(!counter.take("s1", 2, 3602));
        assert!(counter.take("s2", 2, 3602), "per server");
        assert!(counter.take("s1", 2, 7200), "a new hour");
    }

    #[test]
    fn clients_only_talk_to_https_relays() {
        let db = Arc::new(Database::in_memory());
        assert!(RelayClient::new("https://relay.example.com/", None, &db).is_ok());
        assert!(RelayClient::new("http://localhost:7475", None, &db).is_ok());
        assert!(RelayClient::new("http://relay.example.com", None, &db).is_err());
        assert!(RelayClient::new("not a url", None, &db).is_err());
    }

    fn test_relay(invite: Option<&str>) -> Router {
        use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new()).unwrap();
        let pem = base64::engine::general_purpose::STANDARD.encode(doc.as_ref());
        let state = Arc::new(RelayState {
            key: Key::new(&pem, "ABC123DEFG", "TEAM123456", "com.pndaman.delune").unwrap(),
            db: Database::in_memory(),
            invite: invite.map(str::to_owned),
            http: reqwest::Client::new(),
            members: Mutex::default(),
            limits: Mutex::default(),
        });
        router(state).layer(axum::extract::connect_info::MockConnectInfo(SocketAddr::from(([10, 0, 0, 9], 1234))))
    }

    async fn call(
        app: &Router,
        path: &str,
        auth: Option<&str>,
        body: &serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        use http_body_util::BodyExt as _;
        use tower::ServiceExt as _;
        let mut request = axum::http::Request::post(path).header(header::CONTENT_TYPE, "application/json");
        if let Some(auth) = auth {
            request = request.header(header::AUTHORIZATION, format!("Bearer {auth}"));
        }
        let response =
            app.clone().oneshot(request.body(axum::body::Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn servers_register_once_and_only_their_secret_works() {
        let app = test_relay(None);
        let (status, registered) = call(&app, "/relay/v1/servers", None, &serde_json::json!({ "label": "home" })).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(registered["topic"], "com.pndaman.delune");
        let id = registered["id"].as_str().unwrap();
        let secret = registered["secret"].as_str().unwrap();

        let message = serde_json::to_value(message()).unwrap();
        let (status, _) = call(&app, "/relay/v1/push", None, &message).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call(&app, "/relay/v1/push", Some(&format!("{id}.wrong")), &message).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        // Accepted, then refused for its content: never reaches Apple in a test.
        let bad = serde_json::json!({ "token": "zz", "environment": "production", "title": "x" });
        let (status, body) = call(&app, "/relay/v1/push", Some(&format!("{id}.{secret}")), &bad).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("bad-message")));

        for _ in 1..REGISTRATIONS_PER_ADDRESS {
            assert_eq!(call(&app, "/relay/v1/servers", None, &serde_json::json!({})).await.0, StatusCode::CREATED);
        }
        let (status, _) = call(&app, "/relay/v1/servers", None, &serde_json::json!({})).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "one address can't register endlessly");
    }

    #[tokio::test]
    async fn an_invite_only_relay_needs_the_code() {
        let app = test_relay(Some("moonlight"));
        let (status, _) = call(&app, "/relay/v1/servers", None, &serde_json::json!({ "invite": "sunlight" })).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(&app, "/relay/v1/servers", None, &serde_json::json!({ "invite": "moonlight" })).await;
        assert_eq!(status, StatusCode::CREATED);
    }

    #[test]
    fn outcomes_round_trip_on_the_wire() {
        for outcome in [Outcome::Delivered, Outcome::Gone, Outcome::Failed("nope".into())] {
            let json = serde_json::to_string(&outcome).unwrap();
            assert_eq!(serde_json::from_str::<Outcome>(&json).unwrap(), outcome, "{json}");
        }
    }
}
