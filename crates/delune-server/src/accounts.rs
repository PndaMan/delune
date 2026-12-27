//! Accounts: signing in with Navidrome, sessions, and what each person may do.
//!
//! delune keeps no passwords. Signing in asks Navidrome whether the username and
//! password work (`getUser`, which also says whether the person is a Navidrome
//! admin), then delune issues its own session token. The browser gets it as an
//! `HttpOnly` cookie; the TUI asks for it in the response and sends it as a bearer
//! token. Only a SHA-256 hash of each token is stored, in `<data dir>/accounts.json`.
//!
//! Admins come from Navidrome and can do everything. Everyone else gets the server's
//! member defaults ([`Permissions::MEMBER`] unless changed) the first time delune hears
//! of them: when they sign in, or when People lists Navidrome's accounts. Someone who
//! holds `people` can then change what they may do and their quota, within the rules in
//! `may_edit` and `may_grant`. Only Navidrome admins can invite people, remove them
//! or change who is an admin; those go to Navidrome's own API (see ADR 0007).
//!
//! Without Navidrome configured there is nobody to ask, so delune runs in open mode:
//! whoever can reach it is treated as the admin, and the server says so at startup.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{FromRequestParts, Path as UrlPath, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, Appearance, AuthMode, Invite, LoginRequest, Me, MemberDefaults, MemberDefaultsUpdate,
    NavidromeAdminUpdate, NewPassword, PasswordReset, People, Permissions, Person, Preferences, PreferencesUpdate,
    Quota, QuotaUpdate, Role, RoleUpdate, SessionInfo, SourceChoice,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::store::Database;

pub const COOKIE: &str = "delune_session";
/// Sessions end after this long without being used.
const SESSION_IDLE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Failed sign-ins allowed per username before a pause.
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);
/// How long a code for pairing a phone works (once).
const PAIR_CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Wrong pairing codes tolerated per minute, from anyone, before pairing pauses.
const MAX_PAIR_FAILURES: u32 = 10;
/// Letters and digits that can't be mistaken for each other.
const PAIR_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// The name of the implicit admin in open mode.
pub const OPEN_MODE_USER: &str = "admin";

