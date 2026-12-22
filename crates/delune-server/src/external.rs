//! Fetching from somewhere other than Soulseek, with a downloader you choose.
//!
//! delune doesn't get around anyone's copy protection or terms, so it has no
//! built-in downloaders for streaming services. Instead, people who manage delune
//! can point it at a downloader they already use and trust, and delune hands it a
//! link, then treats whatever lands in the staging folder like any other download:
//! checked, reviewed and imported.
//!
//! There are two ways to hand a link over:
//!
//! - **Command**: a program and its arguments, from settings, never from the
//!   request, run directly (no shell), so a pasted link can't turn into a command.
//!   Only `{url}` and `{output}` are substituted.
//! - **Webhook**: delune POSTs `{url, output, job_id, callback}` to an address from
//!   settings, with an optional bearer secret. The downloader writes into `output`
//!   and then POSTs to `callback`, a single-use address that lapses with the job,
//!   with the body signed: HMAC-SHA256 with the secret (or, with no secret, the
//!   callback's own token), checked in constant time.
//!
//! Whoever can set this can run programs as the delune server or make it send
//! requests, which is why it needs the manage permission and is off by default.
//! Webhooks never go to link-local or cloud-metadata addresses, and plain http only
//! goes to this machine or the local network.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::hmac;
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use delune_core::api::{ApiError, ExternalMode, ExternalSource, ExternalSourceUpdate, ExternalTest, JobStatus};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::navidrome_keys::{load_secret_file, random_bytes};
use crate::store::Database;

/// How long a fetch may run before it's given up on. A webhook's callback address
/// lapses then too.
const TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// Lines of the program's output kept to show when it fails.
const KEEP_OUTPUT: usize = 20;
/// How long the Test button and the webhook's first answer may take.
const ASK_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest callback body delune reads.
pub const CALLBACK_LIMIT: usize = 16 * 1024;
/// The header a callback's signature comes in: `sha256=` and the HMAC in hex.
pub const SIGNATURE_HEADER: &str = "x-delune-signature";
const STORE_KEY: &str = "external";
const SECRET_FILE: &str = "external.secret";
/// Seals the webhook secret to this use.
const SEAL_AAD: &[u8] = b"external-webhook-secret";
const MAX_SECRET: usize = 512;

/// What's saved: the settings, with the webhook secret sealed.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    enabled: bool,
    #[serde(default)]
    mode: ExternalMode,
    #[serde(default)]
    program: String,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    check_arguments: Vec<String>,
    #[serde(default)]
    webhook_url: String,
    /// Sealed with the key in `external.secret`, base64.
    #[serde(default)]
    secret: Option<String>,
}

/// A webhook fetch waiting for its callback.
struct Waiting {
    token: String,
    /// Signs the callback: the secret, or the token when there is none.
    key: hmac::Key,
    expires: Instant,
    done: oneshot::Sender<Result<(), String>>,
}

pub struct External {
    store: Option<Arc<Database>>,
    cipher: LessSafeKey,
    saved: Mutex<Saved>,
    waiting: Mutex<HashMap<String, Waiting>>,
}

impl std::fmt::Debug for External {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("External").finish_non_exhaustive()
    }
}

impl Default for External {
    fn default() -> Self {
        Self::with(None, &random_bytes::<32>())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl External {
    /// Settings saved in `db`, the secret sealed with the key in `data_dir`.
    #[must_use]
    pub fn open(db: &Arc<Database>, data_dir: &Path) -> Self {
        let Some(key) = load_secret_file(data_dir, SECRET_FILE) else {
            tracing::warn!("couldn't keep a key for the webhook secret; it will need setting again after a restart");
            return Self::with(Some(db.clone()), &random_bytes::<32>());
        };
        Self::with(Some(db.clone()), &key)
    }

    fn with(store: Option<Arc<Database>>, key: &[u8; 32]) -> Self {
        let saved = store.as_ref().and_then(|db| db.load(STORE_KEY)).unwrap_or_default();
        let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("32 bytes is an AES-256 key"));
        Self { store, cipher, saved: Mutex::new(saved), waiting: Mutex::default() }
    }

    /// The settings as the apps see them: the secret only as `secret_set`.
    #[must_use]
    pub fn settings(&self) -> ExternalSource {
        let saved = lock(&self.saved).clone();
        let secret_set = saved.secret.as_deref().and_then(|s| self.unseal(s)).is_some();
        ExternalSource {
            name: name_of(saved.mode, &saved.program, &saved.webhook_url),
            enabled: saved.enabled,
            mode: saved.mode,
            program: saved.program,
            arguments: saved.arguments,
            check_arguments: saved.check_arguments,
            webhook_url: saved.webhook_url,
            secret_set,
        }
    }

    /// The webhook secret, if one is saved and still opens.
    fn secret(&self) -> Option<String> {
        let sealed = lock(&self.saved).secret.clone()?;
        self.unseal(&sealed)
    }

    fn seal(&self, secret: &str) -> Option<String> {
        let nonce = random_bytes::<NONCE_LEN>();
        let mut data = secret.as_bytes().to_vec();
        self.cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(SEAL_AAD), &mut data)
            .ok()?;
        let mut out = nonce.to_vec();
        out.extend(data);
        Some(STANDARD.encode(out))
    }

