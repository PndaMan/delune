//! Notifications that reach people outside delune: push on their phones and browsers,
//! an ntfy topic, or a Discord channel.
//!
//! Each person chooses their own channels and which kinds of notification stay in
//! delune only. Everything [`crate::notifications`] records is handed here and sent on
//! in the background, so a slow webhook never holds anything up.
//!
//! A new release or a better copy comes with Get: an ntfy button and a Discord link that
//! open the page offering it (in the app, or the web UI), where it's one tap while signed
//! in. Messages never carry anything that acts by itself: no tokens, nothing a
//! forwarded or leaked message could use.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use delune_core::api::{
    AlertDevice, AlertSettings, AlertSettingsUpdate, AlertTestResult, ApiError, Notification, NotificationKind,
    PushDevice,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;
use crate::webpush::{self, Subscription, Vapid};

/// Push subscriptions kept per person.
const MAX_DEVICES: usize = 20;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Channels {
    #[serde(default)]
    ntfy: Option<String>,
    #[serde(default)]
    discord: Option<String>,
    #[serde(default)]
    muted: Vec<NotificationKind>,
    #[serde(default)]
    devices: Vec<Device>,
    /// Where delune was opened from when these were saved, for links in messages.
    #[serde(default)]
    origin: Option<String>,
    /// Links in ntfy messages open the delune app rather than the web UI.
    #[serde(default)]
    app_links: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Device {
    id: String,
    label: String,
    added_at: u64,
    subscription: Subscription,
}

/// Something to send, for someone.
#[derive(Debug, Clone)]
struct Alert {
    username: String,
    /// The inbox notification this is, so a device can drop it once it's been dealt with.
    id: Option<String>,
    kind: Option<NotificationKind>,
    title: String,
    detail: Option<String>,
    link: Option<String>,
    /// The Explore pick it offers Get best copy for.
    pick: Option<String>,
}

#[derive(Debug, Default)]
pub struct Alerts {
    store: Option<Arc<Database>>,
    channels: Mutex<BTreeMap<String, Channels>>,
    vapid: OnceLock<Option<Vapid>>,
    outbox: OnceLock<mpsc::UnboundedSender<Alert>>,
    /// The delune iPhone app's devices, and the key to reach them.
    pub(crate) apns: crate::apns::Apns,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

impl Alerts {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let channels = db.load("alert-channels").unwrap_or_default();
        Self {
            store: Some(db.clone()),
            channels: Mutex::new(channels),
            apns: crate::apns::Apns::open(db),
            ..Self::default()
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Channels>> {
        self.channels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, channels: &BTreeMap<String, Channels>) {
        if let Some(db) = &self.store {
            db.save("alert-channels", channels);
        }
    }

    /// delune's push key pair, made the first time it's needed and kept.
    fn vapid(&self) -> Option<&Vapid> {
        self.vapid
            .get_or_init(|| {
                let engine = base64::engine::general_purpose::STANDARD;
                let saved: Option<String> = self.store.as_ref().and_then(|db| db.load("vapid-key"));
                if let Some(pair) = saved.and_then(|s| engine.decode(s).ok()).and_then(|b| Vapid::from_pkcs8(&b).ok()) {
                    return Some(pair);
                }
                let (pair, pkcs8) = Vapid::generate().ok()?;
                if let Some(db) = &self.store {
                    db.save("vapid-key", &engine.encode(pkcs8));
                }
                Some(pair)
            })
            .as_ref()
    }

    /// Pass a notification on to `username`'s channels.
    pub fn send(&self, username: &str, notification: &Notification) {
        if let Some(outbox) = self.outbox.get() {
            let _ = outbox.send(Alert {
                username: username.to_owned(),
                id: Some(notification.id.clone()),
                kind: Some(notification.kind),
                title: notification.title.clone(),
                detail: notification.detail.clone(),
                link: notification.link.clone(),
                pick: notification.pick.clone(),
            });
        }
    }

    /// Send a weekly digest to `username`'s channels (and iPhones).
    pub(crate) fn send_digest(&self, username: &str, title: String, detail: String) {
        if let Some(outbox) = self.outbox.get() {
            let _ = outbox.send(Alert {
                username: username.to_owned(),
                id: None,
                kind: None,
                title: crate::notifications::fit(title, crate::notifications::TITLE_CHARS),
                detail: Some(crate::notifications::fit(detail, crate::notifications::DETAIL_CHARS)),
                link: Some("/".into()),
                pick: None,
            });
        }
    }

    fn settings(&self, username: &str) -> AlertSettings {
        let channels = self.lock().get(username).cloned().unwrap_or_default();
        AlertSettings {
            ntfy: channels.ntfy,
            discord: channels.discord,
            muted: channels.muted,
            devices: channels
                .devices
                .iter()
                .map(|d| AlertDevice { id: d.id.clone(), label: d.label.clone(), added_at: d.added_at })
                .collect(),
            push_key: self.vapid().map(Vapid::public_key),
            app_links: channels.app_links,
        }
    }
}

/// Start delivering. Call once at startup.
pub fn start(app: &AppState) {
    let (tx, mut rx) = mpsc::unbounded_channel::<Alert>();
    if app.alerts.outbox.set(tx).is_err() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();
        while let Some(alert) = rx.recv().await {
            deliver(&app, &http, &alert).await;
        }
    });
}

/// The app's deep link for a web UI path: `/review` opens `delune://open/review`.
fn app_link(link: Option<&str>) -> String {
    let link = link.filter(|l| l.starts_with('/')).unwrap_or("/");
    format!("delune://open{link}")
}

/// Where Get goes from a message: the page offering it, a web-UI path. A new release
/// opens its pick (`/explore?pick=release:302127`), a better copy the upgrades. `None`
/// for anything else.
fn get_link(alert: &Alert) -> Option<String> {
    // Pick ids are letters, digits, `:` and `-`, so they're safe in a query and in
    // ntfy's comma- and semicolon-separated actions.
    if let Some(pick) = alert.pick.as_deref().filter(|p| crate::apns::valid_pick(p)) {
        return Some(format!("/explore?pick={pick}"));
    }
    (alert.kind == Some(NotificationKind::UpgradeFound)).then(|| crate::watch::upgrades::LINK.to_owned())
}

/// Text Discord shows as it is: names from MusicBrainz are anyone's to edit, so none of
/// them may turn into a link or formatting.
fn discord_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '|' | '>' | '[' | ']' | '(' | ')' | '<' | '#' | '-' | '@') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn absolute(origin: Option<&str>, link: Option<&str>) -> Option<String> {
    let origin = origin?;
    let link = link.unwrap_or("/");
    Some(format!("{}{}", origin.trim_end_matches('/'), if link.starts_with('/') { link } else { "/" }))
}