#[derive(Debug)]
pub struct Accounts {
    navidrome_url: Option<String>,
    store: Option<Arc<Database>>,
    avatars: Option<PathBuf>,
    state: Mutex<Stored>,
    failures: Mutex<HashMap<String, (u32, Instant)>>,
    /// Codes for pairing a phone, by hash: who made each and when it stops working.
    pair_codes: Mutex<HashMap<String, (String, Instant)>>,
    /// Wrong pairing codes in the current minute.
    pair_failures: Mutex<(u32, Option<Instant>)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    require_approval: bool,
    #[serde(default)]
    users: BTreeMap<String, UserRecord>,
    /// Keyed by the SHA-256 of the token.
    #[serde(default)]
    sessions: HashMap<String, Session>,
    /// Appearance and profile pictures, by username (open mode's admin included).
    #[serde(default)]
    profiles: BTreeMap<String, Profile>,
    /// What someone new gets.
    #[serde(default)]
    member_defaults: MemberDefaults,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Profile {
    #[serde(default)]
    appearance: Appearance,
    #[serde(default)]
    preferences: Preferences,
    /// Content type and version of their picture, when they've set one.
    #[serde(default)]
    avatar: Option<(String, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserRecord {
    username: String,
    admin: bool,
    permissions: Permissions,
    created_at: u64,
    /// 0 until they first sign in to delune.
    last_login: u64,
    #[serde(default)]
    quota: Quota,
    /// Their name in Navidrome.
    #[serde(default)]
    name: Option<String>,
}

impl UserRecord {
    /// Someone delune has just heard of, with the member defaults.
    fn new(username: &str, admin: bool, defaults: &MemberDefaults, now: u64) -> Self {
        Self {
            username: username.to_owned(),
            admin,
            permissions: defaults.permissions.normalised(),
            created_at: now,
            last_login: 0,
            quota: defaults.quota,
            name: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Session {
    username: String,
    created_at: u64,
    last_seen: u64,
    /// What signed in, from its user agent.
    #[serde(default)]
    device: Option<String>,
}

/// The person making a request.
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub username: String,
    pub admin: bool,
    pub permissions: Permissions,
    pub can_import: bool,
    /// Public id of the session this request came with (none in open mode).
    pub session: Option<String>,
}

impl CurrentUser {
    /// A 403 response unless `allowed` holds for this person's permissions.
    #[must_use]
    pub fn refuse_unless(&self, allowed: fn(&Permissions) -> bool, what: &str) -> Option<Response> {
        (!allowed(&self.permissions)).then(|| {
            error(StatusCode::FORBIDDEN, "not-allowed", &format!("You don't have permission to {what}. Ask an admin."))
        })
    }

    /// Whether this person may see or act on something `owner` started. Things with
    /// no owner (from before accounts) belong to the people who may approve.
    #[must_use]
    pub fn can_see(&self, owner: Option<&str>) -> bool {
        self.permissions.approve || owner == Some(self.username.as_str())
    }

    /// Whether this person may cancel or remove something `owner` started: their own,
    /// or anyone's with the delete permission.
    #[must_use]
    pub fn can_remove(&self, owner: Option<&str>) -> bool {
        self.permissions.delete || owner == Some(self.username.as_str())
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The id shown for a session: a prefix of its stored hash, so it can't be used to sign in.
fn public_id(key: &str) -> String {
    key.chars().take(16).collect()
}

/// "Firefox on Linux", from a user agent.
fn describe_device(user_agent: &str) -> String {
    if user_agent.starts_with("delune") || user_agent.starts_with("reqwest") {
        return "Terminal UI".into();
    }
    let browser =
        [("Edg/", "Edge"), ("OPR/", "Opera"), ("Firefox/", "Firefox"), ("Chrome/", "Chrome"), ("Safari/", "Safari")]
            .into_iter()
            .find(|(marker, _)| user_agent.contains(marker))
            .map(|(_, name)| name);
    let system = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Mac OS X", "macOS"),
        ("Windows", "Windows"),
        ("CrOS", "ChromeOS"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find(|(marker, _)| user_agent.contains(marker))
    .map(|(_, name)| name);
    match (browser, system) {
        (Some(browser), Some(system)) => format!("{browser} on {system}"),
        (Some(name), None) | (None, Some(name)) => name.to_owned(),
        (None, None) => "Another app".to_owned(),
    }
}

/// `k7qf 2mxp` and `K7QF-2MXP` are the same code.
fn normalise_pair_code(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

/// Limits used to be per week (`albums_per_week`). Each becomes a daily limit of a
/// seventh of it, rounded up; the member defaults' old "no limit" becomes
/// [`Quota::MEMBER`]'s 5 a day. People's own "no limit" stays: nobody is held back
/// who wasn't before.
fn limits_per_day(saved: &mut serde_json::Value) {
    fn per_day(quota: &mut serde_json::Value, unlimited: Option<u32>) {
        let Some(quota) = quota.as_object_mut() else { return };
        let week = quota.remove("albums_per_week");
        if quota.contains_key("albums_per_day") {
            return;
        }
        let Some(week) = week else { return };
        let day = week.as_u64().map(|w| w.div_ceil(7)).or_else(|| unlimited.map(u64::from));
        quota.insert("albums_per_day".into(), day.into());
    }
    if let Some(defaults) = saved.get_mut("member_defaults").and_then(|d| d.as_object_mut()) {
        let quota = defaults.entry("quota").or_insert_with(|| serde_json::json!({ "albums_per_week": null }));
        per_day(quota, Quota::MEMBER.albums_per_day);
    }
    if let Some(users) = saved.get_mut("users").and_then(|u| u.as_object_mut()) {
        for user in users.values_mut() {
            if let Some(quota) = user.get_mut("quota") {
                per_day(quota, None);
            }
        }
    }
}

fn new_token() -> String {
    let mut bytes = [0u8; 32];
    // The OS random source failing is unrecoverable; refusing to sign anyone in is right.
    getrandom::fill(&mut bytes).expect("the operating system's random number generator is unavailable");
    hex::encode(bytes)
}

impl Accounts {
    /// Load accounts from `db`; profile pictures live in `data_dir`. `navidrome_url`
    /// switches sign-in on.
    #[must_use]
    pub fn open(db: &Arc<Database>, data_dir: &Path, navidrome_url: Option<String>) -> Self {
        let state: Option<Stored> = db
            .load::<serde_json::Value>("accounts")
            .map(|mut saved| {
                limits_per_day(&mut saved);
                saved
            })
            .and_then(|saved| match serde_json::from_value(saved) {
                Ok(state) => Some(state),
                Err(error) => {
                    tracing::warn!(%error, "saved accounts no longer read; starting fresh");
                    None
                }
            });
        if navidrome_url.is_none() {
            tracing::warn!("no Navidrome configured: anyone who can reach delune can use it as an admin");
        }
        // Reading permissions brings records from before the split of `manage` up to
        // date; writing them back keeps them that way.
        let migrate = state.is_some();
        let state = state.unwrap_or_default();
        let accounts = Self {
            navidrome_url,
            store: Some(db.clone()),
            avatars: Some(data_dir.join("avatars")),
            state: Mutex::new(state),
            failures: Mutex::default(),
            pair_codes: Mutex::default(),
            pair_failures: Mutex::default(),
        };
        if migrate {
            accounts.save(&mut accounts.lock());
        }
        accounts
    }

    /// In-memory accounts for tests.
    #[must_use]
    pub fn in_memory(navidrome_url: Option<String>) -> Self {
        Self {
            navidrome_url,
            store: None,
            avatars: None,
            state: Mutex::default(),
            failures: Mutex::default(),
            pair_codes: Mutex::default(),
            pair_failures: Mutex::default(),
        }
    }

    #[must_use]
    pub const fn mode(&self) -> AuthMode {
        if self.navidrome_url.is_some() { AuthMode::Navidrome } else { AuthMode::Open }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Stored> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, state: &mut Stored) {
        let Some(db) = &self.store else { return };
        let cutoff = now().saturating_sub(SESSION_IDLE.as_secs());
        state.sessions.retain(|_, s| s.last_seen >= cutoff);
        db.save("accounts", &*state);
    }

    fn current(record: &UserRecord, require_approval: bool) -> CurrentUser {
        let permissions = if record.admin { Permissions::ALL } else { record.permissions.normalised() };
        CurrentUser {
            username: record.username.clone(),
            admin: record.admin,
            permissions,
            can_import: permissions.approve || !require_approval || permissions.skip_approval,
            session: None,
        }
    }

    /// The signed-in person for a token, refreshing the session's idle timer.
    pub fn authenticate(&self, token: Option<&str>) -> Option<CurrentUser> {
        if self.mode() == AuthMode::Open {
            let require_approval = self.lock().require_approval;
            let admin = UserRecord {
                username: OPEN_MODE_USER.into(),
                admin: true,
                permissions: Permissions::ALL,
                created_at: 0,
                last_login: 0,
                quota: Quota::default(),
                name: None,
            };
            return Some(Self::current(&admin, require_approval));
        }
        let key = hash(token?);
        let mut state = self.lock();
        let now = now();
        let session = state.sessions.get_mut(&key)?;
        if now.saturating_sub(session.last_seen) > SESSION_IDLE.as_secs() {
            state.sessions.remove(&key);
            return None;
        }
        // Save the idle timer at most daily; it only needs to be roughly right.
        let save_timer = now.saturating_sub(session.last_seen) > 24 * 60 * 60;
        session.last_seen = now;
        let username = session.username.clone();
        let record = state.users.get(&username)?.clone();
        let mut user = Self::current(&record, state.require_approval);
        user.session = Some(public_id(&key));
        if save_timer {
            self.save(&mut state);
        }
        Some(user)
    }

    /// Remember a successful Navidrome sign-in and open a session. Returns the token.
    #[cfg(test)]
    pub(crate) fn signed_in(&self, username: &str, admin: bool) -> (String, CurrentUser) {
        self.signed_in_on(username, admin, None)
    }

    /// Change what someone may do, for tests.
    #[cfg(test)]
    pub(crate) fn set_person_permissions(&self, username: &str, permissions: Permissions) {
        if let Some(record) = self.lock().users.get_mut(username) {
            record.permissions = permissions.normalised();
        }
    }

    /// Forget someone, as when Navidrome no longer has them, for tests.
    #[cfg(test)]
    pub(crate) fn forget_person(&self, username: &str) -> bool {
        self.forget(username)
    }

    /// Everything delune would save about accounts, for tests.
    #[cfg(test)]
    pub(crate) fn stored_json(&self) -> String {
        serde_json::to_string(&*self.lock()).unwrap_or_default()
    }

    /// Change someone's quota, for tests.
    #[cfg(test)]
    pub(crate) fn set_person_quota(&self, username: &str, quota: Quota) {
        if let Some(record) = self.lock().users.get_mut(username) {
            record.quota = quota;
        }
    }

    /// Like [`Self::signed_in`], remembering what signed in.
    fn signed_in_on(&self, username: &str, admin: bool, device: Option<String>) -> (String, CurrentUser) {
        let token = new_token();
        let now = now();
        let mut state = self.lock();
        let defaults = state.member_defaults;
        let record =
            state.users.entry(username.to_owned()).or_insert_with(|| UserRecord::new(username, admin, &defaults, now));
        // Navidrome decides who is an admin, every time.
        record.admin = admin;
        record.last_login = now;
        let record = record.clone();
        let key = hash(&token);
        state
            .sessions
            .insert(key.clone(), Session { username: username.to_owned(), created_at: now, last_seen: now, device });
        let mut user = Self::current(&record, state.require_approval);
        user.session = Some(public_id(&key));
        self.save(&mut state);
        (token, user)
    }

    /// A one-time code that signs `username` in on another device, such as a phone
    /// scanning it from the web UI. Returns the code (`K7QF-2MXP`) and when it expires.
    fn new_pair_code(&self, username: &str) -> (String, u64) {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).expect("the operating system's random number generator is unavailable");
        let letters: String =
            bytes.iter().map(|b| char::from(PAIR_ALPHABET[usize::from(*b) % PAIR_ALPHABET.len()])).collect();
        let code = format!("{}-{}", &letters[..4], &letters[4..]);
        let mut codes = self.pair_codes.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        codes.retain(|_, (_, expires)| *expires > now);
        codes.insert(hash(&normalise_pair_code(&code)), (username.to_owned(), now + PAIR_CODE_LIFETIME));
        (code, self::now() + PAIR_CODE_LIFETIME.as_secs())
    }

    /// Who a pairing code belongs to, using it up. `Err` when too many wrong codes
    /// arrived lately, `Ok(None)` when this one is wrong or expired.
    fn redeem_pair_code(&self, code: &str) -> Result<Option<String>, ()> {
        let mut failures = self.pair_failures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(since) = failures.1
            && since.elapsed() > LOCKOUT
        {
            *failures = (0, None);
        }
        if failures.0 >= MAX_PAIR_FAILURES {
            return Err(());
        }
        let mut codes = self.pair_codes.lock().unwrap_or_else(PoisonError::into_inner);
        match codes.remove(&hash(&normalise_pair_code(code))) {
            Some((username, expires)) if expires > Instant::now() => Ok(Some(username)),
            _ => {
                failures.0 += 1;
                failures.1.get_or_insert_with(Instant::now);
                Ok(None)
            }
        }
    }

    /// Everyone who should hear about problems with delune itself.
    pub(crate) fn admins(&self) -> Vec<String> {
        if self.mode() == AuthMode::Open {
            return vec![OPEN_MODE_USER.to_owned()];
        }
        self.lock().users.values().filter(|u| u.admin).map(|u| u.username.clone()).collect()
    }

    fn is_admin(&self, username: &str) -> bool {
        self.lock().users.get(username).is_some_and(|u| u.admin)
    }

    /// People delune knows, to check against Navidrome.
    fn usernames(&self) -> Vec<String> {
        self.lock().users.keys().cloned().collect()
    }

    /// Record whether Navidrome says `username` is an admin. True when that changed.
    fn set_admin(&self, username: &str, admin: bool) -> bool {
        let mut state = self.lock();
        let Some(record) = state.users.get_mut(username) else { return false };
        if record.admin == admin {
            return false;
        }
        record.admin = admin;
        self.save(&mut state);
        true
    }

    /// End the session for `token`. Returns who it was, when that was their last one.
    fn sign_out(&self, token: &str) -> Option<String> {
        let mut state = self.lock();
        let session = state.sessions.remove(&hash(token))?;
        self.save(&mut state);
        (!state.sessions.values().any(|s| s.username == session.username)).then_some(session.username)
    }

    fn sessions_of(&self, username: &str, current: Option<&str>) -> Vec<SessionInfo> {
        let state = self.lock();
        let mut sessions: Vec<SessionInfo> = state
            .sessions
            .iter()
            .filter(|(_, s)| s.username == username)
            .map(|(key, s)| {
                let id = public_id(key);
                SessionInfo {
                    current: current == Some(id.as_str()),
                    id,
                    device: s.device.clone().unwrap_or_else(|| "Unknown device".into()),
                    created_at: s.created_at,
                    last_seen: s.last_seen,
                }
            })
            .collect();
        sessions.sort_by(|a, b| b.current.cmp(&a.current).then(b.last_seen.cmp(&a.last_seen)));
        sessions
    }

    /// End `username`'s sessions that `revoke` picks out by public id. Returns how many ended.
    fn revoke(&self, username: &str, revoke: impl Fn(&str) -> bool) -> usize {
        let mut state = self.lock();
        let before = state.sessions.len();
        state.sessions.retain(|key, s| s.username != username || !revoke(&public_id(key)));
        let ended = before - state.sessions.len();
        if ended > 0 {
            self.save(&mut state);
        }
        ended
    }

    fn locked_out(&self, username: &str) -> bool {
        let failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        failures
            .get(&username.to_lowercase())
            .is_some_and(|(count, at)| *count >= MAX_FAILURES && at.elapsed() < LOCKOUT)
    }

    fn record_failure(&self, username: &str) {
        let mut failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = failures.entry(username.to_lowercase()).or_insert((0, Instant::now()));
        if entry.1.elapsed() >= LOCKOUT {
            *entry = (0, Instant::now());
        }
        entry.0 += 1;
        entry.1 = Instant::now();
    }

    fn clear_failures(&self, username: &str) {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner).remove(&username.to_lowercase());
    }

    /// Someone's current rights, as if they were making a request now.
    #[must_use]
    pub fn person(&self, username: &str) -> Option<CurrentUser> {
        if self.mode() == AuthMode::Open {
            return self.authenticate(None);
        }
        let state = self.lock();
        state.users.get(username).map(|record| Self::current(record, state.require_approval))
    }

    /// Everyone who can approve requests: admins and people with the approve permission.
    #[must_use]
    pub fn managers(&self) -> Vec<String> {
        if self.mode() == AuthMode::Open {
            return vec![OPEN_MODE_USER.to_owned()];
        }
        self.lock().users.values().filter(|u| u.admin || u.permissions.approve).map(|u| u.username.clone()).collect()
    }

    /// Everyone who chose to share what they play, with the first name others see:
    /// the first word of their name in Navidrome, else their username. Nobody is in
    /// it until they turn sharing on, and nobody delune no longer knows.
    #[must_use]
    pub fn listening_sharers(&self) -> Vec<(String, String)> {
        let state = self.lock();
        state
            .profiles
            .iter()
            .filter(|(_, p)| p.preferences.share_listening)
            .filter_map(|(username, _)| {
                let known = state.users.get(username);
                if known.is_none() && self.mode() != AuthMode::Open {
                    return None;
                }
                let first = known
                    .and_then(|u| u.name.as_deref())
                    .and_then(|n| n.split_whitespace().next())
                    .map_or_else(|| username.clone(), str::to_owned);
                Some((username.clone(), first))
            })
            .collect()
    }

    /// The version of `username`'s picture, if they have one.
    #[must_use]
    pub fn avatar_version(&self, username: &str) -> Option<u64> {
        self.lock().profiles.get(username).and_then(|p| p.avatar.as_ref()).map(|(_, v)| *v)
    }

    /// `username`'s download limits, or `None` when they have none: admins, open mode,
    /// and anyone delune doesn't know.
    #[must_use]
    pub fn quota_of(&self, username: &str) -> Option<Quota> {
        if self.mode() == AuthMode::Open {
            return None;
        }
        self.lock().users.get(username).filter(|u| !u.admin).map(|u| u.quota)
    }

    /// Everyone delune knows, with how much of their quota each has used.
    fn people_with(&self, usage: &dyn Fn(&str) -> crate::quotas::Usage) -> People {
        let state = self.lock();
        let mut defaults = state.member_defaults;
        defaults.role = Role::of(false, &defaults.permissions);
        People {
            require_approval: state.require_approval,
            defaults,
            people: state
                .users
                .values()
                .map(|u| {
                    let permissions = if u.admin { Permissions::ALL } else { u.permissions.normalised() };
                    let used = usage(&u.username);
                    Person {
                        username: u.username.clone(),
                        name: u.name.clone(),
                        admin: u.admin,
                        permissions,
                        role: Role::of(u.admin, &permissions),
                        quota: if u.admin { Quota::default() } else { u.quota },
                        albums_today: used.albums_today,
                        active: used.active,
                        last_login: u.last_login,
                        avatar: state.profiles.get(&u.username).and_then(|p| p.avatar.as_ref()).map(|(_, v)| *v),
                        sessions: u32::try_from(state.sessions.values().filter(|s| s.username == u.username).count())
                            .unwrap_or(u32::MAX),
                    }
                })
                .collect(),
        }
    }

    /// Bring delune's records in line with Navidrome's accounts: everyone there gets a
    /// record (with the member defaults, and no session until they sign in), admin rights
    /// and names follow Navidrome, and anyone gone from Navidrome is signed out and
    /// forgotten. Returns whether anything changed and who was removed.
    fn sync_navidrome(&self, users: &[delune_navidrome::NativeUser]) -> (bool, Vec<String>) {
        // Navidrome always has at least one admin; an empty list means something's wrong.
        if users.is_empty() {
            return (false, Vec::new());
        }
        let now = now();
        let mut state = self.lock();
        let defaults = state.member_defaults;
        let mut changed = false;
        for user in users {
            let name = Some(user.name.trim().to_owned()).filter(|n| !n.is_empty());
            if let Some(record) = state.users.get_mut(&user.user_name) {
                if record.admin != user.is_admin || record.name != name {
                    record.admin = user.is_admin;
                    record.name = name;
                    changed = true;
                }
            } else {
                let mut record = UserRecord::new(&user.user_name, user.is_admin, &defaults, now);
                record.name = name;
                state.users.insert(user.user_name.clone(), record);
                changed = true;
            }
        }
        let gone: Vec<String> =
            state.users.keys().filter(|known| !users.iter().any(|u| &u.user_name == *known)).cloned().collect();
        for username in &gone {
            Self::forget_in(&mut state, username);
        }
        changed |= !gone.is_empty();
        if changed {
            self.save(&mut state);
        }
        (changed, gone)
    }

    /// Give someone just made in Navidrome a record with the member defaults.
    fn add_from_navidrome(&self, user: &delune_navidrome::NativeUser) {
        let mut state = self.lock();
        let defaults = state.member_defaults;
        let mut record = UserRecord::new(&user.user_name, user.is_admin, &defaults, now());
        record.name = Some(user.name.trim().to_owned()).filter(|n| !n.is_empty());
        state.users.entry(user.user_name.clone()).or_insert(record);
        self.save(&mut state);
    }

    /// Sign `username` out everywhere and drop their record and profile.
    fn forget_in(state: &mut Stored, username: &str) {
        state.users.remove(username);
        state.profiles.remove(username);
        state.sessions.retain(|_, s| s.username != username);
    }

    /// Someone Navidrome no longer has: signed out and forgotten. True if they were known.
    fn forget(&self, username: &str) -> bool {
        let mut state = self.lock();
        let known = state.users.contains_key(username);
        Self::forget_in(&mut state, username);
        self.save(&mut state);
        known
    }
}

/// Everyone delune knows, with their quota usage.
fn people_of(app: &AppState) -> People {
    let jobs = app.downloads.list();
    let hunts = app.hunts.snapshot();
    let now = now();
    app.accounts.people_with(&|username| crate::quotas::usage_at(&jobs, &hunts, username, now))
}

/// Ask Navidrome who has an account and bring the records in line. Quietly does nothing
/// without Navidrome, or when its own API can't be reached with delune's account.
async fn sync_from_navidrome(app: &AppState) -> bool {
    let Some(navidrome) = &app.navidrome else { return false };
    match navidrome.users().await {
        Ok(users) => {
            let (changed, gone) = app.accounts.sync_navidrome(&users);
            for username in &gone {
                tracing::info!(%username, "gone from Navidrome; signed out of delune");
                crate::navidrome_keys::drop_key(app, username);
            }
            changed
        }
        Err(e) => {
            tracing::debug!(error = %e, "couldn't list Navidrome's accounts");
            false
        }
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// How often admin rights are checked against Navidrome.
const ADMIN_SYNC_EVERY: Duration = Duration::from_secs(20);

/// Keep accounts in step with Navidrome while delune runs, so making someone an admin
/// there (or taking it away), adding someone or removing them shows up here within
/// seconds, not at next sign-in. Someone removed from Navidrome is signed out.
pub fn start(app: &AppState) {
    let Some(navidrome) = app.navidrome.clone() else { return };
    let app = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(ADMIN_SYNC_EVERY);
        loop {
            every.tick().await;
            // Navidrome's own API lists everyone at once; without it, ask one by one.
            if let Ok(users) = navidrome.users().await {
                let (changed, gone) = app.accounts.sync_navidrome(&users);
                for username in &gone {
                    tracing::info!(%username, "gone from Navidrome; signed out of delune");
                    crate::navidrome_keys::drop_key(&app, username);
                }
                if changed {
                    crate::events::changed(&app, crate::events::Topic::Session);
                    crate::events::changed(&app, crate::events::Topic::People);
                }
                continue;
            }
            let mut changed = false;
            for username in app.accounts.usernames() {
                match navidrome.user(&username).await {
                    Ok(user) if app.accounts.set_admin(&username, user.admin_role) => {
                        tracing::info!(%username, admin = user.admin_role, "admin rights changed in Navidrome");
                        changed = true;
                    }
                    Err(e) if e.is_not_found() => {
                        tracing::info!(%username, "gone from Navidrome; signed out of delune");
                        changed |= app.accounts.forget(&username);
                        crate::navidrome_keys::drop_key(&app, &username);
                    }
                    _ => {}
                }
            }
            if changed {
                crate::events::changed(&app, crate::events::Topic::Session);
                crate::events::changed(&app, crate::events::Topic::People);
            }
        }
    });
}

/// The session token from the cookie, or from `Authorization: Bearer`.
fn token_from(headers: &HeaderMap) -> Option<String> {
    if let Some(bearer) =
        headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "))
    {
        return Some(bearer.trim().to_owned());
    }
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('=').map(str::to_owned))
        .filter(|t| !t.is_empty())
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = Response;

    #[allow(clippy::unused_async_trait_impl, reason = "matches the trait; the lookup is synchronous")]
    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, Self::Rejection> {
        app.accounts
            .authenticate(token_from(&parts.headers).as_deref())
            .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "signed-out", "Sign in to continue."))
    }
}

/// Middleware: turn away requests without a valid session.
pub async fn require_session(
    State(app): State<AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if app.accounts.authenticate(token_from(request.headers()).as_deref()).is_none() {
        return error(StatusCode::UNAUTHORIZED, "signed-out", "Sign in to continue.");
    }
    next.run(request).await
}

fn session_cookie(token: &str, headers: &HeaderMap, max_age: u64) -> HeaderValue {
    // Mark the cookie Secure when the browser reached us over HTTPS (usually via a proxy).
    let https =
        headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|p| p.eq_ignore_ascii_case("https"));
    let secure = if https { "; Secure" } else { "" };
    HeaderValue::from_str(&format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}"))
        .unwrap_or_else(|_| HeaderValue::from_static(""))
}

fn me(app: &AppState, user: &CurrentUser, token: Option<String>) -> Me {
    let accounts = &app.accounts;
    let profile = accounts.lock().profiles.get(&user.username).cloned().unwrap_or_default();
    let usage = crate::quotas::usage(app, &user.username);
    Me {
        username: user.username.clone(),
        admin: user.admin,
        permissions: user.permissions,
        role: Role::of(user.admin, &user.permissions),
        quota: accounts.quota_of(&user.username).unwrap_or_default(),
        albums_today: usage.albums_today,
        active: usage.active,
        can_import: user.can_import,
        mode: accounts.mode(),
        appearance: profile.appearance,
        preferences: profile.preferences,
        avatar: profile.avatar.map(|(_, version)| version),
        token,
        external: crate::external::shown_to(app, user),
        integrations: crate::integrations::shown_to(app, user),
    }
}

/// Where someone's picture lives: named by a hash, so usernames never become paths.
fn avatar_path(dir: &Path, username: &str) -> PathBuf {
    dir.join(hash(username))
}

/// `PUT /api/v1/session/appearance`
#[utoipa::path(
    put,
    operation_id = "accounts_set_appearance",
    path = "/api/v1/session/appearance",
    tag = "session",
    request_body = delune_core::api::Appearance,
    responses(
        (status = 200, description = "OK", body = delune_core::api::Appearance),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_appearance(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(appearance): Json<Appearance>,
) -> Json<Appearance> {
    let accounts = &app.accounts;
    let mut state = accounts.lock();
    state.profiles.entry(user.username.clone()).or_default().appearance = appearance;
    accounts.save(&mut state);
    drop(state);
    // Their other devices pick the new look up straight away.
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(appearance)
}

/// `PUT /api/v1/session/preferences`
#[utoipa::path(
    put,
    operation_id = "accounts_set_preferences",
    path = "/api/v1/session/preferences",
    tag = "session",
    request_body = delune_core::api::PreferencesUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::Preferences),
        (status = 400, description = "Every source switched off", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_preferences(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(update): Json<PreferencesUpdate>,
) -> Response {
    match change_preferences(&app, &user.username, &update) {
        Ok(preferences) => Json(preferences).into_response(),
        Err(denied) => denied,
    }
}

/// Apply `update` to `username`'s preferences. Things left out stay as they were, so
/// an app that only knows some of them can't wipe the rest.
#[allow(clippy::result_large_err, reason = "the error is the response to send")]
fn change_preferences(app: &AppState, username: &str, update: &PreferencesUpdate) -> Result<Preferences, Response> {
    let sources = match update.sources.as_deref().map(SourceChoice::normalised) {
        Some(None) => return Err(error(StatusCode::BAD_REQUEST, "no-sources", "Keep at least one source on.")),
        Some(Some(sources)) => Some(sources),
        None => None,
    };
    let accounts = &app.accounts;
    let mut state = accounts.lock();
    let preferences = &mut state.profiles.entry(username.to_owned()).or_default().preferences;
    if let Some(auto) = update.auto_playlists {
        preferences.auto_playlists = auto;
    }
    if let Some(quality) = update.quality {
        preferences.quality = quality;
    }
    if let Some(sources) = sources {
        preferences.sources = sources;
    }
    if let Some(share) = update.share_listening {
        preferences.share_listening = share;
    }
    let preferences = preferences.clone();
    accounts.save(&mut state);
    drop(state);
    // Their other devices pick the change up straight away.
    crate::events::changed(app, crate::events::Topic::Session);
    Ok(preferences)
}

/// `PUT /api/v1/users/{username}/preferences`: change someone else's preferences.
/// Needs `people`, within the same rules as changing what they may do.
#[utoipa::path(
    put,
    operation_id = "accounts_set_person_preferences",
    path = "/api/v1/users/{username}/preferences",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    request_body = delune_core::api::PreferencesUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::Preferences),
        (status = 400, description = "Every source switched off", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Admins change their own", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_person_preferences(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
    Json(update): Json<PreferencesUpdate>,
) -> Response {
    let Some((admin, permissions)) = known(&app, &username).await else {
        return user.refuse_unless(|p| p.people, "change people's preferences").unwrap_or_else(no_such_person);
    };
    if let Err(denied) = may_edit(&user, &username, admin, &permissions) {
        return denied;
    }
    match change_preferences(&app, &username, &update) {
        Ok(preferences) => {
            tracing::info!(by = %user.username, %username, "preferences changed");
            crate::events::changed(&app, crate::events::Topic::People);
            Json(preferences).into_response()
        }
        Err(denied) => denied,
    }
}

const MAX_AVATAR_BYTES: usize = 1 << 20;

/// `PUT /api/v1/session/avatar`: the request body is the image.
#[utoipa::path(
    put,
    operation_id = "accounts_set_avatar",
    path = "/api/v1/session/avatar",
    tag = "session",
    request_body = Vec<u8>,
    responses(
        (status = 200, description = "Saved; returns the picture's version"),
        (status = 400, description = "Not a PNG, JPEG, WebP or GIF under 1 MiB", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_avatar(State(app): State<AppState>, user: CurrentUser, body: axum::body::Bytes) -> Response {
    let Some(dir) = app.accounts.avatars.clone() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "no-storage", "Pictures can't be saved here.");
    };
    if body.len() > MAX_AVATAR_BYTES {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "too-big", "Pick a picture under 1 MB.");
    }
    // Trust the bytes, not the file name or the header the browser sent.
    let kind = match body.get(..12) {
        Some([0x89, b'P', b'N', b'G', ..]) => "image/png",
        Some([0xFF, 0xD8, 0xFF, ..]) => "image/jpeg",
        Some([b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P']) => "image/webp",
        Some([b'G', b'I', b'F', b'8', ..]) => "image/gif",
        _ => return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "not-an-image", "Use a PNG, JPEG, WebP or GIF picture."),
    };
    let path = avatar_path(&dir, &user.username);
    let written = tokio::fs::create_dir_all(&dir).await.and(tokio::fs::write(&path, &body).await);
    if let Err(e) = written {
        tracing::warn!(error = %e, "couldn't save a profile picture");
        return error(StatusCode::INTERNAL_SERVER_ERROR, "save-failed", "Couldn't save the picture.");
    }
    let version = now();
    let accounts = &app.accounts;
    let mut state = accounts.lock();
    state.profiles.entry(user.username.clone()).or_default().avatar = Some((kind.to_owned(), version));
    accounts.save(&mut state);
    drop(state);
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    Json(serde_json::json!({ "avatar": version })).into_response()
}

/// `DELETE /api/v1/session/avatar`
#[utoipa::path(
    delete,
    operation_id = "accounts_remove_avatar",
    path = "/api/v1/session/avatar",
    tag = "session",
    responses(
        (status = 204, description = "Done"),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove_avatar(State(app): State<AppState>, user: CurrentUser) -> StatusCode {
    if let Some(dir) = &app.accounts.avatars {
        let _ = tokio::fs::remove_file(avatar_path(dir, &user.username)).await;
    }
    let accounts = &app.accounts;
    let mut state = accounts.lock();
    if let Some(profile) = state.profiles.get_mut(&user.username) {
        profile.avatar = None;
    }
    accounts.save(&mut state);
    drop(state);
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    StatusCode::NO_CONTENT
}

/// `GET /api/v1/avatars/{username}`
#[utoipa::path(
    get,
    operation_id = "accounts_avatar",
    path = "/api/v1/avatars/{username}",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    responses(
        (status = 200, description = "The picture", content_type = "image/*"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn avatar(State(app): State<AppState>, UrlPath(username): UrlPath<String>) -> Response {
    let kind = app.accounts.lock().profiles.get(&username).and_then(|p| p.avatar.clone()).map(|(kind, _)| kind);
    let (Some(kind), Some(dir)) = (kind, app.accounts.avatars.as_ref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(avatar_path(dir, &username)).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, "private, max-age=31536000, immutable".to_owned()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /api/v1/session`: who is signed in, or `null` when nobody is.
///
/// Answering `200 null` rather than 401 keeps "not signed in yet" from showing up as
/// an error in the browser console on every visit.
#[utoipa::path(
    get,
    operation_id = "accounts_session",
    path = "/api/v1/session",
    tag = "session",
    security(()),
    responses(
        (status = 200, description = "The signed-in person, or null", body = Option<delune_core::api::Me>),
    ),
)]
pub async fn session(State(app): State<AppState>, headers: HeaderMap) -> Json<Option<Me>> {
    Json(app.accounts.authenticate(token_from(&headers).as_deref()).map(|user| me(&app, &user, None)))
}

/// `POST /api/v1/session`: sign in with a Navidrome username and password.
#[utoipa::path(
    post,
    operation_id = "accounts_sign_in",
    path = "/api/v1/session",
    tag = "session",
    request_body = delune_core::api::LoginRequest,
    security(()),
    responses(
        (status = 200, description = "OK", body = delune_core::api::Me),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
        (status = 429, description = "Too many attempts", body = delune_core::api::ApiError),
    ),
)]
pub async fn sign_in(State(app): State<AppState>, headers: HeaderMap, Json(request): Json<LoginRequest>) -> Response {
    let accounts = &app.accounts;
    let Some(url) = accounts.navidrome_url.clone() else {
        // Open mode: nobody to check the password with, and nothing to sign in to.
        return match accounts.authenticate(None) {
            Some(user) => Json(me(&app, &user, None)).into_response(),
            None => error(StatusCode::INTERNAL_SERVER_ERROR, "no-session", "Couldn't start a session."),
        };
    };
    let username = request.username.trim();
    if username.is_empty() || request.password.is_empty() {
        return error(StatusCode::BAD_REQUEST, "missing-credentials", "Enter your Navidrome username and password.");
    }
    if accounts.locked_out(username) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "too-many-attempts",
            "Too many wrong passwords. Wait a minute, then try again.",
        );
    }

    let credentials =
        delune_navidrome::Credentials { username: username.to_owned(), password: request.password.clone() };
    let checked = match delune_navidrome::Client::new(&url, credentials) {
        Ok(client) => client.user(username).await,
        Err(e) => return error(StatusCode::SERVICE_UNAVAILABLE, "navidrome-unavailable", &e.to_string()),
    };
    let navidrome_user = match checked {
        Ok(user) => user,
        Err(e) if e.is_bad_credentials() => {
            accounts.record_failure(username);
            return error(
                StatusCode::UNAUTHORIZED,
                "wrong-credentials",
                "That username and password didn't work on Navidrome.",
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "sign-in couldn't reach Navidrome");
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "navidrome-unavailable",
                "Couldn't reach Navidrome to check your password. Try again shortly.",
            );
        }
    };
    accounts.clear_failures(username);
    // Use Navidrome's spelling of the name, so "Aidan" and "aidan" are one person.
    let device = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(describe_device);
    let (token, user) = accounts.signed_in_on(&navidrome_user.username, navidrome_user.admin_role, device);
    tracing::info!(username = %user.username, admin = user.admin, "signed in");
    // While the password is at hand, make them a key so Explore can read their plays.
    crate::navidrome_keys::mint(&app, &url, &user.username, request.password);

    let body = me(&app, &user, request.token.then(|| token.clone()));
    let mut response = Json(body).into_response();
    response.headers_mut().insert(header::SET_COOKIE, session_cookie(&token, &headers, SESSION_IDLE.as_secs()));
    response
}

/// A code for signing a phone in, shown in the web UI as a QR code.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PairCode {
    /// Like `K7QF-2MXP`. Works once.
    pub code: String,
    /// The address the phone will use.
    pub server: String,
    /// Unix seconds.
    pub expires_at: u64,
    /// `delune://pair?server=…&code=…`, which opens the delune app.
    pub link: String,
    /// `link` as a QR code, an SVG image.
    pub qr_svg: String,
}

#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
pub struct PairCodeRequest {
    /// This server's address as the phone should reach it, like
    /// `https://music.example.com`. Left out: delune's public address
    /// (`DELUNE_PUBLIC_URL`, or the server settings) when set, otherwise where the web
    /// UI is open.
    #[serde(default)]
    pub server: Option<String>,
}

/// Where a phone should reach delune when the person didn't say: the public address,
/// or the one this request came to unless only this machine can use it.
fn default_pair_server(app: &AppState, headers: &HeaderMap) -> Option<String> {
    if let Some(url) = crate::server_settings::public_url(app) {
        return Some(url);
    }
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::to_owned).or_else(|| {
        let host = headers.get(header::HOST).and_then(|v| v.to_str().ok())?;
        let scheme = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).unwrap_or("http");
        Some(format!("{scheme}://{host}"))
    })?;
    let parsed = url::Url::parse(&origin).ok()?;
    let local = match parsed.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    (!local).then_some(origin)
}

/// The app link for pairing with `server` using `code`. `None` unless `server` is
/// a plain http(s) address.
fn pair_link(server: &str, code: &str) -> Option<String> {
    let parsed = url::Url::parse(server.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    let base = parsed.origin().ascii_serialization();
    let mut link = url::Url::parse("delune://pair").ok()?;
    link.query_pairs_mut().append_pair("server", &base).append_pair("code", code);
    Some(link.into())
}

fn qr_svg(text: &str) -> String {
    use qrcode::render::svg;
    qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).map_or_else(
        |_| String::new(),
        |code| {
            code.render::<svg::Color<'_>>()
                .min_dimensions(240, 240)
                .quiet_zone(true)
                .dark_color(svg::Color("#0b0c10"))
                .light_color(svg::Color("#ffffff"))
                .build()
        },
    )
}

/// `POST /api/v1/session/pair-codes`: a one-time code that signs another device in
/// as you, for ten minutes, with the link and QR code that carry it to the app.
#[utoipa::path(
    post,
    operation_id = "accounts_pair_code",
    path = "/api/v1/session/pair-codes",
    tag = "session",
    request_body = PairCodeRequest,
    responses(
        (status = 200, description = "OK", body = PairCode),
        (status = 400, description = "Not a usable server address", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn create_pair_code(
    State(app): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(request): Json<PairCodeRequest>,
) -> Response {
    let Some(server) = request
        .server
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| default_pair_server(&app, &headers))
    else {
        return error(
            StatusCode::BAD_REQUEST,
            "server-address-needed",
            "Enter the address your phone reaches delune at.",
        );
    };
    // Checked before a code exists, so a bad address never leaves one behind.
    if pair_link(&server, "CHECK").is_none() {
        return error(
            StatusCode::BAD_REQUEST,
            "bad-server-address",
            "Use the address your phone reaches delune at, starting with http:// or https://.",
        );
    }
    let (code, expires_at) = app.accounts.new_pair_code(&user.username);
    let link = pair_link(&server, &code).unwrap_or_default();
    tracing::info!(username = %user.username, "made a code for pairing a device");
    Json(PairCode { qr_svg: qr_svg(&link), code, server, expires_at, link }).into_response()
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PairRequest {
    pub code: String,
    /// What's being paired, such as "iPhone", for the list of devices.
    #[serde(default)]
    pub device: Option<String>,
}

/// `POST /api/v1/session/pair`: trade a pairing code for a session. The response
/// always carries the token, as for a sign-in that asked for one.
#[utoipa::path(
    post,
    operation_id = "accounts_pair",
    path = "/api/v1/session/pair",
    tag = "session",
    request_body = PairRequest,
    security(()),
    responses(
        (status = 200, description = "OK", body = delune_core::api::Me),
        (status = 401, description = "Wrong or expired code", body = delune_core::api::ApiError),
        (status = 429, description = "Too many wrong codes", body = delune_core::api::ApiError),
    ),
)]
pub async fn pair(State(app): State<AppState>, headers: HeaderMap, Json(request): Json<PairRequest>) -> Response {
    let accounts = &app.accounts;
    if accounts.mode() == AuthMode::Open {
        return match accounts.authenticate(None) {
            Some(user) => Json(me(&app, &user, None)).into_response(),
            None => error(StatusCode::INTERNAL_SERVER_ERROR, "no-session", "Couldn't start a session."),
        };
    }
    let username = match accounts.redeem_pair_code(&request.code) {
        Err(()) => {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "too-many-attempts",
                "Too many wrong codes. Wait a minute, then scan a new one.",
            );
        }
        Ok(None) => {
            return error(
                StatusCode::UNAUTHORIZED,
                "pair-code-invalid",
                "That code has expired or was already used. Make a new one in delune.",
            );
        }
        Ok(Some(username)) => username,
    };
    let device = request
        .device
        .map(|d| d.trim().chars().take(60).collect::<String>())
        .filter(|d| !d.is_empty())
        .or_else(|| headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(describe_device));
    let admin = accounts.is_admin(&username);
    let (token, user) = accounts.signed_in_on(&username, admin, device);
    tracing::info!(username = %user.username, "paired a device");
    Json(me(&app, &user, Some(token))).into_response()
}

/// `DELETE /api/v1/session`
#[utoipa::path(
    delete,
    operation_id = "accounts_sign_out",
    path = "/api/v1/session",
    tag = "session",
    security(()),
    responses(
        (status = 204, description = "Done"),
    ),
)]
pub async fn sign_out(State(app): State<AppState>, headers: HeaderMap) -> Response {
    // Signed out everywhere: the key for their plays goes too.
    if let Some(token) = token_from(&headers)
        && let Some(username) = app.accounts.sign_out(&token)
    {
        crate::navidrome_keys::drop_key(&app, &username);
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(header::SET_COOKIE, session_cookie("", &headers, 0));
    response
}

/// `GET /api/v1/session/devices`: where you're signed in.
#[utoipa::path(
    get,
    operation_id = "accounts_devices",
    path = "/api/v1/session/devices",
    tag = "session",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::SessionInfo>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn devices(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<SessionInfo>> {
    Json(app.accounts.sessions_of(&user.username, user.session.as_deref()))
}

/// `DELETE /api/v1/session/devices/{id}`: sign out one of your devices.
///
/// Answers 200 with the devices still signed in (not 204), so a client can redraw the
/// list without asking again. Like `DELETE /api/v1/notifications/devices/{id}`.
#[utoipa::path(
    delete,
    operation_id = "accounts_revoke_device",
    path = "/api/v1/session/devices/{id}",
    tag = "session",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 200, description = "Signed out; the devices still signed in", body = Vec<delune_core::api::SessionInfo>),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn revoke_device(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if app.accounts.revoke(&user.username, |session| session == id) == 0 {
        return error(StatusCode::NOT_FOUND, "no-such-session", "That device is already signed out.");
    }
    // The device signed out finds out at once, rather than on its next call.
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(app.accounts.sessions_of(&user.username, user.session.as_deref())).into_response()
}

/// `POST /api/v1/session/devices/sign-out-others`: sign out everywhere but here.
#[utoipa::path(
    post,
    operation_id = "accounts_revoke_other_devices",
    path = "/api/v1/session/devices/sign-out-others",
    tag = "session",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::SessionInfo>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn revoke_other_devices(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<SessionInfo>> {
    let current = user.session.clone();
    let ended = app.accounts.revoke(&user.username, |session| Some(session) != current.as_deref());
    tracing::info!(username = %user.username, ended, "signed out other devices");
    crate::events::changed(&app, crate::events::Topic::Session);
    Json(app.accounts.sessions_of(&user.username, user.session.as_deref()))
}

/// Why `editor` may not change `target`'s permissions, quota or sessions, if they may
/// not. Deny by default: you need `people`; only Navidrome admins may touch anyone with
/// `people`, and nobody edits themselves or an admin here (admins are Navidrome's).
#[allow(clippy::result_large_err, reason = "the error is the response to send")]
fn may_edit(
    editor: &CurrentUser,
    target: &str,
    target_admin: bool,
    target_perms: &Permissions,
) -> Result<(), Response> {
    if let Some(denied) = editor.refuse_unless(|p| p.people, "change what people can do") {
        return Err(denied);
    }
    if target == editor.username {
        return Err(error(StatusCode::FORBIDDEN, "not-yourself", "You can't change your own access. Ask an admin."));
    }
    if target_admin {
        return Err(if editor.admin {
            error(StatusCode::CONFLICT, "admin", "Admins can always do everything. Change their role in Navidrome.")
        } else {
            error(StatusCode::FORBIDDEN, "not-allowed", "Only admins can change an admin.")
        });
    }
    if !editor.admin && target_perms.people {
        return Err(error(StatusCode::FORBIDDEN, "not-allowed", "Only admins can change someone who manages people."));
    }
    Ok(())
}

/// Why `editor` may not change permissions from `current` to `next`, if they may not.
/// Admins may set anything. Anyone else may only switch on or off what they have
/// themselves, and never `people` or `settings`.
#[allow(clippy::result_large_err, reason = "the error is the response to send")]
fn may_grant(editor: &CurrentUser, current: &Permissions, next: &Permissions) -> Result<(), Response> {
    if editor.admin {
        return Ok(());
    }
    for (((name, was), (_, now)), (_, held)) in
        current.flags().into_iter().zip(next.flags()).zip(editor.permissions.flags())
    {
        if was == now {
            continue;
        }
        if matches!(name, "people" | "settings") {
            return Err(error(
                StatusCode::FORBIDDEN,
                "not-allowed",
                "Only admins can let someone manage people or change settings.",
            ));
        }
        if !held {
            return Err(error(
                StatusCode::FORBIDDEN,
                "not-allowed",
                "You can only give or take away permissions you have yourself.",
            ));
        }
    }
    Ok(())
}

/// The record for `username`, asking Navidrome first if delune hasn't heard of them yet.
async fn known(app: &AppState, username: &str) -> Option<(bool, Permissions)> {
    let found = |app: &AppState| {
        app.accounts
            .lock()
            .users
            .get(username)
            .map(|u| (u.admin, if u.admin { Permissions::ALL } else { u.permissions }))
    };
    if let Some(found) = found(app) {
        return Some(found);
    }
    sync_from_navidrome(app).await;
    found(app)
}

fn no_such_person() -> Response {
    error(StatusCode::NOT_FOUND, "no-such-person", "Nobody by that name has a Navidrome account.")
}

/// `DELETE /api/v1/users/{username}/sessions`: sign someone out everywhere.
#[utoipa::path(
    delete,
    operation_id = "accounts_revoke_person",
    path = "/api/v1/users/{username}/sessions",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn revoke_person(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "sign people out") {
        return denied;
    }
    // Admins may sign anyone out; anyone else only those they could edit.
    if !user.admin {
        let Some((admin, permissions)) = known(&app, &username).await else { return no_such_person() };
        if let Err(denied) = may_edit(&user, &username, admin, &permissions) {
            return denied;
        }
    }
    let ended = app.accounts.revoke(&username, |_| true);
    crate::navidrome_keys::drop_key(&app, &username);
    tracing::info!(by = %user.username, %username, ended, "signed someone out everywhere");
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    Json(people_of(&app)).into_response()
}

/// `GET /api/v1/users`: everyone with a Navidrome account (or who has signed in), what
/// each may do, their quota and how much of it they've used.
#[utoipa::path(
    get,
    operation_id = "accounts_people",
    path = "/api/v1/users",
    tag = "people",
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn people(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "manage people") {
        return denied;
    }
    if sync_from_navidrome(&app).await {
        crate::events::changed(&app, crate::events::Topic::People);
    }
    Json(people_of(&app)).into_response()
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PermissionsUpdate {
    permissions: Permissions,
}

/// Set `username`'s permissions to `next`, if `user` may.
async fn change_permissions(app: &AppState, user: &CurrentUser, username: &str, next: Permissions) -> Response {
    let Some((admin, current)) = known(app, username).await else { return no_such_person() };
    let next = next.normalised();
    if let Err(denied) = may_edit(user, username, admin, &current) {
        return denied;
    }
    if let Err(denied) = may_grant(user, &current, &next) {
        return denied;
    }
    {
        let accounts = &app.accounts;
        let mut state = accounts.lock();
        let Some(record) = state.users.get_mut(username) else { return no_such_person() };
        record.permissions = next;
        accounts.save(&mut state);
    }
    tracing::info!(by = %user.username, %username, permissions = ?next, "permissions changed");
    crate::events::changed(app, crate::events::Topic::Session);
    crate::events::changed(app, crate::events::Topic::People);
    Json(people_of(app)).into_response()
}

/// `PUT /api/v1/users/{username}/permissions`
#[utoipa::path(
    put,
    operation_id = "accounts_set_permissions",
    path = "/api/v1/users/{username}/permissions",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    request_body = PermissionsUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_permissions(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
    Json(update): Json<PermissionsUpdate>,
) -> Response {
    change_permissions(&app, &user, &username, update.permissions).await
}

/// `PUT /api/v1/users/{username}/role`: set someone's permissions to a preset.
#[utoipa::path(
    put,
    operation_id = "accounts_set_role",
    path = "/api/v1/users/{username}/role",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    request_body = delune_core::api::RoleUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 400, description = "Not a preset", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Admins come from Navidrome", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_role(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
    Json(update): Json<RoleUpdate>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "change what people can do") {
        return denied;
    }
    match update.role {
        Role::Admin => error(StatusCode::CONFLICT, "admin-role", "Admins come from Navidrome. Make them one there."),
        Role::Custom => error(StatusCode::BAD_REQUEST, "not-a-preset", "Pick a role, or set each permission."),
        role => {
            let permissions = role.permissions().unwrap_or(Permissions::NONE);
            change_permissions(&app, &user, &username, permissions).await
        }
    }
}

/// `PUT /api/v1/users/{username}/quota`
#[utoipa::path(
    put,
    operation_id = "accounts_set_quota",
    path = "/api/v1/users/{username}/quota",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    request_body = delune_core::api::QuotaUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Admins have no quota", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_quota(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
    Json(update): Json<QuotaUpdate>,
) -> Response {
    let Some((admin, permissions)) = known(&app, &username).await else {
        return user.refuse_unless(|p| p.people, "change quotas").unwrap_or_else(no_such_person);
    };
    if let Err(denied) = may_edit(&user, &username, admin, &permissions) {
        return denied;
    }
    {
        let accounts = &app.accounts;
        let mut state = accounts.lock();
        let Some(record) = state.users.get_mut(&username) else { return no_such_person() };
        record.quota = update.quota;
        accounts.save(&mut state);
    }
    tracing::info!(by = %user.username, %username, quota = ?update.quota, "quota changed");
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    Json(people_of(&app)).into_response()
}