    fn unseal(&self, sealed: &str) -> Option<String> {
        let bytes = STANDARD.decode(sealed).ok()?;
        let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut data = data.to_vec();
        let plain = self.cipher.open_in_place(nonce, Aad::from(SEAL_AAD), &mut data).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }

    fn set(&self, saved: Saved) {
        let mut current = lock(&self.saved);
        *current = saved;
        if let Some(db) = &self.store {
            db.save(STORE_KEY, &*current);
        }
    }

    /// Wait for job `id`'s callback, which must carry `token` and be signed with `key`.
    fn expect_callback(
        self: &Arc<Self>,
        id: &str,
        token: String,
        key: hmac::Key,
    ) -> (oneshot::Receiver<Result<(), String>>, Forget) {
        let (done, receiver) = oneshot::channel();
        let expires = Instant::now() + TIMEOUT;
        lock(&self.waiting).insert(id.to_owned(), Waiting { token, key, expires, done });
        (receiver, Forget { external: self.clone(), id: id.to_owned() })
    }

    /// Check a callback for job `id` and, when it's genuine, hand over its result.
    fn answer(&self, id: &str, token: &str, signature: Option<&str>, body: &[u8]) -> Result<(), Refusal> {
        let mut waiting = lock(&self.waiting);
        waiting.retain(|_, w| w.expires > Instant::now());
        let Some(entry) = waiting.get(id) else { return Err(Refusal::Stale) };
        if aws_lc_rs::constant_time::verify_slices_are_equal(entry.token.as_bytes(), token.as_bytes()).is_err() {
            return Err(Refusal::Stale);
        }
        let tag = signature.and_then(|s| s.strip_prefix("sha256=")).and_then(|s| hex::decode(s.trim()).ok());
        if tag.is_none_or(|tag| hmac::verify(&entry.key, body, &tag).is_err()) {
            return Err(Refusal::BadSignature);
        }
        let report: Callback = serde_json::from_slice(body).map_err(|_| Refusal::BadBody)?;
        let entry = waiting.remove(id).expect("found above");
        let outcome = if report.ok {
            Ok(())
        } else {
            let reason = report.error.unwrap_or_default();
            let reason: String = reason.chars().take(300).collect();
            Err(if reason.trim().is_empty() { "The downloader said it failed.".to_owned() } else { reason })
        };
        let _ = entry.done.send(outcome);
        Ok(())
    }
}

/// Stops waiting for a callback when the fetch ends, however it ends.
struct Forget {
    external: Arc<External>,
    id: String,
}

