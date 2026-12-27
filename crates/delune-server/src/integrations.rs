//! Integrations: Deezer, Qobuz, Tidal and YouTube Music, fetched with the admin's own
//! account through a downloader program they install.
//!
//! delune itself has no decryption, stream unlocking, private app keys or request
//! signing for any service, and never will. Everything service-specific lives in the
//! downloader program (by default `/opt/delune-rip/delune-rip`). delune's part is the
//! Integrations settings, keeping each login sealed, the connect check, the order
//! services are tried in, handing hunts over one at a time, and reviewing what comes
//! back like any other download.
//!
//! # The downloader protocol
//!
//! delune runs the program directly (no shell) with argument templates that may hold
//! [`crate::external::PLACEHOLDERS`] and `{provider}` (`deezer`, `qobuz`, `tidal`,
//! `youtube-music`). The login goes only in the environment, as `DELUNE_CREDENTIAL`,
//! with `DELUNE_PROVIDER`; never in an argument, never in a log.
//!
//! - `check {provider}`: exit 0, its last stdout line a JSON object
//!   `{"account":"…","plan":"…","lossless":true}`. Exit 77: the login was refused.
//! - `fetch …`: exit 0 with at least one file in `{output}`. Exit 3: not on this
//!   service (the next is tried quietly). Exit 77: the login was refused or expired
//!   (admins are told, and the next is tried). Anything else failed.
//! - `login {provider}` (Tidal): JSON lines, first `{"open":"https://…","code":"…"}`,
//!   later `{"credential":"…"}`, then exit 0, within ten minutes.
//!
//! While checking or fetching, the program may print a line that is exactly
//! `{"credential":"…"}`: a refreshed login (Tidal's renew weekly). delune seals it in
//! place of the old one, and such a line is never logged or kept with the output.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use delune_core::api::{
    ApiError, CredentialKind, DEFAULT_INTEGRATION_PER_DAY, DownloadJob, Hunt, HuntStatus, Integration,
    IntegrationAccount, IntegrationArgs, IntegrationDownloader, IntegrationLogin, IntegrationOrder, IntegrationState,
    IntegrationUpdate, LoginState, MAX_INTEGRATION_PER_DAY, NotificationKind,
};
use delune_core::{Provider, SourcePolicy};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::external::{Ending, Metadata, PLACEHOLDERS};
use crate::navidrome_keys::{load_secret_file, random_bytes};
use crate::store::Database;

/// Where the downloader program is, unless an admin says otherwise.
pub const DEFAULT_PROGRAM: &str = "/opt/delune-rip/delune-rip";
/// The services delune has integrations for, in their first order.
pub const PROVIDERS: [Provider; 4] = [Provider::Deezer, Provider::Qobuz, Provider::Tidal, Provider::YoutubeMusic];
/// The environment variable the login goes in.
pub const ENV_CREDENTIAL: &str = "DELUNE_CREDENTIAL";
/// The environment variable naming the service.
pub const ENV_PROVIDER: &str = "DELUNE_PROVIDER";
/// The downloader's exit code for "not on this service".
pub const EXIT_NOT_HERE: i32 = 3;
/// The downloader's exit code for "the service refused the login".
pub const EXIT_REFUSED: i32 = 77;

const STORE_KEY: &str = "integrations";
const USED_KEY: &str = "integrations-used";
/// Where the source order is kept for everything that asks [`SourcePolicy::search_order`].
pub const POLICY_KEY: &str = "source-policy";
const SECRET_FILE: &str = "integrations.secret";
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long starting a sign-in waits for the link and code.
const LOGIN_FIRST_LINE: Duration = Duration::from_secs(20);
/// Lines of the program's output kept; the last is shown when it fails.
const KEEP_OUTPUT: usize = 20;
const LINE_LIMIT: usize = 300;
/// The longest login taken: a cookies.txt export is a few kilobytes.
const MAX_CREDENTIAL: usize = 64 * 1024;
const MAX_PROGRAM: usize = 512;
const MAX_ARGS: usize = 40;

/// Every placeholder an integration's arguments may hold.
fn keys() -> Vec<&'static str> {
    PLACEHOLDERS.iter().copied().chain(["provider"]).collect()
}

/// The service's name in arguments and the environment: `deezer`, `youtube-music`.
#[must_use]
pub fn slug(provider: Provider) -> &'static str {
    match provider {
        Provider::Deezer => "deezer",
        Provider::Qobuz => "qobuz",
        Provider::Tidal => "tidal",
        Provider::YoutubeMusic => "youtube-music",
        _ => "",
    }
}

/// The integration a path segment names (`deezer`, `qobuz`, `tidal`, `youtube-music`),
/// matched exactly; none for anything else, Soulseek included.
#[must_use]
pub fn provider_from_slug(slug: &str) -> Option<Provider> {
    match slug {
        "deezer" => Some(Provider::Deezer),
        "qobuz" => Some(Provider::Qobuz),
        "tidal" => Some(Provider::Tidal),
        "youtube-music" => Some(Provider::YoutubeMusic),
        _ => None,
    }
}