/// `GET /api/v1/users/defaults`: what someone new gets.
#[utoipa::path(
    get,
    operation_id = "accounts_member_defaults",
    path = "/api/v1/users/defaults",
    tag = "people",
    responses(
        (status = 200, description = "OK", body = delune_core::api::MemberDefaults),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn member_defaults(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "manage people") {
        return denied;
    }
    Json(people_of(&app).defaults).into_response()
}

/// `PUT /api/v1/users/defaults`: change what someone new gets. People who aren't admins
/// may only include permissions they have, and never `people` or `settings`.
#[utoipa::path(
    put,
    operation_id = "accounts_set_member_defaults",
    path = "/api/v1/users/defaults",
    tag = "people",
    request_body = delune_core::api::MemberDefaultsUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::MemberDefaults),
        (status = 400, description = "Nothing to set", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_member_defaults(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(update): Json<MemberDefaultsUpdate>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "manage people") {
        return denied;
    }
    let next = match (update.role, update.permissions) {
        (Some(Role::Admin), _) => {
            return error(StatusCode::BAD_REQUEST, "admin-role", "New people can't start as admins.");
        }
        (Some(role), _) if role != Role::Custom => role.permissions().unwrap_or(Permissions::NONE),
        (_, Some(permissions)) => permissions,
        _ => return error(StatusCode::BAD_REQUEST, "no-permissions", "Pick a role or set each permission."),
    }
    .normalised();
    let current = app.accounts.lock().member_defaults.permissions;
    if let Err(denied) = may_grant(&user, &current, &next) {
        return denied;
    }
    {
        let accounts = &app.accounts;
        let mut state = accounts.lock();
        state.member_defaults = MemberDefaults { role: Role::of(false, &next), permissions: next, quota: update.quota };
        accounts.save(&mut state);
    }
    tracing::info!(by = %user.username, permissions = ?next, quota = ?update.quota, "member defaults changed");
    crate::events::changed(&app, crate::events::Topic::People);
    Json(people_of(&app).defaults).into_response()
}