impl Drop for Forget {
    fn drop(&mut self) {
        lock(&self.external.waiting).remove(&self.id);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    Stale,
    BadSignature,
    BadBody,
}

/// What a downloader POSTs to its callback address.
#[derive(Debug, Deserialize)]
struct Callback {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

/// What to call the downloader in the apps.
fn name_of(mode: ExternalMode, program: &str, webhook_url: &str) -> String {
    match mode {
        ExternalMode::Command => Path::new(program).file_name().and_then(|n| n.to_str()).unwrap_or(program).to_owned(),
        ExternalMode::Webhook => {
            url::Url::parse(webhook_url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
        }
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// What to fetch, and what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FetchRequest {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
}

/// `GET /api/v1/external`
#[utoipa::path(
    get,
    operation_id = "external_settings",
    path = "/api/v1/external",
    tag = "settings",
    responses(
        (status = 200, description = "OK", body = ExternalSource),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn settings(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change where delune fetches from") {
        return denied;
    }
    Json(app.external.settings()).into_response()
}

/// `PUT /api/v1/external`
#[utoipa::path(
    put,
    operation_id = "external_update",
    path = "/api/v1/external",
    tag = "settings",
    request_body = ExternalSourceUpdate,
    responses(
        (status = 200, description = "Saved", body = ExternalSource),
        (status = 400, description = "Bad settings", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(update): Json<ExternalSourceUpdate>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change where delune fetches from") {
        return denied;
    }
    if update.enabled
        && let Some(refused) = refuse_in_open_mode(&app)
    {
        return refused;
    }
    let tidy = |list: &[String]| -> Vec<String> {
        list.iter().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect()
    };
    let mut saved = Saved {
        enabled: update.enabled,
        mode: update.mode,
        program: update.program.trim().to_owned(),
        arguments: tidy(&update.arguments),
        check_arguments: tidy(&update.check_arguments),
        webhook_url: update.webhook_url.trim().to_owned(),
        secret: lock(&app.external.saved).secret.clone(),
    };
    if !saved.webhook_url.is_empty()
        && let Err(reason) = check_webhook_url(&saved.webhook_url)
    {
        return error(StatusCode::BAD_REQUEST, "bad-webhook", reason);
    }
    if saved.enabled {
        match saved.mode {
            ExternalMode::Command => {
                if saved.program.is_empty() {
                    return error(StatusCode::BAD_REQUEST, "no-program", "Name the program delune should run.");
                }
                if !saved.arguments.iter().any(|a| a.contains("{url}")) {
                    return error(StatusCode::BAD_REQUEST, "no-url", "One argument has to contain {url}.");
                }
                if !saved.arguments.iter().any(|a| a.contains("{output}")) {
                    return error(
                        StatusCode::BAD_REQUEST,
                        "no-output",
                        "One argument has to contain {output}, the folder to write to.",
                    );
                }
            }
            ExternalMode::Webhook if saved.webhook_url.is_empty() => {
                return error(StatusCode::BAD_REQUEST, "no-webhook", "Give the webhook's address.");
            }
            ExternalMode::Webhook => {}
        }
    }
    let secret_changed = update.secret.is_some();
    match update.secret.as_deref().map(str::trim) {
        None => {}
        Some("") => saved.secret = None,
        Some(secret) => {
            if secret.len() > MAX_SECRET || !secret.chars().all(|c| c.is_ascii_graphic()) {
                return error(
                    StatusCode::BAD_REQUEST,
                    "bad-secret",
                    "The secret can only have letters, digits and symbols, no spaces.",
                );
            }
            let Some(sealed) = app.external.seal(secret) else {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "not-saved", "Couldn't keep the secret safely.");
            };
            saved.secret = Some(sealed);
        }
    }
    // Never the secret itself: only that it changed.
    tracing::info!(
        by = %user.username,
        mode = ?saved.mode,
        program = %saved.program,
        webhook = %saved.webhook_url,
        secret_changed,
        enabled = saved.enabled,
        "outside downloader changed"
    );
    app.external.set(saved);
    crate::events::changed(&app, crate::events::Topic::External);
    Json(app.external.settings()).into_response()
}

/// Running programs needs sign-in: in open mode anyone who can reach delune is an admin.
fn refuse_in_open_mode(app: &AppState) -> Option<Response> {
    (app.accounts.mode() == delune_core::api::AuthMode::Open).then(|| {
        error(
            StatusCode::FORBIDDEN,
            "needs-sign-in",
            "The fetch command runs programs on this server, so it needs sign-in: connect Navidrome first.",
        )
    })
}

/// `POST /api/v1/external/fetch`: hand a link to the downloader, then review what it got.
#[utoipa::path(
    post,
    operation_id = "external_fetch",
    path = "/api/v1/external/fetch",
    tag = "downloads",
    request_body = FetchRequest,
    responses(
        (status = 201, description = "Fetching", body = delune_core::api::DownloadJob),
        (status = 400, description = "Not a web address", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 409, description = "No downloader is set up", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn fetch(
    State(app): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(request): Json<FetchRequest>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "fetch with the command") {
        return denied;
    }
    if let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    let settings = app.external.settings();
    let ready = match settings.mode {
        ExternalMode::Command => !settings.program.is_empty(),
        ExternalMode::Webhook => !settings.webhook_url.is_empty(),
    };
    if !settings.enabled || !ready {
        return error(
            StatusCode::CONFLICT,
            "no-command",
            "No downloader is set up. Add one under Settings if you have one you trust.",
        );
    }
    let url = request.url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(char::is_whitespace) {
        return error(StatusCode::BAD_REQUEST, "bad-url", "That doesn't look like a web address.");
    }
    let title = request.title.trim();
    if title.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no-title", "Say what this is, so it can be reviewed.");
    }
    let callback_base = match settings.mode {
        ExternalMode::Command => String::new(),
        ExternalMode::Webhook => match callback_base(&app, &headers) {
            Some(base) => base,
            None => {
                return error(
                    StatusCode::CONFLICT,
                    "no-address",
                    "Set delune's address under Server, so the downloader can call back.",
                );
            }
        },
    };
    if let Some(refused) = crate::quotas::refuse(&app, &user.username, true) {
        return refused;
    }

    let (job, cancelled) =
        crate::downloads::begin_external(&app, &settings.name, title, request.artist.as_deref(), &user.username);
    let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
    tracing::info!(id = %job.id, by = %user.username, downloader = %settings.name, mode = ?settings.mode, "fetching with an outside downloader");
    let (app, id, url) = (app.clone(), job.id.clone(), url.to_owned());
    tokio::spawn(async move {
        match settings.mode {
            ExternalMode::Command => {
                crate::downloads::run_external(&app, &id, cancelled, run(&settings, &url, &staging)).await;
            }
            ExternalMode::Webhook => {
                let hook = Hook {
                    external: app.external.clone(),
                    webhook_url: settings.webhook_url.clone(),
                    secret: app.external.secret(),
                    callback_base,
                };
                crate::downloads::run_external(&app, &id, cancelled, hook.run(&id, &url, &staging)).await;
            }
        }
    });
    (StatusCode::CREATED, Json(job)).into_response()
}

/// Where a webhook downloader reaches delune: its public address, or the one this
/// request came to.
fn callback_base(app: &AppState, headers: &HeaderMap) -> Option<String> {
    if let Some(url) = crate::server_settings::public_url(app) {
        return Some(url.trim_end_matches('/').to_owned());
    }
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok())?;
    if host.is_empty() || host.contains(['/', '@', '?', '#', ' ']) {
        return None;
    }
    let https =
        headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|p| p.eq_ignore_ascii_case("https"));
    Some(format!("{}://{host}", if https { "https" } else { "http" }))
}

/// A webhook fetch: what it needs once the request that started it is gone.
struct Hook {
    external: Arc<External>,
    webhook_url: String,
    secret: Option<String>,
    callback_base: String,
}

impl Hook {
    /// Hand the link over, then wait for the signed callback.
    async fn run(self, id: &str, url: &str, staging: &Path) -> Result<(), String> {
        if let Err(e) = tokio::fs::create_dir_all(staging).await {
            return Err(format!("Couldn't make a folder to download into: {e}"));
        }
        let token = hex::encode(random_bytes::<32>());
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_deref().unwrap_or(&token).as_bytes());
        let callback = format!("{}/api/v1/external/callback/{id}/{token}", self.callback_base);
        let (answer, _forget) = self.external.expect_callback(id, token, key);
        let payload = serde_json::json!({
            "url": url,
            "output": staging.display().to_string(),
            "job_id": id,
            "callback": callback,
        });
        let status = post(&self.webhook_url, self.secret.as_deref(), &payload).await?;
        if !status.is_success() {
            return Err(format!("The webhook answered {}.", status.as_u16()));
        }
        match tokio::time::timeout(TIMEOUT, answer).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err("The downloader never called back.".to_owned()),
            Err(_) => Err("The downloader took longer than an hour; gave up.".to_owned()),
        }
    }
}