/// Send one alert everywhere its person wants it, and report how each went.
async fn deliver(app: &AppState, http: &reqwest::Client, alert: &Alert) -> Vec<AlertTestResult> {
    let channels = app.alerts.lock().get(&alert.username).cloned().unwrap_or_default();
    if alert.kind.is_some_and(|k| channels.muted.contains(&k)) || app.digests.holds(&alert.username, alert.kind) {
        return Vec::new();
    }
    let mut results = crate::apns::deliver(
        app,
        http,
        &alert.username,
        crate::apns::Push {
            id: alert.id.as_deref(),
            kind: alert.kind,
            title: &alert.title,
            detail: alert.detail.as_deref(),
            link: alert.link.as_deref(),
            pick: alert.pick.as_deref(),
        },
    )
    .await;
    results.extend(deliver_to(app, http, alert, &channels).await);
    results
}

/// Which of someone's own channels a service test sends to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    Ntfy,
    Discord,
}

/// Whether `username` has set up `channel`.
pub(crate) fn has_channel(app: &AppState, username: &str, channel: Channel) -> bool {
    app.alerts.lock().get(username).is_some_and(|c| match channel {
        Channel::Ntfy => c.ntfy.is_some(),
        Channel::Discord => c.discord.is_some(),
    })
}

/// Send a test message to one of `username`'s channels only. `None` when it isn't set up.
pub(crate) async fn test_channel(app: &AppState, username: &str, channel: Channel) -> Option<AlertTestResult> {
    let mut channels = app.alerts.lock().get(username).cloned()?;
    channels.devices.clear();
    match channel {
        Channel::Ntfy => channels.discord = None,
        Channel::Discord => channels.ntfy = None,
    }
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default();
    let alert = Alert {
        username: username.to_owned(),
        id: None,
        kind: None,
        title: "delune can reach you".into(),
        detail: None,
        link: Some("/".into()),
        pick: None,
    };
    deliver_to(app, &http, &alert, &channels).await.into_iter().next()
}