/// Navidrome, for changing its accounts: only with Navidrome set up, and only for its
/// admins.
#[allow(clippy::result_large_err, reason = "the error is the response to send")]
fn navidrome_for_admin<'a>(
    app: &'a AppState,
    user: &CurrentUser,
    what: &str,
) -> Result<&'a delune_navidrome::Client, Response> {
    if !user.admin {
        return Err(error(StatusCode::FORBIDDEN, "not-allowed", &format!("Only admins can {what}.")));
    }
    app.navidrome
        .as_ref()
        .filter(|_| app.accounts.mode() == AuthMode::Navidrome)
        .ok_or_else(|| error(StatusCode::CONFLICT, "no-navidrome", "delune isn't connected to Navidrome."))
}

/// A Navidrome failure as a response, in words for the person who asked.
fn navidrome_failed(e: &delune_navidrome::Error, doing: &str) -> Response {
    tracing::warn!(error = %e, "Navidrome refused to {doing}");
    match e {
        delune_navidrome::Error::Api { code: 400 | 422, message } if message.contains("unique") => {
            error(StatusCode::CONFLICT, "taken", "Someone already has that username.")
        }
        delune_navidrome::Error::Api { code: 40 | 403, .. } => error(
            StatusCode::BAD_GATEWAY,
            "navidrome-not-admin",
            "delune's Navidrome account isn't an admin, so it can't change accounts.",
        ),
        _ => error(StatusCode::BAD_GATEWAY, "navidrome-failed", &format!("Navidrome couldn't {doing}. Try again.")),
    }
}