/// POST `body` to the webhook, refusing addresses it may not reach.
async fn post(webhook_url: &str, secret: Option<&str>, body: &serde_json::Value) -> Result<StatusCode, String> {
    let url = check_webhook_url(webhook_url).map_err(str::to_owned)?;
    let client = client_for(&url).await?;
    let mut request = client.post(url).json(body);
    if let Some(secret) = secret {
        request = request.bearer_auth(secret);
    }
    match request.send().await {
        Ok(response) => Ok(response.status()),
        Err(e) if e.is_timeout() => Err(format!("No answer in {} s.", ASK_TIMEOUT.as_secs())),
        Err(e) if e.is_connect() => Err("Couldn't connect.".to_owned()),
        Err(e) => Err(format!("Failed: {}", e.without_url())),
    }
}

/// A client that only reaches the addresses `url` resolves to now, once they're
/// checked, and follows no redirects: a DNS answer or a redirect can't move it onto
/// a forbidden address.
async fn client_for(url: &url::Url) -> Result<reqwest::Client, String> {
    let https = url.scheme() == "https";
    let builder = reqwest::Client::builder()
        .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(ASK_TIMEOUT);
    let builder = match url.host() {
        Some(url::Host::Ipv4(ip)) => {
            may_reach(IpAddr::V4(ip), https).map_err(str::to_owned)?;
            builder
        }
        Some(url::Host::Ipv6(ip)) => {
            may_reach(IpAddr::V6(ip), https).map_err(str::to_owned)?;
            builder
        }
        Some(url::Host::Domain(name)) => {
            let port = url.port_or_known_default().unwrap_or(443);
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((name, port)).await.map_err(|_| format!("Couldn't find {name}."))?.collect();
            if addrs.is_empty() {
                return Err(format!("Couldn't find {name}."));
            }
            for addr in &addrs {
                may_reach(addr.ip(), https).map_err(str::to_owned)?;
            }
            builder.resolve_to_addrs(name, &addrs)
        }
        None => return Err("That address has no host.".to_owned()),
    };
    builder.build().map_err(|e| format!("Couldn't get ready to send: {e}"))
}