/// How the login is given for `provider`.
#[must_use]
pub const fn credential_kind(provider: Provider) -> CredentialKind {
    match provider {
        Provider::YoutubeMusic => CredentialKind::Lines,
        Provider::Tidal => CredentialKind::SignIn,
        _ => CredentialKind::Line,
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// The arguments the downloader program expects, per action.
#[must_use]
pub fn default_args(provider: Provider) -> IntegrationArgs {
    let fetch = if provider == Provider::Deezer {
        strings(&["fetch", "deezer", "--url", "{deezer_url}", "--out", "{output}"])
    } else {
        strings(&[
            "fetch",
            "{provider}",
            "--artist",
            "{artist}",
            "--album",
            "{album}",
            "--upc",
            "{upc}",
            "--tracks",
            "{track_count}",
            "--out",
            "{output}",
        ])
    };
    IntegrationArgs {
        check: strings(&["check", "{provider}"]),
        fetch,
        login: if provider == Provider::Tidal { strings(&["login", "{provider}"]) } else { Vec::new() },
    }
}

/// One service's saved settings, its login sealed.
#[derive(Clone, Serialize, Deserialize)]
struct Service {
    #[serde(default)]
    enabled: bool,
    program: String,
    args: IntegrationArgs,
    /// Sealed with the key in `integrations.secret`, base64.
    #[serde(default)]
    credential: Option<String>,
    #[serde(default)]
    state: IntegrationState,
    #[serde(default)]
    account: Option<IntegrationAccount>,
    #[serde(default)]
    checked_at: Option<u64>,
    #[serde(default)]
    last_error: Option<String>,
    per_day: u32,
    /// Which saved login this is: one more on every connect or disconnect. A run keeps
    /// what it learns (a refreshed login, a check, a refusal) only while it's the same.
    #[serde(default)]
    generation: u64,
}

impl Service {
    fn new(provider: Provider) -> Self {
        Self {
            enabled: false,
            program: DEFAULT_PROGRAM.to_owned(),
            args: default_args(provider),
            credential: None,
            state: IntegrationState::NotConnected,
            account: None,
            checked_at: None,
            last_error: None,
            per_day: DEFAULT_INTEGRATION_PER_DAY,
            generation: 0,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    services: BTreeMap<Provider, Service>,
    /// The admin's order; every integration once.
    #[serde(default)]
    order: Vec<Provider>,
}

impl Saved {
    /// Every integration present once, in a whole order.
    fn complete(mut self) -> Self {
        for provider in PROVIDERS {
            self.services.entry(provider).or_insert_with(|| Service::new(provider));
        }
        let mut order: Vec<Provider> = Vec::new();
        for provider in self.order.iter().copied().chain(PROVIDERS) {
            if PROVIDERS.contains(&provider) && !order.contains(&provider) {
                order.push(provider);
            }
        }
        self.order = order;
        self
    }

    fn service(&self, provider: Provider) -> Service {
        self.services.get(&provider).cloned().unwrap_or_else(|| Service::new(provider))
    }
}

/// Fetches started on one day, per service.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Used {
    /// Days since 1970, UTC.
    day: u64,
    count: u32,
}

/// The integrations, their sealed logins and what's running.
pub struct Integrations {
    store: Option<Arc<Database>>,
    cipher: LessSafeKey,
    saved: Mutex<Saved>,
    used: Mutex<BTreeMap<Provider, Used>>,
    logins: Mutex<HashMap<Provider, IntegrationLogin>>,
    /// One fetch at a time, server-wide; the rest wait their turn.
    turn: tokio::sync::Semaphore,
    /// Days added to the clock, so tests can reach tomorrow.
    days_ahead: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for Integrations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Integrations").finish_non_exhaustive()
    }
}

impl Default for Integrations {
    fn default() -> Self {
        Self::with(None, &random_bytes::<32>())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn today() -> u64 {
    now() / 86_400
}

impl Integrations {
    /// Settings saved in `db`, the logins sealed with the key in `data_dir`.
    #[must_use]
    pub fn open(db: &Arc<Database>, data_dir: &Path) -> Self {
        let Some(key) = load_secret_file(data_dir, SECRET_FILE) else {
            tracing::warn!(
                "couldn't keep a key for integration logins; they will need connecting again after a restart"
            );
            return Self::with(Some(db.clone()), &random_bytes::<32>());
        };
        Self::with(Some(db.clone()), &key)
    }

    fn with(store: Option<Arc<Database>>, key: &[u8; 32]) -> Self {
        let saved: Saved = store.as_ref().and_then(|db| db.load(STORE_KEY)).unwrap_or_default();
        let used = store.as_ref().and_then(|db| db.load(USED_KEY)).unwrap_or_default();
        let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("32 bytes is an AES-256 key"));
        let mut saved = saved.complete();
        let mut lost = false;
        for (provider, service) in &mut saved.services {
            // Sealed with a key that's gone (its file lost or replaced): it can't be used
            // until it's connected again, and doesn't claim to be connected.
            let opens = |sealed: &str| open_with(&cipher, *provider, sealed).is_some();
            if service.credential.as_deref().is_some_and(|c| !opens(c))
                && service.state != IntegrationState::NeedsReconnect
            {
                service.state = IntegrationState::NeedsReconnect;
                service.account = None;
                service.last_error = Some(format!(
                    "delune can't open the saved {} login any more (its key changed). Connect it again.",
                    provider.name()
                ));
                lost = true;
            }
        }
        if lost && let Some(db) = &store {
            tracing::warn!("some integration logins can't be opened with this key; they need reconnecting");
            db.save(STORE_KEY, &saved);
            db.save(POLICY_KEY, &policy_of(&saved));
        }
        Self {
            store,
            cipher,
            saved: Mutex::new(saved),
            used: Mutex::new(used),
            logins: Mutex::default(),
            turn: tokio::sync::Semaphore::new(1),
            days_ahead: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Today, for the daily limits: days since 1970, UTC.
    fn day(&self) -> u64 {
        today() + self.days_ahead.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Move the clock `days` on, as if that many days had passed.
    #[cfg(test)]
    pub(crate) fn pass_days(&self, days: u64) {
        self.days_ahead.fetch_add(days, std::sync::atomic::Ordering::Relaxed);
    }

    /// Hold the one fetch turn, so whatever is handed over waits.
    #[cfg(test)]
    pub(crate) async fn hold_turn(&self) -> tokio::sync::SemaphorePermit<'_> {
        self.turn.acquire().await.expect("the turn is never closed")
    }

    fn aad(provider: Provider) -> Vec<u8> {
        format!("integration-credential:{}", slug(provider)).into_bytes()
    }

    fn seal(&self, provider: Provider, credential: &str) -> Option<String> {
        let nonce = random_bytes::<NONCE_LEN>();
        let mut data = credential.as_bytes().to_vec();
        self.cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(Self::aad(provider)), &mut data)
            .ok()?;
        let mut out = nonce.to_vec();
        out.extend(data);
        Some(STANDARD.encode(out))
    }

    fn unseal(&self, provider: Provider, sealed: &str) -> Option<String> {
        open_with(&self.cipher, provider, sealed)
    }

    /// The saved login for `provider`, if there is one and it still opens.
    #[must_use]
    pub fn credential(&self, provider: Provider) -> Option<String> {
        let sealed = lock(&self.saved).service(provider).credential?;
        self.unseal(provider, &sealed)
    }

    /// `provider`'s settings and its saved login, read together, with which login it is.
    fn login(&self, provider: Provider) -> (Service, Option<String>) {
        let service = lock(&self.saved).service(provider);
        let credential = service.credential.as_deref().and_then(|c| self.unseal(provider, c));
        (service, credential)
    }

    /// Change `provider`'s settings only while its saved login is still `generation`:
    /// what a run learned about an older login doesn't touch a newer one. True when it did.
    fn change_if(&self, provider: Provider, generation: u64, f: impl FnOnce(&mut Service)) -> bool {
        let mut saved = lock(&self.saved);
        let mut service = saved.service(provider);
        if service.generation != generation {
            return false;
        }
        f(&mut service);
        saved.services.insert(provider, service);
        self.persist(&saved);
        true
    }

    /// Change `provider`'s settings, then save them and the source order.
    fn change(&self, provider: Provider, f: impl FnOnce(&mut Service)) {
        let mut saved = lock(&self.saved);
        let mut service = saved.service(provider);
        f(&mut service);
        saved.services.insert(provider, service);
        self.persist(&saved);
    }

    fn persist(&self, saved: &Saved) {
        if let Some(db) = &self.store {
            db.save(STORE_KEY, saved);
            db.save(POLICY_KEY, &policy_of(saved));
        }
    }

    /// Save a new login for `provider`, which needs a check before hunts use it; `None`
    /// forgets it.
    ///
    /// False when it couldn't be sealed, and nothing changed.
    #[must_use]
    pub fn set_credential(&self, provider: Provider, credential: Option<&str>) -> bool {
        let sealed = match credential {
            Some(c) => match self.seal(provider, c) {
                Some(sealed) => Some(sealed),
                None => return false,
            },
            None => None,
        };
        self.change(provider, |s| {
            s.credential = sealed;
            s.generation += 1;
            s.state = IntegrationState::NotConnected;
            s.account = None;
            s.checked_at = None;
            s.last_error = None;
        });
        true
    }

    /// The downloader refreshed `provider`'s login `generation`: keep it in place of
    /// that one, unless it was disconnected or replaced meanwhile.
    fn refresh_credential(&self, provider: Provider, generation: u64, credential: &str) {
        let Some(sealed) = self.seal(provider, credential) else { return };
        if self.change_if(provider, generation, |s| s.credential = Some(sealed)) {
            tracing::info!(provider = slug(provider), "integration login refreshed by the downloader");
        } else {
            tracing::info!(provider = slug(provider), "dropped a refreshed login for one since replaced");
        }
    }

    /// The service refused login `generation`: true when that's news (it was usable
    /// before). A refusal of a login since replaced or disconnected changes nothing.
    fn refused(&self, provider: Provider, generation: u64) -> bool {
        let mut news = false;
        self.change_if(provider, generation, |s| {
            news = s.state != IntegrationState::NeedsReconnect;
            s.state = IntegrationState::NeedsReconnect;
            s.last_error = Some(format!("{} refused the login. Connect it again.", provider.name()));
        });
        news
    }

    fn used_today(&self, provider: Provider, day: u64) -> u32 {
        lock(&self.used).get(&provider).filter(|u| u.day == day).map_or(0, |u| u.count)
    }

    /// A fetch taken for `day` that never ran: it doesn't count.
    fn give_back(&self, provider: Provider, day: u64) {
        let mut used = lock(&self.used);
        if let Some(entry) = used.get_mut(&provider).filter(|u| u.day == day && u.count > 0) {
            entry.count -= 1;
            if let Some(db) = &self.store {
                db.save(USED_KEY, &*used);
            }
        }
    }

    /// Count one fetch against `provider`'s limit for `day`: false when it's used up.
    fn take_on(&self, provider: Provider, day: u64) -> bool {
        let limit = lock(&self.saved).service(provider).per_day;
        let mut used = lock(&self.used);
        let entry = used.entry(provider).or_default();
        if entry.day != day {
            *entry = Used { day, count: 0 };
        }
        if entry.count >= limit {
            return false;
        }
        entry.count += 1;
        if let Some(db) = &self.store {
            db.save(USED_KEY, &*used);
        }
        true
    }

    /// `provider` as the apps see it: the login only as `credential_set`.
    #[must_use]
    pub fn view(&self, provider: Provider) -> Integration {
        let saved = lock(&self.saved).clone();
        self.view_of(&saved, provider)
    }

    fn view_of(&self, saved: &Saved, provider: Provider) -> Integration {
        let service = saved.service(provider);
        let credential_set = service.credential.as_deref().and_then(|c| self.unseal(provider, c)).is_some();
        let in_use = usable(&service) && credential_set;
        Integration {
            provider,
            name: provider.name().to_owned(),
            enabled: service.enabled,
            state: service.state,
            credential_set,
            account: service.account,
            checked_at: service.checked_at,
            last_error: service.last_error,
            credential_kind: credential_kind(provider),
            program: service.program,
            args: service.args,
            per_day: service.per_day,
            used_today: self.used_today(provider, self.day()),
            position: saved.order.iter().position(|p| *p == provider).map_or(0, |i| i + 1),
            in_use,
        }
    }

    /// Every integration, in the admin's order.
    #[must_use]
    pub fn list(&self) -> Vec<Integration> {
        let saved = lock(&self.saved).clone();
        saved.order.iter().map(|p| self.view_of(&saved, *p)).collect()
    }

    /// The source order everything asks: Soulseek, then the integrations switched on
    /// and connected, in the admin's order.
    #[must_use]
    pub fn policy(&self) -> SourcePolicy {
        policy_of(&lock(&self.saved))
    }

    /// The integrations a hunt tries, in order ([`SourcePolicy::search_order`]).
    #[must_use]
    pub fn in_order(&self) -> Vec<Provider> {
        self.policy().search_order().into_iter().filter(|p| PROVIDERS.contains(p)).collect()
    }

    fn set_order(&self, order: Vec<Provider>) {
        let mut saved = lock(&self.saved);
        saved.order = order;
        let whole = std::mem::take(&mut *saved).complete();
        *saved = whole;
        self.persist(&saved);
    }
}

/// Today's fetches taken for one hand-over, one per service, when it was handed over.
/// A service whose turn never comes (the job was stopped, another got it first, it
/// had nothing to look the album up by, or the program isn't installed) gets its
/// slot back.
pub(crate) struct Reserved {
    integrations: Arc<Integrations>,
    day: u64,
    /// In the order they're tried.
    providers: Vec<Provider>,
    /// Those not run yet.
    left: Vec<Provider>,
}

impl Reserved {
    /// Take one of today's fetches from each of `providers` that has room, in one go per
    /// service, so two hand-overs can't both take the last.
    pub(crate) fn take(integrations: &Arc<Integrations>, providers: &[Provider]) -> Self {
        let day = integrations.day();
        let taken: Vec<Provider> = providers.iter().copied().filter(|p| integrations.take_on(*p, day)).collect();
        Self { integrations: integrations.clone(), day, providers: taken.clone(), left: taken }
    }

    /// The services that got a slot, in order.
    pub(crate) fn providers(&self) -> &[Provider] {
        &self.providers
    }

    /// `provider`'s run is starting: its slot is used.
    fn spend(&mut self, provider: Provider) {
        self.left.retain(|p| *p != provider);
    }

    /// `provider` didn't run after all: give its slot back.
    fn give_back(&mut self, provider: Provider) {
        self.left.retain(|p| *p != provider);
        self.integrations.give_back(provider, self.day);
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        for provider in std::mem::take(&mut self.left) {
            self.integrations.give_back(provider, self.day);
        }
    }
}

/// `sealed`, `provider`'s login, opened with `cipher`; none when it doesn't open.
fn open_with(cipher: &LessSafeKey, provider: Provider, sealed: &str) -> Option<String> {
    let bytes = STANDARD.decode(sealed).ok()?;
    let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut data = data.to_vec();
    let plain = cipher.open_in_place(nonce, Aad::from(Integrations::aad(provider)), &mut data).ok()?;
    String::from_utf8(plain.to_vec()).ok()
}

/// Switched on and connected.
fn usable(service: &Service) -> bool {
    service.enabled && service.state == IntegrationState::Connected && service.credential.is_some()
}

fn policy_of(saved: &Saved) -> SourcePolicy {
    SourcePolicy { enabled_streaming: saved.order.iter().copied().filter(|p| usable(&saved.service(*p))).collect() }
}

// ---- Reading the program's output -------------------------------------------------

/// A refreshed login, when `line` is exactly `{"credential":"…"}`.
#[must_use]
pub fn credential_line(line: &str) -> Option<String> {
    let line = line.trim();
    if !line.starts_with('{') {
        return None;
    }
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(line).ok()?;
    if object.len() != 1 {
        return None;
    }
    let credential = object.get("credential")?.as_str()?;
    (!credential.is_empty() && !credential.contains('\0')).then(|| credential.to_owned())
}

/// A line that looks like it carries a login, whether or not it's well formed: never
/// kept, never logged.
fn looks_like_credential(line: &str) -> bool {
    line.contains("\"credential\"")
}

/// The account a check found, from its last stdout line.
///
/// # Errors
/// What's wrong, in a line, when the line isn't the JSON the protocol asks for.
pub fn parse_check(last_line: Option<&str>) -> Result<IntegrationAccount, String> {
    const NO_ACCOUNT: &str = "The downloader didn't say which account it found.";
    let line = last_line.map(str::trim).filter(|l| l.starts_with('{')).ok_or(NO_ACCOUNT)?;
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(line).map_err(|_| NO_ACCOUNT)?;
    let tidy = |text: &str, max: usize| -> String {
        text.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_owned()
    };
    let account = object.get("account").and_then(|a| a.as_str()).map(|a| tidy(a, 80)).filter(|a| !a.is_empty());
    let Some(account) = account else { return Err(NO_ACCOUNT.to_owned()) };
    let plan = match object.get("plan") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(plan)) => Some(tidy(plan, 40)).filter(|p| !p.is_empty()),
        Some(_) => return Err("The downloader's plan wasn't text.".to_owned()),
    };
    let lossless = match object.get("lossless") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Bool(b)) => Some(*b),
        Some(_) => return Err("The downloader's lossless wasn't true or false.".to_owned()),
    };
    Ok(IntegrationAccount { account, plan, lossless })
}