/// The most a username may be, in characters.
const MAX_USERNAME: usize = 64;
/// The least a password for someone new may be, in characters.
const MIN_PASSWORD: usize = 8;

/// `POST /api/v1/users`: make someone a Navidrome account. Admins only. The password
/// goes straight to Navidrome; delune neither keeps nor logs it.
#[utoipa::path(
    post,
    operation_id = "accounts_invite",
    path = "/api/v1/users",
    tag = "people",
    request_body = delune_core::api::Invite,
    responses(
        (status = 201, description = "Made", body = delune_core::api::People),
        (status = 400, description = "Bad username or password", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 409, description = "Username taken, or no Navidrome", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome refused", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn invite(State(app): State<AppState>, user: CurrentUser, Json(invite): Json<Invite>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "invite people") {
        return denied;
    }
    let navidrome = match navidrome_for_admin(&app, &user, "invite people") {
        Ok(navidrome) => navidrome,
        Err(denied) => return denied,
    };
    let username = invite.username.trim();
    if username.is_empty() || username.chars().count() > MAX_USERNAME || username.chars().any(char::is_control) {
        return error(StatusCode::BAD_REQUEST, "bad-username", "Pick a username of up to 64 characters.");
    }
    if invite.password.chars().count() < MIN_PASSWORD {
        return error(StatusCode::BAD_REQUEST, "short-password", "Use a password of at least 8 characters.");
    }
    let clean = |v: Option<String>| v.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let new = delune_navidrome::NewUser {
        username: username.to_owned(),
        name: clean(invite.name),
        email: clean(invite.email),
        password: invite.password,
        admin: false,
    };
    let created = match navidrome.create_user(&new).await {
        Ok(created) => created,
        Err(e) => return navidrome_failed(&e, "make the account"),
    };
    drop(new);
    app.accounts.add_from_navidrome(&created);
    tracing::info!(by = %user.username, username = %created.user_name, "invited someone");
    crate::events::changed(&app, crate::events::Topic::People);
    (StatusCode::CREATED, Json(people_of(&app))).into_response()
}