/// Whether a webhook address is acceptable as written. Host names are checked again
/// when sent to, once they're resolved.
fn check_webhook_url(text: &str) -> Result<url::Url, &'static str> {
    let url = url::Url::parse(text).map_err(|_| "That isn't a web address.")?;
    let https = match url.scheme() {
        "https" => true,
        "http" => false,
        _ => return Err("The webhook has to be an https address."),
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Put the secret in the secret field, not the address.");
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => may_reach(IpAddr::V4(ip), https)?,
        Some(url::Host::Ipv6(ip)) => may_reach(IpAddr::V6(ip), https)?,
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            if matches!(name.as_str(), "metadata" | "metadata.google.internal" | "instance-data")
                || name.ends_with(".internal") && name.starts_with("metadata")
            {
                return Err("delune doesn't send to cloud metadata addresses.");
            }
        }
        None => return Err("That isn't a web address."),
    }
    Ok(url)
}

/// Whether delune may send a webhook to `ip`: never link-local or metadata addresses,
/// and plain http only to this machine or the local network.
fn may_reach(ip: IpAddr, https: bool) -> Result<(), &'static str> {
    let ip = canonical(ip);
    if forbidden(ip) {
        return Err("delune doesn't send to link-local or cloud metadata addresses.");
    }
    if !https && !local(ip) {
        return Err("Plain http only goes to this machine or the local network; use https.");
    }
    Ok(())
}

/// An IPv4 address written as IPv6 (`::ffff:a.b.c.d`), as IPv4.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Addresses no webhook goes to: link-local (where cloud metadata services live),
/// the metadata addresses themselves, and ones that aren't a single host.
fn forbidden(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => forbidden_v4(v4),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            v6.is_unspecified()
                || v6.is_multicast()
                // fe80::/10, link-local.
                || (s[0] & 0xffc0) == 0xfe80
                // AWS's metadata service over IPv6.
                || v6 == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
                // NAT64 (64:ff9b::/96) to a forbidden IPv4 address.
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
                    && forbidden_v4(Ipv4Addr::from_bits(u32::from(s[6]) << 16 | u32::from(s[7]))))
        }
    }
}

fn forbidden_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_link_local() // 169.254.0.0/16: AWS, GCP, Azure, DigitalOcean… metadata
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || o[0] == 0
        // Alibaba Cloud's metadata service.
        || v4 == Ipv4Addr::new(100, 100, 100, 200)
        // 192.0.0.0/24, IETF assignments, which hold Oracle Cloud's 192.0.0.192.
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
}