/// Send `alert` to browsers, ntfy and Discord as `channels` say, noting how ntfy and
/// Discord went for the services page.
async fn deliver_to(
    app: &AppState,
    http: &reqwest::Client,
    alert: &Alert,
    channels: &Channels,
) -> Vec<AlertTestResult> {
    let mut results = Vec::new();
    let url = absolute(channels.origin.as_deref(), alert.link.as_deref());
    let get = get_link(alert);
    let web_get = get.as_deref().and_then(|g| absolute(channels.origin.as_deref(), Some(g)));

    if !channels.devices.is_empty()
        && let Some(vapid) = app.alerts.vapid()
    {
        let payload = serde_json::json!({
            "id": alert.id,
            "title": alert.title,
            "body": alert.detail,
            "url": alert.link.clone().unwrap_or_else(|| "/".into()),
            "tag": alert.kind.map(|k| format!("{k:?}")),
            "pick": alert.pick.as_deref().filter(|p| crate::apns::valid_pick(p)),
        })
        .to_string();
        let mut gone = Vec::new();
        for device in &channels.devices {
            let outcome = webpush::send(http, vapid, &device.subscription, payload.as_bytes()).await;
            if outcome == webpush::Outcome::Gone {
                gone.push(device.id.clone());
            }
            results.push(AlertTestResult {
                channel: format!("Push: {}", device.label),
                ok: outcome == webpush::Outcome::Delivered,
                message: match outcome {
                    webpush::Outcome::Delivered => "Sent".into(),
                    webpush::Outcome::Gone => "This device unsubscribed, so it was removed".into(),
                    webpush::Outcome::Failed => "The push service refused it".into(),
                },
            });
        }
        if !gone.is_empty() {
            let mut all = app.alerts.lock();
            if let Some(mine) = all.get_mut(&alert.username) {
                mine.devices.retain(|d| !gone.contains(&d.id));
            }
            app.alerts.save(&all);
        }
    }

    if let Some(topic) = &channels.ntfy {
        let mut request = http
            .post(topic)
            .header("Title", alert.title.clone())
            .header("Tags", "notes")
            .body(alert.detail.clone().unwrap_or_else(|| alert.title.clone()));
        if channels.app_links {
            request = request.header("Click", app_link(alert.link.as_deref()));
        } else if let Some(url) = &url {
            request = request.header("Click", url.clone());
        }
        let get_here = if channels.app_links { get.as_deref().map(|g| app_link(Some(g))) } else { web_get.clone() };
        if let Some(get_here) = get_here {
            request = request.header("Actions", format!("view, Get, {get_here}"));
        }
        let sent = outcome("ntfy", request.send().await);
        app.service_status.delivered(&alert.username, "ntfy", &sent);
        results.push(sent);
    }

    if let Some(webhook) = &channels.discord {
        let mut description = alert.detail.as_deref().map(discord_text).unwrap_or_default();
        if let Some(get) = &web_get {
            if !description.is_empty() {
                description.push_str("\n\n");
            }
            description.push_str("[Get](");
            description.push_str(get);
            description.push(')');
        }
        let body = serde_json::json!({
            "username": "delune",
            "allowed_mentions": { "parse": [] },
            "embeds": [{
                "title": alert.title,
                "description": (!description.is_empty()).then_some(description),
                "url": url,
                "color": 0x00ab_9dff,
            }],
        });
        let sent = outcome("Discord", http.post(webhook).json(&body).send().await);
        app.service_status.delivered(&alert.username, "discord", &sent);
        results.push(sent);
    }
    results
}

