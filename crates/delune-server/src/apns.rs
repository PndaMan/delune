//! Apple push notifications for the delune iPhone app.
//!
//! The app registers its device token here; delune then sends the few notifications
//! that matter (an album is ready, a download gave up, a request needs a decision)
//! straight to Apple, signed with the APNs key of the team that signed the app.
//!
//! Off unless the server is given that key:
//!
//! - `DELUNE_APNS_KEY_FILE`: the `.p8` key file (or `DELUNE_APNS_KEY` with its contents)
//! - `DELUNE_APNS_KEY_ID`: the key's ten-character ID
//! - `DELUNE_APNS_TEAM_ID`: the Apple developer team ID
//! - `DELUNE_APNS_TOPIC`: the app's bundle ID (default `com.pndaman.delune`)
//!
//! Sideloaded copies of the app are re-signed by someone else's
//! team, so Apple won't accept pushes for them from this key; the app notices and falls
//! back to checking in the background.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use delune_core::api::{AlertTestResult, ApiError, NotificationKind};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

/// Devices kept per person.
const MAX_DEVICES: usize = 10;
/// Apple accepts a token for an hour and refuses one refreshed more than every 20 minutes.
const TOKEN_LIFETIME: u64 = 45 * 60;
const DEFAULT_TOPIC: &str = "com.pndaman.delune";

/// Whether a kind of notification is worth a buzz in someone's pocket. Everything else
/// stays in delune's own inbox (and web push, ntfy, Discord, if they set those up).
#[must_use]
pub fn worth_pushing(kind: Option<NotificationKind>) -> bool {
    match kind {
        // A test someone asked for.
        None => true,
        Some(kind) => matches!(
            kind,
            NotificationKind::ReviewReady
                | NotificationKind::DownloadFailed
                | NotificationKind::RequestNew
                | NotificationKind::PickACopy
                | NotificationKind::PlaylistDone
                | NotificationKind::ServerProblem
                | NotificationKind::NewRelease
                | NotificationKind::Concert
                | NotificationKind::DiaryAdded
                | NotificationKind::UpgradeFound
        ),
    }
}

/// The key delune signs with, from the environment.
pub(crate) struct Key {
    pair: EcdsaKeyPair,
    id: String,
    team_id: String,
    topic: String,
    /// The signed token and when it was made, reused until it's 45 minutes old.
    token: Mutex<Option<(String, u64)>>,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key").field("id", &self.id).field("topic", &self.topic).finish_non_exhaustive()
    }
}

/// Read a `.p8` file's contents: PEM, or the bare base64 inside it.
fn pkcs8_from_pem(text: &str) -> Result<Vec<u8>, String> {
    let body: String = text.lines().filter(|l| !l.starts_with("-----")).map(str::trim).collect();
    STANDARD.decode(body).map_err(|_| "the APNs key isn't a .p8 file".to_owned())
}

impl Key {
    pub(crate) fn new(pem: &str, key_id: &str, team_id: &str, topic: &str) -> Result<Self, String> {
        let der = pkcs8_from_pem(pem)?;
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der)
            .map_err(|_| "the APNs key isn't a P-256 private key (.p8 from Apple)".to_owned())?;
        let valid_id = |id: &str| id.len() == 10 && id.chars().all(|c| c.is_ascii_alphanumeric());
        if !valid_id(key_id) {
            return Err("DELUNE_APNS_KEY_ID should be the ten-character key ID".into());
        }
        if !valid_id(team_id) {
            return Err("DELUNE_APNS_TEAM_ID should be the ten-character team ID".into());
        }
        Ok(Self {
            pair,
            id: key_id.to_owned(),
            team_id: team_id.to_owned(),
            topic: topic.to_owned(),
            token: Mutex::new(None),
        })
    }

    /// From `DELUNE_APNS_*`. `Ok(None)` when push isn't set up at all.
    pub(crate) fn from_env() -> Result<Option<Self>, String> {
        let var = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let pem = match (var("DELUNE_APNS_KEY"), var("DELUNE_APNS_KEY_FILE")) {
            (Some(pem), _) => pem,
            (None, Some(path)) => {
                std::fs::read_to_string(&path).map_err(|e| format!("can't read DELUNE_APNS_KEY_FILE ({path}): {e}"))?
            }
            (None, None) => return Ok(None),
        };
        let key_id = var("DELUNE_APNS_KEY_ID").ok_or("DELUNE_APNS_KEY_ID is missing")?;
        let team_id = var("DELUNE_APNS_TEAM_ID").ok_or("DELUNE_APNS_TEAM_ID is missing")?;
        let topic = var("DELUNE_APNS_TOPIC").unwrap_or_else(|| DEFAULT_TOPIC.into());
        Self::new(&pem, &key_id, &team_id, &topic).map(Some)
    }

    pub(crate) fn topic(&self) -> &str {
        &self.topic
    }

    /// The provider token (an ES256 JWT), made fresh when the last is getting old.
    fn bearer(&self, now: u64) -> Result<String, String> {
        let mut cached = self.token.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((token, made)) = cached.as_ref()
            && now.saturating_sub(*made) < TOKEN_LIFETIME
        {
            return Ok(token.clone());
        }
        let header = URL_SAFE_NO_PAD.encode(serde_json::json!({ "alg": "ES256", "kid": self.id }).to_string());
        let claims = URL_SAFE_NO_PAD.encode(serde_json::json!({ "iss": self.team_id, "iat": now }).to_string());
        let input = format!("{header}.{claims}");
        let signature = self.pair.sign(&SystemRandom::new(), input.as_bytes()).map_err(|e| e.to_string())?;
        let token = format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()));
        *cached = Some((token.clone(), now));
        Ok(token)
    }
}