/// This machine or the local network: loopback, private ranges, carrier-grade NAT
/// (Tailscale), and IPv6 unique-local addresses.
fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// `POST /api/v1/external/callback/{id}/{token}`: a webhook downloader says it's
/// done. Not signed in: the single-use token in the address and the signature over
/// the body (`x-delune-signature: sha256=<hex>`) prove who it is.
#[utoipa::path(
    post,
    operation_id = "external_callback",
    path = "/api/v1/external/callback/{id}/{token}",
    tag = "downloads",
    security(()),
    params(
        ("id" = String, Path, description = "The job"),
        ("token" = String, Path, description = "The job's callback token"),
    ),
    request_body(content = String, description = r#"`{"ok": true}`, or `{"ok": false, "error": "…"}`"#),
    responses(
        (status = 204, description = "Taken"),
        (status = 400, description = "Not a callback", body = delune_core::api::ApiError),
        (status = 401, description = "Bad signature, or a stale or unknown token", body = delune_core::api::ApiError),
        (status = 413, description = "Too big"),
    ),
)]
pub async fn callback(
    State(app): State<AppState>,
    UrlPath((id, token)): UrlPath<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let signature = headers.get(SIGNATURE_HEADER).and_then(|v| v.to_str().ok());
    match app.external.answer(&id, &token, signature, &body) {
        Ok(()) => {
            tracing::info!(%id, "outside downloader called back");
            StatusCode::NO_CONTENT.into_response()
        }
        Err(Refusal::Stale) => {
            tracing::warn!(%id, "refused a callback with a stale or unknown token");
            error(StatusCode::UNAUTHORIZED, "stale-token", "That callback address has lapsed.")
        }
        Err(Refusal::BadSignature) => {
            tracing::warn!(%id, "refused a callback with a bad signature");
            error(StatusCode::UNAUTHORIZED, "bad-signature", "The signature doesn't match.")
        }
        Err(Refusal::BadBody) => {
            error(StatusCode::BAD_REQUEST, "bad-callback", r#"Send {"ok": true} or {"ok": false}."#)
        }
    }
}

/// `POST /api/v1/external/test`: try the saved downloader without fetching anything.
#[utoipa::path(
    post,
    operation_id = "external_test",
    path = "/api/v1/external/test",
    tag = "settings",
    responses(
        (status = 200, description = "How it went", body = ExternalTest),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn test(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "test the downloader") {
        return denied;
    }
    if let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    let settings = app.external.settings();
    let result = match settings.mode {
        ExternalMode::Command => test_command(&settings).await,
        ExternalMode::Webhook => test_webhook(&settings.webhook_url, app.external.secret().as_deref()).await,
    };
    Json(result).into_response()
}

fn tested(ok: bool, line: impl Into<String>) -> ExternalTest {
    let line: String = line.into();
    ExternalTest { ok, line: line.chars().take(120).collect() }
}

async fn test_webhook(webhook_url: &str, secret: Option<&str>) -> ExternalTest {
    if webhook_url.is_empty() {
        return tested(false, "No address");
    }
    let started = Instant::now();
    match post(webhook_url, secret, &serde_json::json!({ "test": true })).await {
        Ok(status) => {
            tested(status.is_success(), format!("{} in {} ms", status.as_u16(), started.elapsed().as_millis()))
        }
        Err(reason) => tested(false, reason),
    }
}

async fn test_command(settings: &ExternalSource) -> ExternalTest {
    if settings.program.is_empty() {
        return tested(false, "No program");
    }
    let Some(path) = find_program(&settings.program) else {
        return tested(false, format!("{} isn't installed where delune can see it.", settings.program));
    };
    if settings.check_arguments.is_empty() {
        return tested(true, path.display().to_string());
    }
    let run = tokio::process::Command::new(&path)
        .args(&settings.check_arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(ASK_TIMEOUT, run).await {
        Ok(Ok(output)) => {
            let text = String::from_utf8_lossy(if output.stdout.is_empty() { &output.stderr } else { &output.stdout })
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or_default()
                .to_owned();
            if output.status.success() {
                tested(true, if text.is_empty() { path.display().to_string() } else { text })
            } else {
                tested(false, format!("{} stopped ({}). {text}", settings.name, output.status))
            }
        }
        Ok(Err(e)) => tested(false, format!("Couldn't run {}: {e}", settings.name)),
        Err(_) => tested(false, format!("{} didn't finish in {} s.", settings.name, ASK_TIMEOUT.as_secs())),
    }
}

/// Where `program` is: a path as given, or the first match on `PATH`.
fn find_program(program: &str) -> Option<PathBuf> {
    let runnable = |path: &Path| {
        let Ok(meta) = std::fs::metadata(path) else { return false };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            meta.is_file()
        }
    };
    if program.contains(std::path::MAIN_SEPARATOR) || program.contains('/') {
        let path = PathBuf::from(program);
        return runnable(&path).then_some(path);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(program)).find(|p| runnable(p))
}

/// Run the command, returning what went wrong if anything did.
async fn run(settings: &ExternalSource, url: &str, staging: &Path) -> Result<(), String> {
    if let Err(e) = tokio::fs::create_dir_all(staging).await {
        return Err(format!("Couldn't make a folder to download into: {e}"));
    }
    let output = staging.display().to_string();
    let arguments: Vec<String> =
        settings.arguments.iter().map(|a| a.replace("{url}", url).replace("{output}", &output)).collect();
    let mut child = match tokio::process::Command::new(&settings.program)
        .args(&arguments)
        .current_dir(staging)
        .stdin(Stdio::null())
        // Downloaders print progress to stdout; an unread pipe would fill and stall them.
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{} isn't installed where delune can see it.", settings.program));
        }
        Err(e) => return Err(format!("Couldn't run {}: {e}", settings.program)),
    };

    // Keep the last few lines of output; a failure is usually explained there.
    let mut tail: Vec<String> = Vec::new();
    let mut lines = BufReader::new(child.stderr.take().expect("stderr is piped")).lines();
    let wait = async {
        while let Ok(Some(line)) = lines.next_line().await {
            if tail.len() == KEEP_OUTPUT {
                tail.remove(0);
            }
            tail.push(line);
        }
        child.wait().await
    };
    match tokio::time::timeout(TIMEOUT, wait).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(status)) => Err(format!("{} stopped ({status}). {}", settings.program, tail.join(" "))),
        Ok(Err(e)) => Err(format!("Couldn't wait for {}: {e}", settings.program)),
        Err(_) => Err(format!("{} took longer than an hour; gave up.", settings.program)),
    }
}