/// `PUT /api/v1/users/{username}/navidrome-admin`: make someone a Navidrome admin, or
/// stop them being one. Admins only, and not for themselves.
#[utoipa::path(
    put,
    operation_id = "accounts_set_navidrome_admin",
    path = "/api/v1/users/{username}/navidrome-admin",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    request_body = delune_core::api::NavidromeAdminUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "No Navidrome", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome refused", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_navidrome_admin(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
    Json(update): Json<NavidromeAdminUpdate>,
) -> Response {
    let navidrome = match navidrome_for_admin(&app, &user, "change who is an admin") {
        Ok(navidrome) => navidrome,
        Err(denied) => return denied,
    };
    if username == user.username {
        return error(StatusCode::FORBIDDEN, "not-yourself", "You can't change your own admin role.");
    }
    let account = match navidrome.find_user(&username).await {
        Ok(account) => account,
        Err(e) if e.is_not_found() => return no_such_person(),
        Err(e) => return navidrome_failed(&e, "find the account"),
    };
    let change = delune_navidrome::UserChange { admin: Some(update.admin), ..Default::default() };
    let changed = match navidrome.update_user(&account.id, &change).await {
        Ok(changed) => changed,
        Err(e) => return navidrome_failed(&e, "change the account"),
    };
    sync_from_navidrome(&app).await;
    app.accounts.set_admin(&changed.user_name, changed.is_admin);
    tracing::info!(by = %user.username, username = %changed.user_name, admin = changed.is_admin, "admin role changed");
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    Json(people_of(&app)).into_response()
}

