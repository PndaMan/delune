//! Server-wide settings people who manage delune change from the apps: the addresses
//! an invite needs (delune's, Navidrome's, and where to get the iPhone app) and how
//! long the library's trash keeps files.
//!
//! delune's public address can also come from `DELUNE_PUBLIC_URL`. When that's set it
//! wins: the saved setting is ignored and can't be changed here, the same way other
//! connections set by environment variables are locked in Setup.
//!
//! Reading needs `settings` or `people` (people writing an invite need the addresses);
//! changing needs `settings`.

use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, ServerSettings, ServerSettingsUpdate};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

/// How long the trash keeps files unless changed.
pub const TRASH_DAYS: u32 = 30;
/// The trash keeps files between these many days.
const TRASH_DAYS_RANGE: std::ops::RangeInclusive<u32> = 1..=365;
const KEY: &str = "server-settings";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    public_url: Option<String>,
    #[serde(default)]
    navidrome_url: Option<String>,
    #[serde(default)]
    ios_app_url: Option<String>,
    #[serde(default = "trash_days")]
    trash_days: u32,
}

const fn trash_days() -> u32 {
    TRASH_DAYS
}

impl Default for Saved {
    fn default() -> Self {
        Self { public_url: None, navidrome_url: None, ios_app_url: None, trash_days: TRASH_DAYS }
    }
}

#[derive(Debug, Default)]
pub struct Settings {
    store: Option<Arc<Database>>,
    saved: Mutex<Saved>,
    /// Woken when the trash's keep time changes, so the purge runs with it now.
    pub(crate) trash_changed: tokio::sync::Notify,
}

impl Settings {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        Self {
            store: Some(db.clone()),
            saved: Mutex::new(db.load(KEY).unwrap_or_default()),
            trash_changed: tokio::sync::Notify::new(),
        }
    }

    fn get(&self) -> Saved {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    #[must_use]
    pub fn trash_days(&self) -> u32 {
        self.get().trash_days
    }

    fn set(&self, saved: Saved) {
        if let Some(db) = &self.store {
            db.save(KEY, &saved);
        }
        let trash_days = saved.trash_days;
        let old = std::mem::replace(&mut *self.saved.lock().unwrap_or_else(PoisonError::into_inner), saved);
        if old.trash_days != trash_days {
            self.trash_changed.notify_one();
        }
    }
}

/// delune's address from anywhere: `DELUNE_PUBLIC_URL` when set, otherwise the saved one.
#[must_use]
pub fn public_url(app: &AppState) -> Option<String> {
    app.public_url.clone().or_else(|| app.server_settings.get().public_url)
}

/// What people type into a Navidrome app, when set.
#[must_use]
pub fn navidrome_url(app: &AppState) -> Option<String> {
    app.server_settings.get().navidrome_url
}

fn view(app: &AppState) -> ServerSettings {
    let saved = app.server_settings.get();
    ServerSettings {
        public_url: public_url(app),
        public_url_locked: app.public_url.is_some(),
        navidrome_url: saved.navidrome_url,
        ios_app_url: saved.ios_app_url,
        trash_days: saved.trash_days,
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// An address as it's kept: `None` to clear it, or the error to show.
fn address(value: &str, https_only: bool, origin_only: bool) -> Result<Option<String>, &'static str> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let parsed = url::Url::parse(value).map_err(|_| "Use a full address, like https://music.example.com.")?;
    let scheme_ok = if https_only { parsed.scheme() == "https" } else { matches!(parsed.scheme(), "http" | "https") };
    if !scheme_ok || parsed.host_str().is_none() {
        return Err(if https_only { "Use an https:// link." } else { "Use an http:// or https:// address." });
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Leave names and passwords out of the address.");
    }
    if origin_only && (parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some()) {
        return Err("Use just the address, like https://delune.example.com.");
    }
    if origin_only {
        return Ok(Some(parsed.origin().ascii_serialization()));
    }
    Ok(Some(parsed.as_str().trim_end_matches('/').to_owned()))
}

/// `GET /api/v1/settings/server`
#[utoipa::path(
    get,
    operation_id = "server_settings",
    path = "/api/v1/settings/server",
    tag = "system",
    responses(
        (status = 200, description = "OK", body = delune_core::api::ServerSettings),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn get(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings || p.people, "see server settings") {
        return denied;
    }
    Json(view(&app)).into_response()
}

/// `PUT /api/v1/settings/server`
#[utoipa::path(
    put,
    operation_id = "server_settings_update",
    path = "/api/v1/settings/server",
    tag = "system",
    request_body = delune_core::api::ServerSettingsUpdate,
    responses(
        (status = 200, description = "OK", body = delune_core::api::ServerSettings),
        (status = 400, description = "Not an address, or days out of range", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 409, description = "Set by DELUNE_PUBLIC_URL", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(update): Json<ServerSettingsUpdate>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change settings") {
        return denied;
    }
    let before = app.server_settings.get();
    let mut saved = before.clone();
    if let Some(url) = &update.public_url {
        if app.public_url.is_some() {
            return error(StatusCode::CONFLICT, "locked", "DELUNE_PUBLIC_URL sets this address.");
        }
        match address(url, false, true) {
            Ok(url) => saved.public_url = url,
            Err(message) => return error(StatusCode::BAD_REQUEST, "bad-address", message),
        }
    }
    if let Some(url) = &update.navidrome_url {
        match address(url, false, false) {
            Ok(url) => saved.navidrome_url = url,
            Err(message) => return error(StatusCode::BAD_REQUEST, "bad-address", message),
        }
    }
    if let Some(url) = &update.ios_app_url {
        match address(url, true, false) {
            Ok(url) => saved.ios_app_url = url,
            Err(message) => return error(StatusCode::BAD_REQUEST, "bad-address", message),
        }
    }
    if let Some(days) = update.trash_days {
        if !TRASH_DAYS_RANGE.contains(&days) {
            return error(StatusCode::BAD_REQUEST, "bad-days", "Pick between 1 and 365 days.");
        }
        saved.trash_days = days;
    }
    crate::audit::settings_changed(&user.username, "server", &before, &saved);
    app.server_settings.set(saved);
    crate::events::changed(&app, crate::events::Topic::Settings);
    Json(view(&app)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_plain_web_addresses() {
        assert_eq!(
            address(" https://delune.example.com/ ", false, true),
            Ok(Some("https://delune.example.com".into()))
        );
        assert_eq!(address("", false, true), Ok(None), "empty clears");
        assert!(address("https://delune.example.com/x", false, true).is_err(), "just the address");
        assert!(address("https://user:pw@delune.example.com", false, true).is_err());
        assert!(address("javascript:alert(1)", false, false).is_err());
        assert!(address("ftp://x.example", false, false).is_err());
        assert_eq!(
            address("http://10.0.0.2:4533/navidrome/", false, false),
            Ok(Some("http://10.0.0.2:4533/navidrome".into()))
        );
        assert!(address("http://testflight.apple.com/join/abc", true, false).is_err(), "app links are https");
        assert!(address("https://testflight.apple.com/join/abc", true, false).is_ok());
    }
}