/// Which of Apple's push services a token belongs to: development builds use the
/// sandbox; beta, ad hoc and App Store builds use production.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Sandbox,
    Production,
}

impl Environment {
    const fn host(self) -> &'static str {
        match self {
            Self::Sandbox => "https://api.sandbox.push.apple.com",
            Self::Production => "https://api.push.apple.com",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Device {
    token: String,
    environment: Environment,
    label: String,
    added_at: u64,
}

#[derive(Debug, Default)]
pub struct Apns {
    store: Option<Arc<Database>>,
    key: Option<Key>,
    /// Without a key of its own, delune can send through a relay that has one.
    relay: Option<crate::relay::RelayClient>,
    /// Device tokens per person.
    devices: Mutex<BTreeMap<String, Vec<Device>>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Apns {
    /// Load registered devices and the key from the environment. A key that's set but
    /// unusable is logged loudly once and push stays off; nothing else is affected.
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let key = match Key::from_env() {
            Ok(Some(key)) => {
                tracing::info!(topic = %key.topic, "iPhone push notifications are on");
                Some(key)
            }
            Ok(None) => None,
            Err(problem) => {
                tracing::error!("iPhone push notifications are off: {problem}");
                None
            }
        };
        let relay = if key.is_none() { crate::relay::RelayClient::from_env(db) } else { None };
        let devices = db.load("apns-devices").unwrap_or_default();
        Self { store: Some(db.clone()), key, relay, devices: Mutex::new(devices) }
    }

    /// Whether iPhone push is set up: a key of its own, or a relay.
    pub(crate) fn configured(&self) -> bool {
        self.available()
    }

    /// Whether pushes could go out now, for the services page: the key signs, and Apple
    /// (or the relay) answers. Nothing is sent to anyone.
    pub(crate) async fn check(&self, http: &reqwest::Client) -> Result<(), String> {
        if let Some(key) = &self.key {
            key.bearer(now()).map_err(|_| "The APNs key couldn't sign a token".to_owned())?;
            // Any answer means Apple is reachable; without a device it can only say no.
            http.get(Environment::Production.host())
                .send()
                .await
                .map(|_| ())
                .map_err(|e| crate::services::http_reason(&e.without_url()))
        } else if let Some(relay) = &self.relay {
            relay.reachable(http).await
        } else {
            Err("Not set up".into())
        }
    }

    /// Whether pushes can go anywhere: a key of its own, or a relay.
    fn available(&self) -> bool {
        self.key.is_some() || self.relay.is_some()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<Device>>> {
        self.devices.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, devices: &BTreeMap<String, Vec<Device>>) {
        if let Some(db) = &self.store {
            db.save("apns-devices", devices);
        }
    }

    fn forget(&self, username: &str, tokens: &[String]) {
        if tokens.is_empty() {
            return;
        }
        let mut all = self.lock();
        if let Some(mine) = all.get_mut(username) {
            mine.retain(|d| !tokens.contains(&d.token));
        }
        self.save(&all);
    }

    fn register(&self, username: &str, device: Device) {
        let mut all = self.lock();
        // A token belongs to one phone: whoever registers it last gets its notifications.
        for mine in all.values_mut() {
            mine.retain(|d| d.token != device.token);
        }
        let mine = all.entry(username.to_owned()).or_default();
        mine.push(device);
        let excess = mine.len().saturating_sub(MAX_DEVICES);
        mine.drain(..excess);
        all.retain(|_, v| !v.is_empty());
        self.save(&all);
    }
}

/// A kind's name on the wire, such as `review-ready`.
pub(crate) fn kind_name(kind: NotificationKind) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| format!("{kind:?}"))
}

/// Whether `id` looks like an inbox notification's id, so it's safe to pass on.
pub(crate) fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Whether `pick` looks like an Explore pick's id (`release:302127`), so it's safe to pass on.
pub(crate) fn valid_pick(pick: &str) -> bool {
    (1..=64).contains(&pick.len()) && pick.chars().all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '-')
}