/// `POST /api/v1/users/{username}/password`: give someone a new Navidrome password,
/// made up by delune unless one is sent, and show it once. Needs `people` and the same
/// rules as changing what someone may do: never yourself (change your own in
/// Navidrome), never an admin, and only admins reset someone who manages people. The
/// password goes to Navidrome and back to whoever asked; delune keeps and logs none.
#[utoipa::path(
    post,
    operation_id = "accounts_reset_password",
    path = "/api/v1/users/{username}/password",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    request_body = delune_core::api::PasswordReset,
    responses(
        (status = 200, description = "The new password, shown once", body = delune_core::api::NewPassword),
        (status = 400, description = "Password too short", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "No Navidrome", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome refused", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn reset_password(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
    Json(reset): Json<PasswordReset>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.people, "reset passwords") {
        return denied;
    }
    let Some(navidrome) = app.navidrome.as_ref().filter(|_| app.accounts.mode() == AuthMode::Navidrome) else {
        return error(StatusCode::CONFLICT, "no-navidrome", "delune isn't connected to Navidrome.");
    };
    let Some((admin, permissions)) = known(&app, &username).await else { return no_such_person() };
    if admin && username != user.username {
        // Admins outrank everyone delune can change, other admins included.
        return error(StatusCode::FORBIDDEN, "not-allowed", "Admins change their password in Navidrome.");
    }
    if let Err(denied) = may_edit(&user, &username, admin, &permissions) {
        return denied;
    }
    let password = match reset.password {
        Some(password) if password.chars().count() < MIN_PASSWORD => {
            return error(StatusCode::BAD_REQUEST, "short-password", "Use a password of at least 8 characters.");
        }
        Some(password) => password,
        None => crate::passwords::three_words(),
    };
    let account = match navidrome.find_user(&username).await {
        Ok(account) => account,
        Err(e) if e.is_not_found() => return no_such_person(),
        Err(e) => return navidrome_failed(&e, "find the account"),
    };
    let change = delune_navidrome::UserChange { password: Some(password.clone()), ..Default::default() };
    if let Err(e) = navidrome.update_user(&account.id, &change).await {
        return navidrome_failed(&e, "change the password");
    }
    drop(change);
    tracing::info!(by = %user.username, username = %account.user_name, "reset a Navidrome password");
    let mut response = Json(NewPassword { username: account.user_name, password }).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `DELETE /api/v1/users/{username}`: remove someone's Navidrome account and sign them
/// out of delune. Admins only, and not themselves.
#[utoipa::path(
    delete,
    operation_id = "accounts_remove_person",
    path = "/api/v1/users/{username}",
    tag = "people",
    params(
        ("username" = String, Path),
    ),
    responses(
        (status = 200, description = "Removed", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "No Navidrome", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome refused", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove_person(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(username): UrlPath<String>,
) -> Response {
    let navidrome = match navidrome_for_admin(&app, &user, "remove people") {
        Ok(navidrome) => navidrome,
        Err(denied) => return denied,
    };
    if username == user.username {
        return error(StatusCode::FORBIDDEN, "not-yourself", "You can't remove yourself.");
    }
    match navidrome.find_user(&username).await {
        Ok(account) => {
            if let Err(e) = navidrome.delete_user(&account.id).await
                && !e.is_not_found()
            {
                return navidrome_failed(&e, "remove the account");
            }
        }
        // Already gone from Navidrome: make sure delune has forgotten them too.
        Err(e) if e.is_not_found() => {
            if !app.accounts.forget(&username) {
                return no_such_person();
            }
        }
        Err(e) => return navidrome_failed(&e, "find the account"),
    }
    app.accounts.forget(&username);
    crate::navidrome_keys::drop_key(&app, &username);
    crate::listenbrainz::forget(&app, &username);
    crate::lastfm::forget(&app, &username);
    tracing::info!(by = %user.username, %username, "removed someone");
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    Json(people_of(&app)).into_response()
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ApprovalUpdate {
    require_approval: bool,
}

/// `PUT /api/v1/users/approval`
#[utoipa::path(
    put,
    operation_id = "accounts_set_approval",
    path = "/api/v1/users/approval",
    tag = "people",
    request_body = ApprovalUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::People),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_approval(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(update): Json<ApprovalUpdate>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change settings") {
        return denied;
    }
    let accounts = &app.accounts;
    let mut state = accounts.lock();
    tracing::info!(by = %user.username, area = "people", changed = %format!("require_approval: {} -> {}", state.require_approval, update.require_approval), "settings changed");
    state.require_approval = update.require_approval;
    accounts.save(&mut state);
    drop(state);
    crate::events::changed(&app, crate::events::Topic::Session);
    crate::events::changed(&app, crate::events::Topic::People);
    Json(people_of(&app)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone whose rights change, or who is signed out elsewhere, sees it at once:
    /// their client hears `session` and asks again who it is.
    #[tokio::test]
    async fn changes_to_someone_reach_their_screens() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        use crate::events::Topic;

        let accounts = Arc::new(Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (boss, _) = accounts.signed_in("boss", true);
        let (sam, _) = accounts.signed_in("sam", false);
        let app = AppState { accounts, ..AppState::default() };
        let mut heard = app.changes.subscribe();
        let router = crate::router(app.clone());
        let call = |method: &str, uri: &str, token: &str, body: &str| {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_owned()))
                .unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap().status() }
        };
        let mut topics = || std::iter::from_fn(|| heard.try_recv().ok()).collect::<Vec<_>>();
        let only_search =
            r#"{"permissions":{"search":true,"download":false,"skip_approval":false,"manage":false,"request":true}}"#;

        assert_eq!(call("PUT", "/api/v1/users/sam/permissions", &sam, only_search).await, StatusCode::FORBIDDEN);
        assert!(topics().is_empty(), "a refusal changes nothing");

        assert_eq!(call("PUT", "/api/v1/users/sam/permissions", &boss, only_search).await, StatusCode::OK);
        assert!(topics().contains(&Topic::Session), "sam's screens drop what he can't do now");

        assert_eq!(call("DELETE", "/api/v1/users/sam/sessions", &boss, "").await, StatusCode::OK);
        assert!(topics().contains(&Topic::Session), "sam's devices show sign-in now");
    }

    #[test]
    fn open_mode_is_an_admin() {
        let accounts = Accounts::in_memory(None);
        let user = accounts.authenticate(None).unwrap();
        assert!(user.admin && user.permissions.manage && user.can_import);
    }

    #[test]
    fn sessions_carry_navidrome_roles_and_member_permissions() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        assert!(accounts.authenticate(None).is_none());
        assert!(accounts.authenticate(Some("made-up")).is_none());

        let (token, _) = accounts.signed_in("sam", false);
        let sam = accounts.authenticate(Some(&token)).unwrap();
        assert_eq!(sam.permissions, Permissions::MEMBER);
        assert!(sam.can_import, "imports don't need approval by default");
        assert!(!sam.can_see(Some("alex")) && sam.can_see(Some("sam")) && !sam.can_see(None));

        accounts.lock().require_approval = true;
        assert!(!accounts.authenticate(Some(&token)).unwrap().can_import);

        let (admin_token, _) = accounts.signed_in("alex", true);
        let alex = accounts.authenticate(Some(&admin_token)).unwrap();
        assert!(alex.can_import && alex.can_see(Some("sam")));

        accounts.sign_out(&token);
        assert!(accounts.authenticate(Some(&token)).is_none());
    }

    #[test]
    fn sessions_can_be_listed_and_revoked() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
        let (laptop, here) = accounts.signed_in_on("sam", false, Some(describe_device(firefox)));
        let (phone, _) = accounts.signed_in_on("sam", false, Some("Safari on iPhone".into()));
        let (tui, _) = accounts.signed_in("sam", false);
        let (alex, _) = accounts.signed_in("alex", true);

        let listed = accounts.sessions_of("sam", here.session.as_deref());
        assert_eq!(listed.len(), 3);
        assert!(listed[0].current && listed[0].device == "Firefox on Linux");
        assert!(listed.iter().all(|s| !laptop.contains(&s.id)), "ids aren't tokens");

        let phone_id = accounts.authenticate(Some(&phone)).unwrap().session.unwrap();
        assert_eq!(accounts.revoke("sam", |id| id == phone_id), 1);
        assert!(accounts.authenticate(Some(&phone)).is_none());
        assert_eq!(accounts.revoke("alex", |id| id == phone_id), 0, "only your own sessions");

        let current = here.session.unwrap();
        assert_eq!(accounts.revoke("sam", |id| id != current), 1);
        assert!(accounts.authenticate(Some(&tui)).is_none());
        assert!(accounts.authenticate(Some(&laptop)).is_some());
        assert!(accounts.authenticate(Some(&alex)).is_some());
        assert_eq!(
            accounts
                .people_with(&|_| crate::quotas::Usage::default())
                .people
                .iter()
                .find(|p| p.username == "sam")
                .unwrap()
                .sessions,
            1
        );
    }

    #[test]
    fn describes_devices() {
        let chrome_android = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36";
        assert_eq!(describe_device(chrome_android), "Chrome on Android");
        let safari_mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15";
        assert_eq!(describe_device(safari_mac), "Safari on macOS");
        assert_eq!(describe_device("delune/0.1.0"), "Terminal UI");
        assert_eq!(describe_device("curl/8"), "Another app");
    }

    #[test]
    fn only_token_hashes_are_stored() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        let (token, _) = accounts.signed_in("sam", false);
        let stored = serde_json::to_string(&*accounts.lock()).unwrap();
        assert!(!stored.contains(&token));
    }

    #[test]
    fn locks_out_after_repeated_failures() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        for _ in 0..MAX_FAILURES {
            assert!(!accounts.locked_out("Sam"));
            accounts.record_failure("sam");
        }
        assert!(accounts.locked_out("SAM"));
        accounts.clear_failures("sam");
        assert!(!accounts.locked_out("sam"));
    }

    #[test]
    fn pairing_codes_work_once_and_only_for_their_owner() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        accounts.signed_in("sam", true);
        let (code, expires_at) = accounts.new_pair_code("sam");
        assert_eq!(code.len(), 9);
        assert!(expires_at > now());
        assert_eq!(accounts.redeem_pair_code(&code.to_lowercase().replace('-', " ")), Ok(Some("sam".into())));
        assert_eq!(accounts.redeem_pair_code(&code), Ok(None), "a code works once");
        assert!(accounts.is_admin("sam"));
    }

    #[test]
    fn pairing_links_carry_the_server_and_code() {
        assert_eq!(
            pair_link("https://music.example.com/some/page", "K7QF-2MXP").as_deref(),
            Some("delune://pair?server=https%3A%2F%2Fmusic.example.com&code=K7QF-2MXP")
        );
        assert_eq!(
            pair_link("http://192.168.1.5:7474", "AB").as_deref(),
            Some("delune://pair?server=http%3A%2F%2F192.168.1.5%3A7474&code=AB")
        );
        assert_eq!(pair_link("javascript:alert(1)", "AB"), None);
        assert_eq!(pair_link("music.example.com", "AB"), None);
        assert!(qr_svg("delune://pair?server=x&code=y").starts_with("<?xml"));
    }

    #[test]
    fn pairing_pauses_after_many_wrong_codes() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        let (code, _) = accounts.new_pair_code("sam");
        for _ in 0..MAX_PAIR_FAILURES {
            assert_eq!(accounts.redeem_pair_code("AAAA-AAAA"), Ok(None));
        }
        assert_eq!(accounts.redeem_pair_code(&code), Err(()), "even a right code waits out the pause");
    }

    #[test]
    fn pairing_codes_expire() {
        let accounts = Accounts::in_memory(Some("http://navidrome".into()));
        let (code, _) = accounts.new_pair_code("sam");
        for (_, expires) in accounts.pair_codes.lock().unwrap().values_mut() {
            *expires = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        }
        assert_eq!(accounts.redeem_pair_code(&code), Ok(None));
    }

    #[test]
    fn reads_tokens_from_cookies_and_bearer_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("theme=night; delune_session=abc123; other=1"));
        assert_eq!(token_from(&headers).as_deref(), Some("abc123"));
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer xyz"));
        assert_eq!(token_from(&headers).as_deref(), Some("xyz"));
        let mut empty = HeaderMap::new();
        empty.insert(header::COOKIE, HeaderValue::from_static("delune_session="));
        assert_eq!(token_from(&empty), None);
    }
}