/// What one run of the program left.
#[derive(Debug, Default)]
struct Run {
    /// Its exit code; none when killed by a signal, timed out or never started.
    code: Option<i32>,
    /// Such as `exit 3`, `timed out`.
    status: String,
    /// Why it didn't start.
    not_started: Option<String>,
    /// Its last stdout line, a login line never.
    last_stdout: Option<String>,
    /// The latest line on either stream that says why it didn't work
    /// ([`crate::external::telling_line`]): never a timing, progress or summary line,
    /// secrets hidden, a login line never.
    said: Option<String>,
    /// A refreshed login it printed, the last one.
    credential: Option<String>,
}

#[derive(Default)]
struct Seen {
    tail: std::collections::VecDeque<String>,
    last_stdout: Option<String>,
    credential: Option<String>,
    /// The logins this run knows (the one it was given, any it printed): a line
    /// holding one is dropped, however the program came to print it.
    secrets: Vec<String>,
}

/// Shorter than this, a login could match ordinary words, so it isn't searched for.
const MIN_SECRET: usize = 6;

impl Seen {
    /// Knowing `secret`. A cookies.txt export is many lines; each cookie's value (its
    /// last tab-separated field) is searched for on its own, comments left out. So are
    /// the token of Qobuz's `id:token` and each `…token` in a login that's JSON.
    fn with_secret(secret: Option<&str>) -> Self {
        let mut secrets: Vec<String> = secret
            .into_iter()
            .flat_map(str::lines)
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split('\t').next_back())
            .map(str::trim)
            .filter(|v| v.len() >= MIN_SECRET)
            .map(str::to_owned)
            .collect();
        if let Some(secret) = secret.map(str::trim) {
            // Qobuz's `id:token`, on one line: the token on its own.
            if let Some((_, token)) = secret.split_once(':').filter(|_| !secret.contains('\n')) {
                secrets.push(token.trim().to_owned());
            }
            // A login that's JSON (Tidal's): each token in it on its own.
            if let Ok(serde_json::Value::Object(fields)) = serde_json::from_str::<serde_json::Value>(secret) {
                let tokens = fields.iter().filter(|(k, _)| k.ends_with("token")).filter_map(|(_, v)| v.as_str());
                secrets.extend(tokens.map(str::to_owned));
            }
            secrets.retain(|s| s.len() >= MIN_SECRET);
        }
        Self { secrets, ..Self::default() }
    }

    fn take(&mut self, line: &str, stdout: bool) -> Option<String> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        if let Some(credential) = credential_line(line) {
            if credential.len() >= MIN_SECRET {
                self.secrets.push(credential.clone());
            }
            self.credential = Some(credential);
            return None;
        }
        if looks_like_credential(line) || self.secrets.iter().any(|s| line.contains(s.as_str())) {
            return None;
        }
        let kept: String = line.chars().take(LINE_LIMIT).collect();
        if self.tail.len() == KEEP_OUTPUT {
            self.tail.pop_front();
        }
        self.tail.push_back(kept.clone());
        if stdout {
            self.last_stdout = Some(kept.clone());
        }
        Some(kept)
    }
}