/// The notification category whose actions are Get best copy and Open. The app registers it.
pub(crate) const PICK_CATEGORY: &str = "pick";

/// The body Apple delivers to the app. `link` is a web-UI path the app maps to a screen;
/// `id` is the inbox notification it came from, so the app can remove it when it's read.
/// `pick` is the Explore pick it offers, which makes it a [`PICK_CATEGORY`] notification.
pub(crate) fn payload(
    id: Option<&str>,
    title: &str,
    detail: Option<&str>,
    link: Option<&str>,
    kind: Option<&str>,
    pick: Option<&str>,
) -> String {
    let mut alert = serde_json::json!({ "title": title });
    if let Some(detail) = detail {
        alert["body"] = detail.into();
    }
    let mut aps = serde_json::json!({ "alert": alert, "sound": "default" });
    if let Some(kind) = &kind {
        aps["thread-id"] = (*kind).into();
    }
    let pick = pick.filter(|p| valid_pick(p));
    if pick.is_some() {
        aps["category"] = PICK_CATEGORY.into();
    }
    let mut body = serde_json::json!({
        "aps": aps,
        "link": link.filter(|l| l.starts_with('/')).unwrap_or("/"),
        "kind": kind,
    });
    if let Some(id) = id.filter(|id| valid_id(id)) {
        body["id"] = id.into();
    }
    if let Some(pick) = pick {
        body["pick"] = pick.into();
    }
    body.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", content = "message", rename_all = "lowercase")]
pub(crate) enum Outcome {
    Delivered,
    /// The token is no good any more: the app was removed, or it's for the other environment.
    Gone,
    Failed(String),
}

/// Send one notification straight to Apple.
pub(crate) async fn push(
    http: &reqwest::Client,
    key: &Key,
    token: &str,
    environment: Environment,
    body: &str,
) -> Outcome {
    let bearer = match key.bearer(now()) {
        Ok(b) => b,
        Err(e) => return Outcome::Failed(e),
    };
    let url = format!("{}/3/device/{token}", environment.host());
    let request = http
        .post(url)
        .version(reqwest::Version::HTTP_2)
        .timeout(Duration::from_secs(15))
        .bearer_auth(bearer)
        .header("apns-topic", &key.topic)
        .header("apns-push-type", "alert")
        .header("apns-priority", "10")
        .header("content-type", "application/json")
        .body(body.to_owned());
    match request.send().await {
        Ok(r) if r.status().is_success() => Outcome::Delivered,
        Ok(r) => {
            let status = r.status();
            let reason = r
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|v| v.get("reason").and_then(|r| r.as_str()).map(str::to_owned))
                .unwrap_or_default();
            if status == StatusCode::GONE
                || matches!(reason.as_str(), "BadDeviceToken" | "Unregistered" | "DeviceTokenNotForTopic")
            {
                Outcome::Gone
            } else {
                Outcome::Failed(format!("Apple answered {status} {reason}").trim().to_owned())
            }
        }
        Err(e) if e.is_timeout() => Outcome::Failed("Apple didn't answer in time".into()),
        Err(e) => Outcome::Failed(e.to_string()),
    }
}

/// One notification on its way to someone's iPhones.
pub(crate) struct Push<'a> {
    /// The inbox notification's id, if it came from the inbox.
    pub id: Option<&'a str>,
    pub kind: Option<NotificationKind>,
    pub title: &'a str,
    pub detail: Option<&'a str>,
    pub link: Option<&'a str>,
    /// The Explore pick it offers Get best copy for.
    pub pick: Option<&'a str>,
}