fn outcome(channel: &str, response: Result<reqwest::Response, reqwest::Error>) -> AlertTestResult {
    let (ok, message) = match response {
        Ok(r) if r.status().is_success() => (true, "Sent".to_owned()),
        Ok(r) => (false, format!("It answered {}", r.status())),
        Err(e) if e.is_timeout() => (false, "It didn't answer in time".to_owned()),
        Err(e) if e.is_connect() => (false, "Couldn't reach it".to_owned()),
        // Without the address: a Discord webhook's or ntfy topic's is the secret.
        Err(e) => (false, e.without_url().to_string()),
    };
    AlertTestResult { channel: channel.to_owned(), ok, message }
}

/// Check a webhook or topic address someone typed.
fn checked_url(value: Option<String>, discord: bool, may_use_http: bool) -> Result<Option<String>, String> {
    let Some(value) = value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) else { return Ok(None) };
    let url = url::Url::parse(&value).map_err(|_| format!("“{value}” isn't a web address."))?;
    if discord {
        let host_ok =
            matches!(url.host_str(), Some("discord.com" | "discordapp.com" | "ptb.discord.com" | "canary.discord.com"));
        if url.scheme() != "https" || !host_ok || !url.path().starts_with("/api/webhooks/") {
            return Err("That isn't a Discord webhook address (https://discord.com/api/webhooks/…).".into());
        }
    } else if !(url.scheme() == "https" || (may_use_http && url.scheme() == "http")) {
        return Err("Use an https:// ntfy address.".into());
    }
    Ok(Some(url.into()))
}

/// Where the browser reached delune, for absolute links in messages.
fn origin_of(headers: &HeaderMap) -> Option<String> {
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).filter(|o| *o != "null") {
        return Some(origin.to_owned());
    }
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let https = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|p| p == "https");
    Some(format!("{}://{host}", if https { "https" } else { "http" }))
}