/// Read `stream` to its end line by line (`\n` or `\r`), each line no longer than it
/// needs to be, handing every line kept to `each`.
async fn drain(mut stream: impl AsyncRead + Unpin, seen: &Mutex<Seen>, stdout: bool, each: &(dyn Fn(&str) + Sync)) {
    let mut buffer = vec![0u8; 8 * 1024];
    let mut line: Vec<u8> = Vec::new();
    let flush = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line).into_owned();
        line.clear();
        if let Some(kept) = lock(seen).take(&text, stdout) {
            each(&kept);
        }
    };
    loop {
        let read = match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        for &byte in &buffer[..read] {
            if byte == b'\n' || byte == b'\r' {
                flush(&mut line);
            // A login line can be long; anything else is cut when kept.
            } else if line.len() < MAX_CREDENTIAL + 64 {
                line.push(byte);
            }
        }
    }
    flush(&mut line);
}

/// Run `program` once with `arguments`, `credential` in its environment only.
async fn run(
    program: &str,
    arguments: &[String],
    provider: Provider,
    credential: Option<&str>,
    cwd: Option<&Path>,
    timeout: Duration,
    each_stdout_line: &(dyn Fn(&str) + Sync),
) -> Run {
    let name = crate::external::find_program(program)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| {
            Path::new(program).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        });
    let mut command = tokio::process::Command::new(program);
    command
        .args(arguments)
        .env(ENV_PROVIDER, slug(provider))
        .env_remove(ENV_CREDENTIAL)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(credential) = credential {
        command.env(ENV_CREDENTIAL, credential);
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Run {
                status: "not found".into(),
                not_started: Some(format!(
                    "{} isn't installed where delune can see it.",
                    if name.is_empty() { "The downloader" } else { &name }
                )),
                ..Run::default()
            };
        }
        Err(e) => {
            return Run {
                status: "not started".into(),
                not_started: Some(format!("Couldn't run the downloader: {e}")),
                ..Run::default()
            };
        }
    };
    let seen = Mutex::new(Seen::with_secret(credential));
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let nothing = |_: &str| {};
    let wait = async {
        tokio::join!(drain(stdout, &seen, true, each_stdout_line), drain(stderr, &seen, false, &nothing));
        child.wait().await
    };
    let waited = tokio::time::timeout(timeout, wait).await;
    let seen = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
    // Everything it printed last, for working out what happened; only one chosen line
    // ever reaches the apps.
    if !seen.tail.is_empty() {
        let printed: Vec<String> = seen.tail.iter().map(|l| crate::external::redacted(l)).collect();
        tracing::info!(provider = slug(provider), program = %program, tail = ?printed, "integration output");
    }
    let (code, status) = match &waited {
        Ok(Ok(status)) => (status.code(), status.code().map_or_else(|| status.to_string(), |c| format!("exit {c}"))),
        Ok(Err(_)) => (None, "unknown".to_owned()),
        Err(_) => (None, "timed out".to_owned()),
    };
    Run {
        code,
        status,
        not_started: None,
        last_stdout: seen.last_stdout,
        said: crate::external::telling_line(seen.tail.iter()),
        credential: seen.credential,
    }
}

/// An action's arguments, filled in. The login is never among the values.
fn arguments(templates: &[String], provider: Provider, meta: &Metadata, output: &str) -> Vec<String> {
    let keys = keys();
    let value = |key: &str| {
        Some(match key {
            "provider" => slug(provider).to_owned(),
            "output" => output.to_owned(),
            "url" => meta.deezer_url().unwrap_or_default(),
            _ => meta.value(key),
        })
    };
    templates.iter().map(|t| crate::external::fill_keys(t, &keys, value)).collect()
}

/// Whether the fetch needs a link delune doesn't have for this album.
fn needs_missing_link(templates: &[String], meta: &Metadata) -> bool {
    meta.deezer_url().is_none() && templates.iter().any(|t| t.contains("{deezer_url}") || t.contains("{url}"))
}

/// What to say when `provider`'s program failed (`status`, such as `exit 1`), with
/// the line it said why in, if any.
fn stopped(provider: Provider, status: &str, said: Option<&str>) -> String {
    crate::external::stopped(provider.name(), status, said)
}

// ---- Checking ----------------------------------------------------------------------

/// Run `provider`'s check and keep what it says.
pub async fn check(app: &AppState, provider: Provider) -> Integration {
    let integrations = &app.integrations;
    let (service, credential) = integrations.login(provider);
    let generation = service.generation;
    let Some(credential) = credential else {
        integrations.change_if(provider, generation, |s| {
            s.state = IntegrationState::NotConnected;
            s.last_error = Some("Connect it first.".to_owned());
        });
        return integrations.view(provider);
    };
    let args = arguments(&service.args.check, provider, &Metadata::default(), "");
    let ran = run(&service.program, &args, provider, Some(&credential), None, CHECK_TIMEOUT, &|_| {}).await;
    tracing::info!(
        provider = slug(provider),
        program = %service.program,
        args = ?crate::external::loggable_args(&args),
        status = %ran.status,
        "integration check finished"
    );
    if let Some(fresh) = &ran.credential {
        integrations.refresh_credential(provider, generation, fresh);
    }
    // What it found is about this login only: a newer one keeps its own state.
    let checked_at = Some(now());
    let keep = |f: &dyn Fn(&mut Service)| integrations.change_if(provider, generation, |s| f(s));
    match (ran.not_started, ran.code) {
        (Some(reason), _) => keep(&|s| s.last_error = Some(reason.clone())),
        (None, Some(0)) => match parse_check(ran.last_stdout.as_deref()) {
            Ok(account) => keep(&|s| {
                s.state = IntegrationState::Connected;
                s.account = Some(account.clone());
                s.checked_at = checked_at;
                s.last_error = None;
            }),
            Err(reason) => keep(&|s| {
                s.checked_at = checked_at;
                s.last_error = Some(reason.clone());
            }),
        },
        (None, Some(EXIT_REFUSED)) => {
            integrations.refused(provider, generation);
            keep(&|s| s.checked_at = checked_at)
        }
        (None, _) => {
            let reason = stopped(provider, &ran.status, ran.said.as_deref());
            keep(&|s| {
                s.checked_at = checked_at;
                s.last_error = Some(reason.clone());
            })
        }
    };
    crate::events::changed(app, crate::events::Topic::Integrations);
    integrations.view(provider)
}

/// Keep `credential` for `provider` and check it. Connecting is the admin's opt-in, so
/// a login that checks out switches the service on, unless `stay_off`. None when it
/// couldn't be sealed.
async fn connect(app: &AppState, provider: Provider, credential: &str, stay_off: bool) -> Option<Integration> {
    if !app.integrations.set_credential(provider, Some(credential)) {
        return None;
    }
    let generation = app.integrations.login(provider).0.generation;
    let checked = check(app, provider).await;
    if checked.state != IntegrationState::Connected || stay_off || checked.enabled {
        return Some(checked);
    }
    // Only this login: one disconnected or replaced meanwhile isn't switched on.
    if !app.integrations.change_if(provider, generation, |s| s.enabled = true) {
        return Some(app.integrations.view(provider));
    }
    tracing::info!(provider = slug(provider), "integration connected and switched on");
    crate::events::changed(app, crate::events::Topic::Integrations);
    crate::events::changed(app, crate::events::Topic::Session);
    Some(app.integrations.view(provider))
}

/// Forget `provider`'s login and switch it off: nothing is used without a login an
/// admin connected.
fn forget(app: &AppState, provider: Provider) {
    let _ = app.integrations.set_credential(provider, None);
    app.integrations.change(provider, |s| s.enabled = false);
}

// ---- Fetching ----------------------------------------------------------------------

/// How one service's fetch went.
#[derive(Debug)]
enum Fetched {
    Got(Ending),
    /// Not on this service, or nothing to look it up by: the next is tried quietly.
    NotHere,
    /// The login was refused.
    Refused,
    /// Not usable any more by its turn (disconnected, switched off or refused meanwhile):
    /// never run, nothing said, its slot given back.
    Skipped,
    Failed(String),
}

/// Tell admins `provider`'s login stopped working.
fn tell_admins_refused(app: &AppState, provider: Provider) {
    for admin in app.accounts.admins() {
        app.notifications.notify(
            &admin,
            NotificationKind::ServerProblem,
            format!("{} login expired.", provider.name()),
            Some("Reconnect it in Settings → Integrations.".to_owned()),
            "/settings/integrations",
        );
    }
    crate::events::changed(app, crate::events::Topic::Notifications);
}