/// Send to every iPhone `username` registered, if this kind is worth it.
pub(crate) async fn deliver(
    app: &AppState,
    http: &reqwest::Client,
    username: &str,
    note: Push<'_>,
) -> Vec<AlertTestResult> {
    let Push { id, kind, title, detail, link, pick } = note;
    let apns = &app.alerts.apns;
    if !apns.available() || !worth_pushing(kind) {
        return Vec::new();
    }
    let devices = apns.lock().get(username).cloned().unwrap_or_default();
    let kind = kind.map(kind_name);
    let body = payload(id, title, detail, link, kind.as_deref(), pick);
    let mut gone = Vec::new();
    let mut results = Vec::new();
    for device in &devices {
        let outcome = match (&apns.key, &apns.relay) {
            (Some(key), _) => push(http, key, &device.token, device.environment, &body).await,
            (None, Some(relay)) => {
                let message = crate::relay::Message {
                    token: device.token.clone(),
                    environment: device.environment,
                    title: title.to_owned(),
                    body: detail.map(str::to_owned),
                    link: link.map(str::to_owned),
                    kind: kind.clone(),
                    id: id.map(str::to_owned),
                    pick: pick.map(str::to_owned),
                };
                relay.send(http, &message).await
            }
            (None, None) => break,
        };
        if outcome == Outcome::Gone {
            gone.push(device.token.clone());
        }
        if let Outcome::Failed(problem) = &outcome {
            tracing::warn!(device = %device.label, %problem, "couldn't send an iPhone notification");
        }
        results.push(AlertTestResult {
            channel: format!("iPhone: {}", device.label),
            ok: outcome == Outcome::Delivered,
            message: match outcome {
                Outcome::Delivered => "Sent".into(),
                Outcome::Gone => "This iPhone no longer takes notifications, so it was removed".into(),
                Outcome::Failed(problem) => problem,
            },
        });
    }
    apns.forget(username, &gone);
    results
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Whether this server can send iPhone notifications.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ApnsStatus {
    pub available: bool,
    /// The bundle ID pushes are sent for.
    pub topic: Option<String>,
}

/// An iPhone asking for notifications.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ApnsRegistration {
    /// The device token, as hex.
    pub token: String,
    pub environment: Environment,
    /// The phone's name, to tell devices apart in settings.
    #[serde(default)]
    pub label: String,
}

fn valid_token(token: &str) -> bool {
    (32..=200).contains(&token.len()) && token.chars().all(|c| c.is_ascii_hexdigit())
}

/// `GET /api/v1/notifications/apns`
#[utoipa::path(
    get,
    operation_id = "apns_status",
    path = "/api/v1/notifications/apns",
    tag = "notifications",
    responses(
        (status = 200, description = "OK", body = ApnsStatus),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn status(State(app): State<AppState>, _user: CurrentUser) -> Json<ApnsStatus> {
    let apns = &app.alerts.apns;
    let topic = match (&apns.key, &apns.relay) {
        (Some(key), _) => Some(key.topic.clone()),
        (None, Some(relay)) => relay.topic(),
        (None, None) => None,
    };
    Json(ApnsStatus { available: apns.available(), topic })
}

/// `POST /api/v1/notifications/apns`: this iPhone wants notifications.
#[utoipa::path(
    post,
    operation_id = "apns_register",
    path = "/api/v1/notifications/apns",
    tag = "notifications",
    request_body = ApnsRegistration,
    responses(
        (status = 204, description = "Registered"),
        (status = 400, description = "Not a device token", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
        (status = 409, description = "Push isn't set up on this server", body = delune_core::api::ApiError),
    ),
)]
pub async fn register(State(app): State<AppState>, user: CurrentUser, Json(body): Json<ApnsRegistration>) -> Response {
    if !app.alerts.apns.available() {
        return error(StatusCode::CONFLICT, "apns-off", "This server isn't set up for iPhone notifications.");
    }
    let token = body.token.trim().to_ascii_lowercase();
    if !valid_token(&token) {
        return error(StatusCode::BAD_REQUEST, "bad-token", "That isn't an Apple device token.");
    }
    let label: String = body.label.trim().chars().take(80).collect();
    app.alerts.apns.register(
        &user.username,
        Device {
            token,
            environment: body.environment,
            label: if label.is_empty() { "iPhone".into() } else { label },
            added_at: now(),
        },
    );
    StatusCode::NO_CONTENT.into_response()
}