/// Whether a finished fetch left anything worth reviewing.
#[must_use]
pub fn status_of(files: usize, outcome: &Result<(), String>) -> JobStatus {
    match (files, outcome) {
        (0, _) | (_, Err(_)) => JobStatus::Failed,
        _ => JobStatus::Ready,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(program: &str, arguments: &[&str]) -> ExternalSource {
        ExternalSource {
            enabled: true,
            program: program.into(),
            arguments: arguments.iter().map(|a| (*a).to_owned()).collect(),
            ..ExternalSource::default()
        }
    }

    #[tokio::test]
    async fn runs_the_command_with_the_link_and_folder_filled_in() {
        let dir = std::env::temp_dir().join(format!("delune-external-{}", std::process::id()));
        let settings =
            command("sh", &["-c", "printf %s \"$1\" > \"$2/what-it-got.txt\"", "delune", "{url}", "{output}"]);
        run(&settings, "https://example.com/song", &dir).await.unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("what-it-got.txt")).unwrap(), "https://example.com/song");

        // A link can't become a command: arguments are passed as arguments.
        let sneaky = "https://example.com/x;touch%20/tmp/delune-should-not-exist";
        run(&settings, sneaky, &dir).await.unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("what-it-got.txt")).unwrap(), sneaky);
        assert!(!Path::new("/tmp/delune-should-not-exist").exists());

        let failing =
            run(&command("sh", &["-c", "echo nope >&2; exit 3", "delune", "{url}", "{output}"]), "https://x/y", &dir)
                .await;
        assert!(failing.unwrap_err().contains("nope"));
        let missing = run(&command("delune-not-a-program", &["{url}", "{output}"]), "https://x/y", &dir).await;
        assert!(missing.unwrap_err().contains("isn't installed"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_fetch_that_got_nothing_counts_as_failed() {
        assert_eq!(status_of(3, &Ok(())), JobStatus::Ready);
        assert_eq!(status_of(0, &Ok(())), JobStatus::Failed);
        assert_eq!(status_of(3, &Err("stopped".into())), JobStatus::Failed);
    }

    #[test]
    fn webhooks_never_reach_metadata_or_link_local_addresses() {
        for bad in [
            "http://169.254.169.254/latest/meta-data/",
            "https://169.254.169.254/",
            "https://169.254.1.1/",
            "https://[fd00:ec2::254]/",
            "https://[fe80::1]/",
            "https://[::ffff:169.254.169.254]/",
            "https://[64:ff9b::a9fe:a9fe]/",
            "https://100.100.100.200/",
            "https://192.0.0.192/",
            "https://0.0.0.0/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "file:///etc/passwd",
            "https://user:pass@example.com/",
        ] {
            assert!(check_webhook_url(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn plain_http_only_goes_to_this_machine_or_the_local_network() {
        for good in [
            "https://hooks.example.com/delune",
            "http://127.0.0.1:8080/hook",
            "http://[::1]/hook",
            "http://192.168.1.20/hook",
            "http://10.0.0.5/hook",
            "http://100.101.102.103/hook",
            "http://[fd12:3456::1]/hook",
            "http://localhost:9000/hook",
        ] {
            assert!(check_webhook_url(good).is_ok(), "{good} should be allowed");
        }
        for bad in ["http://8.8.8.8/hook", "http://[2001:db8::1]/hook"] {
            assert!(check_webhook_url(bad).is_err(), "{bad} should need https");
        }
    }

    #[tokio::test]
    async fn host_names_are_checked_once_resolved() {
        // localhost resolves to loopback, which plain http may reach.
        assert!(client_for(&url::Url::parse("http://localhost:9/").unwrap()).await.is_ok());
        // An address is held to the rules however it's written.
        let err = client_for(&url::Url::parse("http://[::ffff:a9fe:a9fe]/").unwrap()).await.unwrap_err();
        assert!(err.contains("metadata"), "{err}");
    }

    fn sign(key: &[u8], body: &[u8]) -> String {
        format!("sha256={}", hex::encode(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), body).as_ref()))
    }

    #[test]
    fn callbacks_need_the_token_and_a_good_signature() {
        let external = Arc::new(External::default());
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"s3cret");
        let (mut answer, forget) = external.expect_callback("job1", "tok".into(), key);
        let body = br#"{"ok": true}"#;
        assert_eq!(external.answer("job1", "nope", Some(&sign(b"s3cret", body)), body), Err(Refusal::Stale));
        assert_eq!(external.answer("job2", "tok", Some(&sign(b"s3cret", body)), body), Err(Refusal::Stale));
        assert_eq!(external.answer("job1", "tok", Some(&sign(b"wrong", body)), body), Err(Refusal::BadSignature));
        assert_eq!(external.answer("job1", "tok", None, body), Err(Refusal::BadSignature));
        assert_eq!(external.answer("job1", "tok", Some("sha256=zz"), body), Err(Refusal::BadSignature));
        assert!(answer.try_recv().is_err(), "nothing refused got through");
        external.answer("job1", "tok", Some(&sign(b"s3cret", body)), body).unwrap();
        assert_eq!(answer.try_recv().unwrap(), Ok(()));
        // Single use: the same callback again is stale.
        assert_eq!(external.answer("job1", "tok", Some(&sign(b"s3cret", body)), body), Err(Refusal::Stale));
        drop(forget);

        // A fetch that ended takes its callback address with it.
        let (_answer, forget) = external.expect_callback("job3", "tok".into(), hmac::Key::new(hmac::HMAC_SHA256, b"k"));
        drop(forget);
        assert_eq!(external.answer("job3", "tok", Some(&sign(b"k", body)), body), Err(Refusal::Stale));
    }

    #[test]
    fn the_secret_is_sealed_and_never_shown() {
        let external = External::default();
        let sealed = external.seal("hunter2-secret").unwrap();
        assert!(!sealed.contains("hunter2"));
        external.set(Saved { secret: Some(sealed), ..Saved::default() });
        assert_eq!(external.secret().as_deref(), Some("hunter2-secret"));
        let shown = serde_json::to_string(&external.settings()).unwrap();
        assert!(shown.contains(r#""secret_set":true"#) && !shown.contains("hunter2"), "{shown}");
    }

    #[tokio::test]
    async fn the_test_button_finds_the_program_and_runs_the_check() {
        let mut settings = command("sh", &[]);
        let found = test_command(&settings).await;
        assert!(found.ok && found.line.ends_with("/sh"), "{found:?}");
        settings.check_arguments = vec!["-c".into(), "echo tool 1.2".into()];
        settings.name = "sh".into();
        assert_eq!(test_command(&settings).await, ExternalTest { ok: true, line: "tool 1.2".into() });
        let missing = test_command(&command("delune-not-a-program", &[])).await;
        assert!(!missing.ok && missing.line.contains("isn't installed"), "{missing:?}");
    }
}