/// Empty `folder` of whatever a run before left, so only one service's files are reviewed.
async fn clear(folder: &Path) -> Result<(), String> {
    let _ = tokio::fs::remove_dir_all(folder).await;
    tokio::fs::create_dir_all(folder).await.map_err(|e| format!("Couldn't make a folder to download into: {e}"))
}

/// Fetch with one service, waiting for its turn. Its login and settings are read
/// again once the turn comes, so a fetch queued behind a disconnect, a switch-off or a
/// refusal never runs. What went wrong (a miss or a refused login aside), or that it
/// worked, is kept on the integration while it's still the same login.
async fn fetch_one(
    app: &AppState,
    provider: Provider,
    meta: &Metadata,
    staging: &Path,
    slots: &mut Reserved,
) -> Fetched {
    let integrations = &app.integrations;
    let (service, credential) = integrations.login(provider);
    if credential.is_none() || !usable(&service) {
        slots.give_back(provider);
        return Fetched::Skipped;
    }
    if needs_missing_link(&service.args.fetch, meta) {
        slots.give_back(provider);
        return Fetched::NotHere;
    }
    let _turn = integrations.turn.acquire().await;
    let (service, credential) = integrations.login(provider);
    let Some(credential) = credential.filter(|_| usable(&service)) else {
        slots.give_back(provider);
        return Fetched::Skipped;
    };
    let generation = service.generation;
    let fetched = fetch_with(app, provider, &service, &credential, meta, staging, slots).await;
    let kept = match &fetched {
        Fetched::Got(_) => integrations.change_if(provider, generation, |s| s.last_error = None),
        Fetched::Failed(reason) => {
            integrations.change_if(provider, generation, |s| s.last_error = Some(reason.clone()))
        }
        Fetched::Refused => {
            if integrations.refused(provider, generation) {
                tell_admins_refused(app, provider);
            }
            true
        }
        Fetched::NotHere | Fetched::Skipped => false,
    };
    if kept {
        crate::events::changed(app, crate::events::Topic::Integrations);
    }
    fetched
}

/// Run `service`'s fetch with `credential`, holding the turn.
async fn fetch_with(
    app: &AppState,
    provider: Provider,
    service: &Service,
    credential: &str,
    meta: &Metadata,
    staging: &Path,
    slots: &mut Reserved,
) -> Fetched {
    let integrations = &app.integrations;
    if let Err(reason) = clear(staging).await {
        slots.give_back(provider);
        return Fetched::Failed(reason);
    }
    slots.spend(provider);
    let output = staging.display().to_string();
    let args = arguments(&service.args.fetch, provider, meta, &output);
    let ran = run(&service.program, &args, provider, Some(credential), Some(staging), FETCH_TIMEOUT, &|_| {}).await;
    tracing::info!(
        provider = slug(provider),
        program = %service.program,
        args = ?crate::external::loggable_args(&args),
        status = %ran.status,
        staging = %staging.display(),
        "integration fetch finished"
    );
    crate::events::changed(app, crate::events::Topic::Integrations);
    if let Some(fresh) = &ran.credential {
        integrations.refresh_credential(provider, service.generation, fresh);
    }
    if let Some(reason) = ran.not_started {
        // It never ran (not installed, say): today's slot isn't used.
        integrations.give_back(provider, slots.day);
        return Fetched::Failed(reason);
    }
    match ran.code {
        Some(0) if crate::external::has_files(staging) => {
            Fetched::Got(Ending { exit: Some(ran.status), said: ran.said, track: meta.is_track() })
        }
        Some(0 | EXIT_NOT_HERE) => Fetched::NotHere,
        Some(EXIT_REFUSED) => Fetched::Refused,
        _ if ran.status == "timed out" => {
            Fetched::Failed(format!("{} took longer than an hour; gave up.", provider.name()))
        }
        _ => Fetched::Failed(stopped(provider, &ran.status, ran.said.as_deref())),
    }
}