/// `DELETE /api/v1/notifications/apns/{token}`
#[utoipa::path(
    delete,
    operation_id = "apns_unregister",
    path = "/api/v1/notifications/apns/{token}",
    tag = "notifications",
    params(("token" = String, Path)),
    responses(
        (status = 204, description = "Removed"),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn unregister(State(app): State<AppState>, user: CurrentUser, UrlPath(token): UrlPath<String>) -> Response {
    app.alerts.apns.forget(&user.username, &[token.trim().to_ascii_lowercase()]);
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, KeyPair as _, UnparsedPublicKey};

    fn test_key() -> (Key, Vec<u8>) {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pem =
            format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", STANDARD.encode(doc.as_ref()));
        let key = Key::new(&pem, "ABC123DEFG", "TEAM123456", DEFAULT_TOPIC).unwrap();
        let public = key.pair.public_key().as_ref().to_vec();
        (key, public)
    }

    #[test]
    fn provider_tokens_are_valid_es256_and_reused() {
        let (key, public) = test_key();
        let token = key.bearer(1_000).unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        let header: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        assert_eq!(header, serde_json::json!({ "alg": "ES256", "kid": "ABC123DEFG" }));
        let claims: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims, serde_json::json!({ "iss": "TEAM123456", "iat": 1_000 }));
        let signature = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public)
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
            .expect("signature verifies");

        assert_eq!(key.bearer(1_000 + 60).unwrap(), token, "reused within the lifetime");
        assert_ne!(key.bearer(1_000 + TOKEN_LIFETIME).unwrap(), token, "refreshed after it");
    }

    #[test]
    fn bad_keys_and_ids_are_refused_with_a_reason() {
        assert!(Key::new("not a key", "ABC123DEFG", "TEAM123456", DEFAULT_TOPIC).is_err());
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pem = STANDARD.encode(doc.as_ref());
        assert!(Key::new(&pem, "short", "TEAM123456", DEFAULT_TOPIC).unwrap_err().contains("KEY_ID"));
        assert!(Key::new(&pem, "ABC123DEFG", "TEAM", DEFAULT_TOPIC).unwrap_err().contains("TEAM_ID"));
        assert!(Key::new(&pem, "ABC123DEFG", "TEAM123456", DEFAULT_TOPIC).is_ok(), "bare base64 works too");
    }

    #[test]
    fn only_important_kinds_push_and_payloads_link_inside_delune() {
        assert!(worth_pushing(Some(NotificationKind::ReviewReady)));
        assert!(worth_pushing(Some(NotificationKind::DownloadFailed)));
        assert!(worth_pushing(Some(NotificationKind::ServerProblem)), "an outage can't wait for the digest");
        assert!(!worth_pushing(Some(NotificationKind::Imported)));
        assert!(!worth_pushing(Some(NotificationKind::Imported)), "added to the library waits for the inbox");
        assert!(worth_pushing(Some(NotificationKind::NewRelease)), "it carries Get best copy");

        let body: serde_json::Value = serde_json::from_str(&payload(
            Some("n19a2b3c40001"),
            "OK Computer is ready",
            Some("All 12 files arrived."),
            Some("/review"),
            Some("review-ready"),
            None,
        ))
        .unwrap();
        assert_eq!(body["aps"]["alert"]["title"], "OK Computer is ready");
        assert_eq!(body["aps"]["alert"]["body"], "All 12 files arrived.");
        assert_eq!(body["link"], "/review");
        assert_eq!(body["kind"], "review-ready");
        assert_eq!(body["id"], "n19a2b3c40001", "the app can remove this one notification later");
        assert!(body["aps"].get("category").is_none() && body.get("pick").is_none(), "no Get without a pick");
        assert_eq!(kind_name(NotificationKind::DownloadFailed), "download-failed");
        let outside: serde_json::Value =
            serde_json::from_str(&payload(Some("<b>"), "x", None, Some("https://evil.example"), None, Some("a/b")))
                .unwrap();
        assert_eq!(outside["link"], "/");
        assert!(outside.get("id").is_none(), "only id-shaped ids are passed on");
        assert!(outside.get("pick").is_none() && outside["aps"].get("category").is_none(), "nor pick-shaped picks");

        let release: serde_json::Value = serde_json::from_str(&payload(
            None,
            "New from Burial",
            Some("Antidawn"),
            Some("/explore"),
            Some("new-release"),
            Some("release:302127"),
        ))
        .unwrap();
        assert_eq!(release["aps"]["category"], PICK_CATEGORY, "the app shows Get best copy");
        assert_eq!(release["pick"], "release:302127");
    }

    #[test]
    fn a_token_moves_to_whoever_registered_it_last() {
        let apns = Apns::default();
        let token = "ab".repeat(32);
        assert!(valid_token(&token));
        assert!(!valid_token("xyz"));
        let device = |label: &str| Device {
            token: token.clone(),
            environment: Environment::Production,
            label: label.into(),
            added_at: 0,
        };
        apns.register("sam", device("Sam's iPhone"));
        apns.register("alex", device("Alex's iPhone"));
        let all = apns.lock();
        assert!(!all.contains_key("sam"));
        assert_eq!(all["alex"].len(), 1);
    }
}