/// `GET /api/v1/notifications/settings`
#[utoipa::path(
    get,
    operation_id = "alerts_settings",
    path = "/api/v1/notifications/settings",
    tag = "notifications",
    responses(
        (status = 200, description = "OK", body = delune_core::api::AlertSettings),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn settings(State(app): State<AppState>, user: CurrentUser) -> Json<AlertSettings> {
    Json(app.alerts.settings(&user.username))
}

/// `PUT /api/v1/notifications/settings`
#[utoipa::path(
    put,
    operation_id = "alerts_update",
    path = "/api/v1/notifications/settings",
    tag = "notifications",
    request_body = delune_core::api::AlertSettingsUpdate,
    responses(
        (status = 200, description = "Saved", body = delune_core::api::AlertSettings),
        (status = 400, description = "An address isn't usable", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(update): Json<AlertSettingsUpdate>,
) -> Response {
    // Only people who run delune may point it at plain-http addresses (a local ntfy).
    let ntfy = match checked_url(update.ntfy, false, user.permissions.settings) {
        Ok(v) => v,
        Err(message) => return error(StatusCode::BAD_REQUEST, "bad-ntfy", &message),
    };
    let discord = match checked_url(update.discord, true, false) {
        Ok(v) => v,
        Err(message) => return error(StatusCode::BAD_REQUEST, "bad-discord", &message),
    };
    {
        let mut all = app.alerts.lock();
        let mine = all.entry(user.username.clone()).or_default();
        mine.ntfy = ntfy;
        mine.discord = discord;
        mine.muted = update.muted;
        if let Some(app_links) = update.app_links {
            mine.app_links = app_links;
        }
        mine.origin = origin_of(&headers).or_else(|| mine.origin.clone());
        app.alerts.save(&all);
    }
    Json(app.alerts.settings(&user.username)).into_response()
}

/// `POST /api/v1/notifications/devices`: this browser wants push notifications.
#[utoipa::path(
    post,
    operation_id = "alerts_add_device",
    path = "/api/v1/notifications/devices",
    tag = "notifications",
    request_body = delune_core::api::PushDevice,
    responses(
        (status = 200, description = "Subscribed", body = delune_core::api::AlertSettings),
        (status = 400, description = "Not a push subscription", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn add_device(
    State(app): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(device): Json<PushDevice>,
) -> Response {
    let subscription = Subscription { endpoint: device.endpoint, p256dh: device.p256dh, auth: device.auth };
    let valid =
        webpush::known_push_service(&subscription.endpoint) && webpush::encrypt(&subscription, b"check").is_ok();
    if !valid {
        return error(StatusCode::BAD_REQUEST, "bad-subscription", "That isn't a usable push subscription.");
    }
    {
        let mut all = app.alerts.lock();
        let mine = all.entry(user.username.clone()).or_default();
        mine.devices.retain(|d| d.subscription.endpoint != subscription.endpoint);
        mine.devices.push(Device {
            id: crate::store::new_id("d"),
            label: device.label.chars().take(80).collect(),
            added_at: now(),
            subscription,
        });
        let excess = mine.devices.len().saturating_sub(MAX_DEVICES);
        mine.devices.drain(..excess);
        mine.origin = origin_of(&headers).or_else(|| mine.origin.clone());
        app.alerts.save(&all);
    }
    Json(app.alerts.settings(&user.username)).into_response()
}

/// `DELETE /api/v1/notifications/devices/{id}`: stop pushing to one of your browsers.
///
/// Answers 200 with the settings as they now are (not 204), like
/// `DELETE /api/v1/session/devices/{id}`. Removing one that's already gone isn't an
/// error: a browser that unsubscribes may already have been dropped by its push service.
#[utoipa::path(
    delete,
    operation_id = "alerts_remove_device",
    path = "/api/v1/notifications/devices/{id}",
    tag = "notifications",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "Removed; the settings as they now are", body = delune_core::api::AlertSettings),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove_device(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
) -> Json<AlertSettings> {
    {
        let mut all = app.alerts.lock();
        if let Some(mine) = all.get_mut(&user.username) {
            mine.devices.retain(|d| d.id != id);
        }
        app.alerts.save(&all);
    }
    Json(app.alerts.settings(&user.username))
}

/// `POST /api/v1/notifications/test`: send a test message everywhere, now.
#[utoipa::path(
    post,
    operation_id = "alerts_test",
    path = "/api/v1/notifications/test",
    tag = "notifications",
    responses(
        (status = 200, description = "How each channel fared", body = Vec<delune_core::api::AlertTestResult>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn test(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<AlertTestResult>> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().unwrap_or_default();
    let alert = Alert {
        username: user.username.clone(),
        id: None,
        kind: None,
        title: "delune can reach you".into(),
        detail: None,
        link: Some("/".into()),
        pick: None,
    };
    Json(deliver(&app, &http, &alert).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_links_open_the_same_place_in_the_app() {
        assert_eq!(app_link(Some("/review")), "delune://open/review");
        assert_eq!(app_link(Some("/downloads/j12")), "delune://open/downloads/j12");
        assert_eq!(app_link(None), "delune://open/");
        assert_eq!(app_link(Some("https://elsewhere.example")), "delune://open/");
    }

    #[test]
    fn only_real_webhooks_and_topics_are_accepted() {
        let ok = |v: &str, discord, http| checked_url(Some(v.into()), discord, http);
        assert!(ok("https://discord.com/api/webhooks/1/abc", true, false).is_ok());
        assert!(ok("https://discord.com.evil.io/api/webhooks/1/abc", true, false).is_err());
        assert!(ok("http://discord.com/api/webhooks/1/abc", true, true).is_err());
        assert!(ok("https://discord.com/users/1", true, false).is_err());
        assert!(ok("https://ntfy.sh/delune-test", false, false).is_ok());
        assert!(ok("http://ntfy.home/delune", false, false).is_err(), "plain http is for admins");
        assert!(ok("http://ntfy.home/delune", false, true).is_ok());
        assert!(ok("file:///etc/passwd", false, true).is_err());
        assert_eq!(checked_url(Some("  ".into()), false, false), Ok(None));
        assert_eq!(
            absolute(Some("https://delune.example.com/"), Some("/review")).as_deref(),
            Some("https://delune.example.com/review")
        );
        assert_eq!(absolute(Some("https://x"), Some("https://evil")).as_deref(), Some("https://x/"));
    }

    #[tokio::test]
    async fn notifications_reach_ntfy_and_respect_mutes() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen_tx, mut seen) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { break };
                let mut buf = vec![0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let _ = seen_tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
            }
        });

        let app = AppState::default();
        app.alerts.lock().insert(
            "sam".into(),
            Channels {
                ntfy: Some(format!("http://127.0.0.1:{port}/delune")),
                muted: vec![NotificationKind::Imported],
                origin: Some("https://delune.example.com".into()),
                ..Channels::default()
            },
        );
        start(&app);
        let note = |kind, title: &str| Notification {
            id: "n".into(),
            kind,
            at: 0,
            title: title.into(),
            detail: Some("details".into()),
            link: Some("/review".into()),
            read: false,
            artist: None,
            album: None,
            cover: None,
            actor: None,
            actor_avatar: None,
            hunt: None,
            pick: None,
        };
        app.alerts.send("sam", &note(NotificationKind::Imported, "muted one"));
        app.alerts.send("sam", &note(NotificationKind::ReviewReady, "USB is ready for review"));
        app.alerts.send("nobody", &note(NotificationKind::ReviewReady, "no channels"));

        let request = tokio::time::timeout(Duration::from_secs(5), seen.recv()).await.unwrap().unwrap();
        assert!(request.starts_with("POST /delune"), "{request}");
        assert!(request.to_lowercase().contains("title: usb is ready for review"));
        assert!(request.to_lowercase().contains("click: https://delune.example.com/review"));
        assert!(
            tokio::time::timeout(Duration::from_millis(300), seen.recv()).await.is_err(),
            "the muted kind wasn't sent"
        );
    }

    /// A stand-in for ntfy and Discord: every request it gets, headers and body.
    async fn listener() -> (u16, mpsc::UnboundedReceiver<String>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen_tx, seen) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { break };
                let mut got = Vec::new();
                let mut buf = vec![0u8; 8192];
                loop {
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_lowercase();
                    let Some(end) = text.find("\r\n\r\n") else {
                        if n == 0 {
                            break;
                        }
                        continue;
                    };
                    let length = text
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if n == 0 || got.len() >= end + 4 + length {
                        break;
                    }
                }
                let _ = seen_tx.send(String::from_utf8_lossy(&got).into_owned());
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n").await;
            }
        });
        (port, seen)
    }

    async fn next(seen: &mut mpsc::UnboundedReceiver<String>) -> String {
        tokio::time::timeout(Duration::from_secs(5), seen.recv()).await.unwrap().unwrap()
    }

    fn release_note(pick: Option<&str>) -> Notification {
        Notification {
            id: "n".into(),
            kind: NotificationKind::NewRelease,
            at: 0,
            title: "New from Burial".into(),
            detail: Some("[Antidawn](https://evil.example) @everyone".into()),
            link: Some("/explore".into()),
            read: false,
            artist: Some("Burial".into()),
            album: Some("Antidawn".into()),
            cover: None,
            actor: None,
            actor_avatar: None,
            hunt: None,
            pick: pick.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn new_releases_and_better_copies_offer_get_as_a_link_never_a_token() {
        let (port, mut seen) = listener().await;
        let app = AppState::default();
        let (token, _) = app.accounts.signed_in("sam", false);
        app.alerts.lock().insert(
            "sam".into(),
            Channels {
                ntfy: Some(format!("http://127.0.0.1:{port}/delune")),
                discord: Some(format!("http://127.0.0.1:{port}/api/webhooks/1/x")),
                origin: Some("https://delune.example.com".into()),
                ..Channels::default()
            },
        );
        app.alerts.lock().insert(
            "ada".into(),
            Channels { ntfy: Some(format!("http://127.0.0.1:{port}/ada")), app_links: true, ..Channels::default() },
        );
        start(&app);

        app.alerts.send("sam", &release_note(Some("release:mb:0f0e0d0c-0000-4000-8000-000000000003")));
        let ntfy = next(&mut seen).await;
        let lower = ntfy.to_lowercase();
        assert!(ntfy.starts_with("POST /delune"), "{ntfy}");
        assert!(
            lower.contains("actions: view, get, https://delune.example.com/explore?pick=release:mb:0f0e0d0c-0000-4000-8000-000000000003"),
            "{ntfy}"
        );
        let discord = next(&mut seen).await;
        assert!(discord.starts_with("POST /api/webhooks/1/x"), "{discord}");
        let body: serde_json::Value = serde_json::from_str(discord.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        let description = body.pointer("/embeds/0/description").and_then(serde_json::Value::as_str).unwrap();
        assert!(
            description.ends_with(
                "[Get](https://delune.example.com/explore?pick=release:mb:0f0e0d0c-0000-4000-8000-000000000003)"
            ),
            "{description}"
        );
        assert!(
            description.starts_with("\\[Antidawn\\]\\(https://evil.example\\) \\@everyone"),
            "names can't link: {description}"
        );
        assert_eq!(body["allowed_mentions"], serde_json::json!({ "parse": [] }));
        for request in [&ntfy, &discord] {
            assert!(!request.contains(&token), "no sign-in in a message");
            assert!(!request.to_lowercase().contains("token="), "no token in a link");
        }

        // A pick id that isn't one gets no button.
        app.alerts.send("sam", &release_note(Some("release:1, view, x, https://evil.example")));
        assert!(!next(&mut seen).await.to_lowercase().contains("actions:"));
        let discord = next(&mut seen).await;
        assert!(!discord.contains("[Get]"), "{discord}");

        // In the app: the same page, opened there.
        app.alerts.send("ada", &release_note(Some("release:302127")));
        let ntfy = next(&mut seen).await;
        assert!(
            ntfy.to_lowercase().contains("actions: view, get, delune://open/explore?pick=release:302127"),
            "{ntfy}"
        );

        // A better copy opens the upgrades, where Get is.
        let mut found = release_note(None);
        found.kind = NotificationKind::UpgradeFound;
        app.alerts.send("sam", &found);
        assert!(
            next(&mut seen)
                .await
                .to_lowercase()
                .contains("actions: view, get, https://delune.example.com/settings/library")
        );
        assert!(next(&mut seen).await.contains("[Get](https://delune.example.com/settings/library)"));

        // Anything else gets no Get.
        let mut other = release_note(None);
        other.kind = NotificationKind::ReviewReady;
        app.alerts.send("sam", &other);
        assert!(!next(&mut seen).await.to_lowercase().contains("actions:"));
        assert!(!next(&mut seen).await.contains("[Get]"));
    }
}