/// "Deezer", "Deezer or Qobuz", "Deezer, Qobuz or Tidal".
fn either(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Try `providers` one at a time, stopping at the first that leaves files.
///
/// # Errors
/// What happened with each, in a line, when none did.
async fn fetch_in_order(
    app: &AppState,
    hunt: &str,
    mut slots: Reserved,
    meta: &Metadata,
    staging: &Path,
) -> Result<Option<Ending>, String> {
    let mut missed = Vec::new();
    let mut notes = Vec::new();
    let providers = slots.providers().to_vec();
    // A service that ran (or failed to start) has had the hunt. One skipped or refused
    // stays in its `integrations_waiting` and gets it once it's usable again; until then
    // it isn't in the source order, so nothing hands the hunt to it over and over.
    let had_it = |provider: Provider| {
        app.hunts.update(hunt, |h| h.integrations_waiting.retain(|p| *p != provider));
    };
    for provider in providers {
        match fetch_one(app, provider, meta, staging, &mut slots).await {
            // The rest never run: dropping `slots` gives theirs back.
            Fetched::Got(ending) => {
                had_it(provider);
                return Ok(Some(ending));
            }
            Fetched::NotHere => {
                had_it(provider);
                missed.push(provider.name());
            }
            Fetched::Skipped => {}
            Fetched::Refused => notes.push(format!("{} login expired.", provider.name())),
            Fetched::Failed(reason) => {
                had_it(provider);
                notes.push(reason);
            }
        }
        tracing::info!(provider = slug(provider), "integration didn't get it; trying the next");
    }
    let _ = clear(staging).await;
    if !missed.is_empty() {
        notes.insert(0, format!("Not on {}.", either(&missed)));
    }
    if notes.is_empty() {
        notes.push(
            "No integration could fetch it by its turn: each was disconnected, switched off or needs reconnecting."
                .to_owned(),
        );
    }
    Err(notes.join(" "))
}

/// The integrations hunt `hunt` may go to now, in order, room today aside: switched on
/// and connected, and not had it yet (a hunt first handed over goes to them all; after
/// that only to those still in its `integrations_waiting`).
#[must_use]
pub fn for_hunt(app: &AppState, hunt: &Hunt) -> Vec<Provider> {
    app.integrations
        .in_order()
        .into_iter()
        .filter(|p| !hunt.integrations_tried || hunt.integrations_waiting.contains(p))
        .collect()
}

/// Start a job that fetches `hunt`'s album with the services `slots` holds, in order,
/// then waits in review. The caller has claimed the hunt.
pub(crate) fn start(app: &AppState, hunt: &Hunt, slots: Reserved, meta: Metadata) -> DownloadJob {
    let names: Vec<&str> = slots.providers().iter().map(|p| p.name()).collect();
    let name = either(&names);
    let (job, cancelled) = crate::downloads::begin_fetch(
        app,
        &name,
        &hunt.album,
        Some(&hunt.artist),
        &hunt.requested_by,
        Some(hunt.id.clone()),
    );
    tracing::info!(id = %job.id, hunt = %hunt.id, services = %name, "handing a hunt to the integrations");
    let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
    let (app, id, hunt) = (app.clone(), job.id.clone(), hunt.id.clone());
    tokio::spawn(async move {
        // Stopped before a service's turn came, it gives that slot back.
        let work = async { fetch_in_order(&app, &hunt, slots, &meta, &staging).await };
        crate::downloads::run_fetch(&app, &id, cancelled, work).await;
    });
    job
}

/// Whether hunt `hunt` should go to the integrations by itself now: it found nothing
/// usable, hasn't been handed to them yet (or some haven't really had it), and nobody is
/// left to pick a copy.
#[must_use]
pub fn wanted(hunt: &Hunt, open_mode: bool, pickable: bool) -> bool {
    !open_mode
        && (!hunt.integrations_tried || !hunt.integrations_waiting.is_empty())
        && !hunt.only_missing
        && hunt.download_id.is_none()
        && match hunt.status {
            HuntStatus::Watching => true,
            HuntStatus::NeedsPick => !pickable,
            _ => false,
        }
}

/// The integrations as `user` sees them on `/session`: in use, for people who may fetch.
#[must_use]
pub fn shown_to(app: &AppState, user: &CurrentUser) -> Vec<IntegrationDownloader> {
    if !user.permissions.settings || app.accounts.mode() == delune_core::api::AuthMode::Open {
        return Vec::new();
    }
    app.integrations
        .in_order()
        .into_iter()
        .map(|provider| IntegrationDownloader { provider, name: provider.name().to_owned() })
        .collect()
}

// ---- Signing in ----------------------------------------------------------------------

fn login_state(state: LoginState, error: Option<String>) -> IntegrationLogin {
    IntegrationLogin { state, open: None, code: None, error }
}

/// The link and code from a sign-in's line, when it is one.
fn login_prompt(line: &str) -> Option<(String, String)> {
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(line.trim()).ok()?;
    let open = object.get("open")?.as_str()?;
    let code = object.get("code")?.as_str()?;
    let page = url::Url::parse(open).ok().filter(|u| u.scheme() == "https" && u.host_str().is_some())?;
    let code_ok = !code.is_empty() && code.len() <= 32 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    code_ok.then(|| (page.to_string(), code.to_owned()))
}

/// Start `provider`'s sign-in in the background, unless one is waiting already.
fn start_login(app: &AppState, provider: Provider) {
    let integrations = &app.integrations;
    {
        let mut logins = lock(&integrations.logins);
        if logins.get(&provider).is_some_and(|l| l.state == LoginState::Waiting) {
            return;
        }
        logins.insert(provider, login_state(LoginState::Waiting, None));
    }
    let service = lock(&integrations.saved).service(provider);
    let app = app.clone();
    tokio::spawn(async move {
        let args = arguments(&service.args.login, provider, &Metadata::default(), "");
        let logins = &app.integrations.logins;
        let each = |line: &str| {
            if let Some((open, code)) = login_prompt(line) {
                let mut logins = lock(logins);
                if let Some(login) = logins.get_mut(&provider) {
                    login.open = Some(open);
                    login.code = Some(code);
                }
            }
        };
        let ran = run(&service.program, &args, provider, None, None, LOGIN_TIMEOUT, &each).await;
        tracing::info!(provider = slug(provider), status = %ran.status, "integration sign-in finished");
        let failed = |reason: String| {
            let mut logins = lock(logins);
            let login = logins.entry(provider).or_insert_with(|| login_state(LoginState::Failed, None));
            login.state = LoginState::Failed;
            login.error = Some(reason);
        };
        match (ran.not_started, ran.code, ran.credential) {
            (Some(reason), _, _) => failed(reason),
            (None, Some(0), Some(credential)) => {
                if let Some(checked) = connect(&app, provider, &credential, false).await {
                    let mut logins = lock(logins);
                    let login = logins.entry(provider).or_insert_with(|| login_state(LoginState::Done, None));
                    if checked.state == IntegrationState::Connected {
                        login.state = LoginState::Done;
                    } else {
                        login.state = LoginState::Failed;
                        login.error = checked.last_error;
                    }
                } else {
                    failed("Couldn't keep the login safely.".to_owned());
                }
            }
            (None, Some(0), None) => failed("The sign-in ended without a login.".to_owned()),
            (None, Some(EXIT_REFUSED), _) => failed(format!("{} refused the sign-in.", provider.name())),
            (None, _, _) if ran.status == "timed out" => {
                failed("The sign-in wasn't finished in 10 minutes.".to_owned());
            }
            (None, _, _) => failed(stopped(provider, &ran.status, ran.said.as_deref())),
        }
        crate::events::changed(&app, crate::events::Topic::Integrations);
    });
}

// ---- Routes ----------------------------------------------------------------------------

/// Whether `update` brings a new login (an empty one forgets it).
fn credential_given(update: &IntegrationUpdate) -> bool {
    update.credential.as_deref().is_some_and(|c| !c.trim().is_empty())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

fn refuse_unless_admin(user: &CurrentUser) -> Option<Response> {
    user.refuse_unless(|p| p.settings, "change integrations")
}

/// Running programs needs sign-in: in open mode anyone who can reach delune is an admin.
fn refuse_in_open_mode(app: &AppState) -> Option<Response> {
    (app.accounts.mode() == delune_core::api::AuthMode::Open).then(|| {
        error(
            StatusCode::FORBIDDEN,
            "needs-sign-in",
            "Integrations run a program on this server, so they need sign-in: connect Navidrome first.",
        )
    })
}

/// The path's service, when it's one with an integration.
fn integration_of(provider: Provider) -> Result<Provider, Response> {
    if PROVIDERS.contains(&provider) {
        Ok(provider)
    } else {
        Err(error(StatusCode::NOT_FOUND, "not-an-integration", "delune has no integration for that service."))
    }
}

/// A service named in a path: unknown names are as missing as known ones without one.
#[derive(Debug, Clone, Copy)]
pub struct ServicePath(Provider);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ServicePath {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &S) -> Result<Self, Self::Rejection> {
        let params: HashMap<String, String> = UrlPath::from_request_parts(parts, state)
            .await
            .map(|UrlPath(params)| params)
            .map_err(|_| integration_of(Provider::Soulseek).unwrap_err())?;
        let name = params.get("provider").map_or("", String::as_str);
        let provider = provider_from_slug(name).ok_or_else(|| integration_of(Provider::Soulseek).unwrap_err())?;
        integration_of(provider).map(Self)
    }
}

/// `GET /api/v1/integrations`
#[utoipa::path(
    get,
    operation_id = "integrations",
    path = "/api/v1/integrations",
    tag = "settings",
    responses(
        (status = 200, description = "Every integration, in the order hunts try them", body = Vec<Integration>),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    Json(app.integrations.list()).into_response()
}

fn tidy_args(list: &[String]) -> Result<Vec<String>, Response> {
    let list: Vec<String> = list.iter().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect();
    if list.len() > MAX_ARGS || list.iter().any(|a| a.len() > MAX_PROGRAM || a.chars().any(char::is_control)) {
        return Err(error(StatusCode::BAD_REQUEST, "bad-args", "Keep the arguments short, one per line."));
    }
    Ok(list)
}

/// `PUT /api/v1/integrations/{provider}`: change settings; a new login is sealed and
/// checked straight away.
#[utoipa::path(
    put,
    operation_id = "integrations_update",
    path = "/api/v1/integrations/{provider}",
    tag = "settings",
    params(("provider" = Provider, Path, description = "deezer, qobuz, tidal or youtube-music")),
    request_body = IntegrationUpdate,
    responses(
        (status = 200, description = "Saved, and checked when a login came", body = Integration),
        (status = 400, description = "Bad settings", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 404, description = "No such integration", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    ServicePath(provider): ServicePath,
    Json(update): Json<IntegrationUpdate>,
) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    let runs = update.enabled == Some(true) || update.credential.as_deref().is_some_and(|c| !c.trim().is_empty());
    if runs && let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    let current = lock(&app.integrations.saved).service(provider);
    let program = update.program.as_deref().map_or(current.program.clone(), |p| p.trim().to_owned());
    if program.len() > MAX_PROGRAM || program.chars().any(char::is_control) {
        return error(StatusCode::BAD_REQUEST, "bad-program", "That doesn't look like a program's path.");
    }
    let per_day = update.per_day.unwrap_or(current.per_day);
    if per_day > MAX_INTEGRATION_PER_DAY {
        return error(
            StatusCode::BAD_REQUEST,
            "bad-limit",
            &format!("At most {MAX_INTEGRATION_PER_DAY} fetches a day."),
        );
    }
    let args = match &update.args {
        None => current.args.clone(),
        Some(args) => {
            let (check, fetch, login) = match (tidy_args(&args.check), tidy_args(&args.fetch), tidy_args(&args.login)) {
                (Ok(c), Ok(f), Ok(l)) => (c, f, l),
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return e,
            };
            IntegrationArgs { check, fetch, login }
        }
    };
    let enabled = update.enabled.unwrap_or(current.enabled);
    let connecting = credential_given(&update);
    if update.enabled == Some(true) && !connecting && current.credential.is_none() {
        return error(
            StatusCode::CONFLICT,
            "not-connected",
            "Connect it first: it switches on once its login checks out.",
        );
    }
    if enabled && program.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no-program", "Name the downloader program delune should run.");
    }
    if enabled && !args.fetch.iter().any(|a| a.contains("{output}")) {
        return error(StatusCode::BAD_REQUEST, "no-output", "One fetch argument has to contain {output}.");
    }
    if enabled && args.check.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no-check", "Give the arguments for checking the login.");
    }
    let credential = match update.credential.as_deref().map(str::trim) {
        None => None,
        Some(c) if c.len() > MAX_CREDENTIAL => {
            return error(StatusCode::BAD_REQUEST, "bad-credential", "That's longer than any login delune takes.");
        }
        Some(c)
            if c.contains('\0')
                || (credential_kind(provider) != CredentialKind::Lines && c.chars().any(char::is_control)) =>
        {
            return error(StatusCode::BAD_REQUEST, "bad-credential", "Paste it on one line, with nothing else.");
        }
        Some(c) => Some(c.to_owned()),
    };
    // A new login switches it on once it checks out ([`connect`]), not before.
    let enabled_now = if connecting && update.enabled == Some(true) { current.enabled } else { enabled };
    app.integrations.change(provider, |s| {
        s.enabled = enabled_now;
        s.program = program;
        s.args = args;
        s.per_day = per_day;
    });
    // Never the login itself: only that it changed.
    tracing::info!(
        by = %user.username,
        provider = slug(provider),
        enabled,
        credential_changed = credential.is_some(),
        "integration changed"
    );
    let shown = match credential {
        Some(c) if c.is_empty() => {
            forget(&app, provider);
            app.integrations.view(provider)
        }
        Some(c) => match connect(&app, provider, &c, update.enabled == Some(false)).await {
            Some(shown) => shown,
            None => return error(StatusCode::INTERNAL_SERVER_ERROR, "not-saved", "Couldn't keep the login safely."),
        },
        None => app.integrations.view(provider),
    };
    crate::events::changed(&app, crate::events::Topic::Integrations);
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(shown).into_response()
}

/// `DELETE /api/v1/integrations/{provider}/credential`: forget the login.
#[utoipa::path(
    delete,
    operation_id = "integrations_disconnect",
    path = "/api/v1/integrations/{provider}/credential",
    tag = "settings",
    params(("provider" = Provider, Path, description = "deezer, qobuz, tidal or youtube-music")),
    responses(
        (status = 200, description = "Forgotten", body = Integration),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 404, description = "No such integration", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn disconnect(
    State(app): State<AppState>,
    user: CurrentUser,
    ServicePath(provider): ServicePath,
) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    forget(&app, provider);
    tracing::info!(by = %user.username, provider = slug(provider), "integration disconnected and switched off");
    crate::events::changed(&app, crate::events::Topic::Integrations);
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(app.integrations.view(provider)).into_response()
}

/// `POST /api/v1/integrations/{provider}/check`: ask the downloader whether the login works.
#[utoipa::path(
    post,
    operation_id = "integrations_check",
    path = "/api/v1/integrations/{provider}/check",
    tag = "settings",
    params(("provider" = Provider, Path, description = "deezer, qobuz, tidal or youtube-music")),
    responses(
        (status = 200, description = "Checked; `state` and `last_error` say how it went", body = Integration),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 404, description = "No such integration", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn check_route(
    State(app): State<AppState>,
    user: CurrentUser,
    ServicePath(provider): ServicePath,
) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    if let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    let checked = check(&app, provider).await;
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(checked).into_response()
}

/// `POST /api/v1/integrations/{provider}/login`: start "Sign in with …", answering once
/// the link and code are known.
#[utoipa::path(
    post,
    operation_id = "integrations_login",
    path = "/api/v1/integrations/{provider}/login",
    tag = "settings",
    params(("provider" = Provider, Path, description = "tidal")),
    responses(
        (status = 200, description = "Started: open the link and enter the code", body = IntegrationLogin),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 404, description = "No such integration", body = ApiError),
        (status = 409, description = "This service has no sign-in", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn login(State(app): State<AppState>, user: CurrentUser, ServicePath(provider): ServicePath) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    if let Some(refused) = refuse_in_open_mode(&app) {
        return refused;
    }
    if lock(&app.integrations.saved).service(provider).args.login.is_empty() {
        return error(
            StatusCode::CONFLICT,
            "no-sign-in",
            &format!("{} has no sign-in; paste the login instead.", provider.name()),
        );
    }
    tracing::info!(by = %user.username, provider = slug(provider), "integration sign-in started");
    start_login(&app, provider);
    let waited = tokio::time::Instant::now();
    loop {
        let login = login_status(&app, provider);
        if login.state != LoginState::Waiting || login.code.is_some() || waited.elapsed() > LOGIN_FIRST_LINE {
            return Json(login).into_response();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn login_status(app: &AppState, provider: Provider) -> IntegrationLogin {
    lock(&app.integrations.logins).get(&provider).cloned().unwrap_or_else(|| login_state(LoginState::Idle, None))
}

/// `GET /api/v1/integrations/{provider}/login`: where the sign-in stands.
#[utoipa::path(
    get,
    operation_id = "integrations_login_status",
    path = "/api/v1/integrations/{provider}/login",
    tag = "settings",
    params(("provider" = Provider, Path, description = "tidal")),
    responses(
        (status = 200, description = "OK", body = IntegrationLogin),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 404, description = "No such integration", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn login_poll(
    State(app): State<AppState>,
    user: CurrentUser,
    ServicePath(provider): ServicePath,
) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    Json(login_status(&app, provider)).into_response()
}

/// `PUT /api/v1/integrations/order`: the order hunts try them in, after Soulseek.
#[utoipa::path(
    put,
    operation_id = "integrations_order",
    path = "/api/v1/integrations/order",
    tag = "settings",
    request_body = IntegrationOrder,
    responses(
        (status = 200, description = "Saved", body = Vec<Integration>),
        (status = 400, description = "Not the integrations", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
        (status = 401, description = "Signed out", body = ApiError),
    ),
)]
pub async fn order(State(app): State<AppState>, user: CurrentUser, Json(order): Json<IntegrationOrder>) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    let mut seen = Vec::new();
    for provider in order.order {
        if !PROVIDERS.contains(&provider) || seen.contains(&provider) {
            return error(
                StatusCode::BAD_REQUEST,
                "bad-order",
                "List only the integrations, each once. Soulseek always comes first.",
            );
        }
        seen.push(provider);
    }
    app.integrations.set_order(seen);
    tracing::info!(by = %user.username, "integration order changed");
    crate::events::changed(&app, crate::events::Topic::Integrations);
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(app.integrations.list()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_line_is_read_strictly() {
        let full = parse_check(Some(r#"{"account":"fake-user","plan":"Premium","lossless":true}"#)).unwrap();
        assert_eq!(
            full,
            IntegrationAccount { account: "fake-user".into(), plan: Some("Premium".into()), lossless: Some(true) }
        );
        let lossy = parse_check(Some(r#"{"account":"fake-user","lossless":false}"#)).unwrap();
        assert_eq!((lossy.plan, lossy.lossless), (None, Some(false)));
        for bad in
            [None, Some(""), Some("Logged in"), Some("{"), Some(r#"{"plan":"Premium"}"#), Some(r#"{"account":""}"#)]
        {
            assert_eq!(parse_check(bad).unwrap_err(), "The downloader didn't say which account it found.", "{bad:?}");
        }
        assert!(parse_check(Some(r#"{"account":"a","lossless":"yes"}"#)).is_err());
        assert!(parse_check(Some(r#"{"account":"a","plan":3}"#)).is_err());
        let odd = parse_check(Some(&format!(r#"{{"account":"a\u0007b{}"}}"#, "x".repeat(200)))).unwrap();
        assert!(odd.account.starts_with("ab") && odd.account.chars().count() == 80);
    }

    #[test]
    fn only_an_exact_credential_line_is_a_refreshed_login() {
        assert_eq!(credential_line(r#"{"credential":"abc"}"#).as_deref(), Some("abc"));
        assert_eq!(credential_line(r#"  {"credential": "abc"}  "#).as_deref(), Some("abc"));
        for not in
            [r#"{"credential":"abc","x":1}"#, r#"{"credential":3}"#, r#"{"credential":""}"#, "credential abc", ""]
        {
            assert_eq!(credential_line(not), None, "{not}");
        }
        // Never kept or shown, whatever shape it has.
        let mut seen = Seen::default();
        assert_eq!(seen.take(r#"{"credential":"abc"}"#, true), None);
        assert_eq!(seen.take(r#"{"credential":"abc","x":1}"#, true), None);
        assert_eq!(seen.take("done", true).as_deref(), Some("done"));
        assert_eq!(seen.credential.as_deref(), Some("abc"));
        assert!(seen.tail.iter().all(|l| !l.contains("abc")));
    }

    #[test]
    fn a_line_holding_a_known_login_is_never_kept() {
        let mut seen = Seen::with_secret(Some("fake-arl-0123"));
        assert_eq!(seen.take("token=fake-arl-0123 rejected", false), None);
        assert_eq!(seen.take("fetching 3 tracks", true).as_deref(), Some("fetching 3 tracks"));
        // One it refreshed to is known from then on too.
        assert_eq!(seen.take(r#"{"credential":"fake-renewed-456"}"#, true), None);
        assert_eq!(seen.take("using fake-renewed-456", true), None);
        assert_eq!(seen.last_stdout.as_deref(), Some("fetching 3 tracks"));
        // Every cookie of a cookies.txt export, but not its comments or short words.
        let cookies = "# Netscape HTTP Cookie File\n.music.example.com\tTRUE\t/\tTRUE\t0\tSID\tfake-sid-value\n";
        let mut seen = Seen::with_secret(Some(cookies));
        assert_eq!(seen.take("sent fake-sid-value", false), None);
        assert_eq!(seen.take("# Netscape HTTP Cookie File", false).as_deref(), Some("# Netscape HTTP Cookie File"));
        assert_eq!(seen.take("TRUE", false).as_deref(), Some("TRUE"));
    }

    #[test]
    fn the_parts_of_a_login_are_secrets_too() {
        // Qobuz's id:token: a line holding only the token is dropped.
        let mut seen = Seen::with_secret(Some("12345:fake-qobuz-token-abcdef"));
        assert_eq!(seen.take("auth fake-qobuz-token-abcdef refused", false), None);
        assert_eq!(seen.take("user 12345 found", false).as_deref(), Some("user 12345 found"), "a short id isn't");
        // A login that's JSON: its tokens on their own.
        let tidal = r#"{"access_token":"fake-access-0123456","refresh_token":"fake-refresh-0123456","user_id":7}"#;
        let mut seen = Seen::with_secret(Some(tidal));
        assert_eq!(seen.take("bearer fake-access-0123456 expired", false), None);
        assert_eq!(seen.take("renewing with fake-refresh-0123456", false), None);
        assert_eq!(seen.take("user 7", false).as_deref(), Some("user 7"));
    }

    #[test]
    fn the_daily_limit_counts_per_service() {
        let integrations = Integrations::default();
        integrations.change(Provider::Deezer, |s| s.per_day = 2);
        assert!(integrations.take_on(Provider::Deezer, 100));
        assert!(integrations.take_on(Provider::Deezer, 100));
        assert!(!integrations.take_on(Provider::Deezer, 100), "the third today is refused");
        assert!(integrations.take_on(Provider::Qobuz, 100), "another service has its own");
        assert!(integrations.take_on(Provider::Deezer, 101), "a new day starts again");
        integrations.change(Provider::Deezer, |s| s.per_day = 0);
        assert!(!integrations.take_on(Provider::Deezer, 102));
    }

    #[test]
    fn logins_are_sealed_per_service_and_never_shown() {
        let integrations = Integrations::default();
        assert!(integrations.set_credential(Provider::Deezer, Some("fake-arl-xyz")));
        let saved = lock(&integrations.saved).clone();
        let sealed = saved.service(Provider::Deezer).credential.unwrap();
        assert!(!sealed.contains("fake-arl"));
        // A login sealed for one service doesn't open as another's.
        assert_eq!(integrations.unseal(Provider::Qobuz, &sealed), None);
        assert_eq!(integrations.credential(Provider::Deezer).as_deref(), Some("fake-arl-xyz"));
        let shown = serde_json::to_string(&integrations.list()).unwrap();
        assert!(!shown.contains("fake-arl") && shown.contains(r#""credential_set":true"#), "{shown}");
        let update = IntegrationUpdate { credential: Some("fake-arl-xyz".into()), ..IntegrationUpdate::default() };
        assert!(!format!("{update:?}").contains("fake-arl"));
    }

    #[test]
    fn nothing_is_used_until_switched_on_and_connected() {
        let integrations = Integrations::default();
        assert_eq!(integrations.policy().search_order(), [Provider::Soulseek], "off by default");
        assert!(integrations.set_credential(Provider::Qobuz, Some("1:t")));
        integrations.change(Provider::Qobuz, |s| s.enabled = true);
        assert!(integrations.in_order().is_empty(), "not checked yet");
        integrations.change(Provider::Qobuz, |s| s.state = IntegrationState::Connected);
        assert!(integrations.set_credential(Provider::Deezer, Some("arl")));
        integrations.change(Provider::Deezer, |s| s.state = IntegrationState::Connected);
        assert_eq!(integrations.in_order(), [Provider::Qobuz], "Deezer isn't switched on");
        integrations.change(Provider::Deezer, |s| s.enabled = true);
        integrations.set_order(vec![Provider::Qobuz]);
        assert_eq!(integrations.policy().search_order(), [Provider::Soulseek, Provider::Qobuz, Provider::Deezer]);
        let positions: Vec<usize> = integrations.list().iter().map(|i| i.position).collect();
        assert_eq!(positions, [1, 2, 3, 4]);
    }

    #[test]
    fn arguments_never_carry_the_login_and_fill_the_provider() {
        let meta = Metadata {
            artist: Some("Fake Artist".into()),
            album: Some("Fake Album".into()),
            deezer_id: Some(7),
            upc: Some("000000000001".into()),
            track_count: Some(9),
            ..Metadata::default()
        };
        let deezer = arguments(&default_args(Provider::Deezer).fetch, Provider::Deezer, &meta, "/s/j");
        assert_eq!(deezer, ["fetch", "deezer", "--url", "https://www.deezer.com/album/7", "--out", "/s/j"]);
        let yt = arguments(&default_args(Provider::YoutubeMusic).fetch, Provider::YoutubeMusic, &meta, "/s/j");
        assert_eq!(
            yt,
            [
                "fetch",
                "youtube-music",
                "--artist",
                "Fake Artist",
                "--album",
                "Fake Album",
                "--upc",
                "000000000001",
                "--tracks",
                "9",
                "--out",
                "/s/j"
            ]
        );
        assert_eq!(arguments(&default_args(Provider::Tidal).login, Provider::Tidal, &meta, ""), ["login", "tidal"]);
        assert!(default_args(Provider::Deezer).login.is_empty());
        // Deezer's fetch needs Deezer's link.
        assert!(needs_missing_link(&default_args(Provider::Deezer).fetch, &Metadata::default()));
        assert!(!needs_missing_link(&default_args(Provider::Qobuz).fetch, &Metadata::default()));
    }

    #[test]
    fn a_sign_in_prompt_needs_an_https_link_and_a_plain_code() {
        assert_eq!(
            login_prompt(r#"{"open":"https://link.example.com/x","code":"AB-12"}"#),
            Some(("https://link.example.com/x".into(), "AB-12".into()))
        );
        assert_eq!(login_prompt(r#"{"open":"http://link.example.com/x","code":"AB"}"#), None);
        assert_eq!(login_prompt(r#"{"open":"https://link.example.com/x","code":"<script>"}"#), None);
        assert_eq!(either(&["Deezer", "Qobuz", "Tidal"]), "Deezer, Qobuz or Tidal");
    }

    /// As with the outside downloader (#225): the reason is the latest line that says
    /// why, never a timing or progress line, with anything secret hidden.
    #[tokio::test]
    async fn a_failed_run_names_the_line_that_says_why() {
        let script = "echo 'error: track not available token=fake-secret-value'; echo 'Downloading 3/12'; \
                      echo 'Elapsed time for this download loop: 5s' >&2; exit 1";
        let args = ["-c".to_owned(), script.to_owned()];
        let ran = run("sh", &args, Provider::Deezer, None, None, Duration::from_secs(10), &|_| {}).await;
        assert_eq!(ran.said.as_deref(), Some("error: track not available token=<hidden>"));
        let reason = stopped(Provider::Deezer, &ran.status, ran.said.as_deref());
        assert_eq!(reason, "Deezer stopped (exit 1). Last line: error: track not available token=<hidden>");
        assert_eq!(
            crate::external::missed_line("Deezer", Some(&reason), None),
            "Deezer: error: track not available token=<hidden>"
        );

        let quiet = ["-c".to_owned(), "echo 'Elapsed time: 5s'; exit 1".to_owned()];
        let ran = run("sh", &quiet, Provider::Deezer, None, None, Duration::from_secs(10), &|_| {}).await;
        assert_eq!(ran.said, None);
        assert_eq!(stopped(Provider::Deezer, &ran.status, None), "Deezer stopped (exit 1).");
    }

    #[test]
    fn a_path_names_an_integration_only_by_its_exact_slug() {
        for provider in PROVIDERS {
            assert_eq!(provider_from_slug(slug(provider)), Some(provider));
        }
        for not in ["soulseek", "spotify", "", "Deezer", "youtube_music", " deezer"] {
            assert_eq!(provider_from_slug(not), None, "{not:?}");
        }
    }
}
