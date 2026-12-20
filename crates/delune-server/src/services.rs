//! Every outside service delune talks to, and whether it's working: Navidrome,
//! Soulseek, MusicBrainz and Deezer always, the rest when they're set up.
//!
//! `GET /api/v1/services` answers from what the background check last found, so it's
//! instant; `POST /api/v1/services/{id}/test` checks one now. ntfy and Discord are each
//! person's own, so they show the caller's, judged by the last message sent there; a
//! test sends one. Nothing here ever carries an address, key or token: reasons are
//! short phrases delune writes, never a request's error text.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{AlertTestResult, ApiError, ServiceState, ServiceStatus, SoulseekState};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::alerts::Channel;

/// How long a live check may take.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How often the background check looks again.
const REFRESH: Duration = Duration::from_secs(5 * 60);
/// Ticketmaster allows so many lookups a day, so it's checked less often.
const TICKETMASTER_REFRESH: Duration = Duration::from_secs(60 * 60);
/// The longest reason shown.
const REASON_CHARS: usize = 90;

/// Every service, in the order the page lists them.
const ALL: [(&str, &str); 13] = [
    ("navidrome", "Navidrome"),
    ("soulseek", "Soulseek"),
    ("musicbrainz", "MusicBrainz"),
    ("deezer", "Deezer"),
    ("lastfm", "Last.fm"),
    ("listenbrainz", "ListenBrainz"),
    ("bandcamp", "Bandcamp"),
    ("soundcloud", "SoundCloud"),
    ("ntfy", "ntfy"),
    ("discord", "Discord"),
    ("apns", "iPhone push"),
    ("ticketmaster", "Ticketmaster"),
    ("external", "Fetch command"),
];

/// Listed whether or not they're set up.
const ALWAYS: [&str; 4] = ["navidrome", "soulseek", "musicbrainz", "deezer"];

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A request that failed, in a few words, without its address.
pub(crate) fn http_reason(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "Didn't answer in time".into()
    } else if error.is_connect() {
        "Couldn't connect".into()
    } else if let Some(status) = error.status() {
        format!("Answered {}", status.as_u16())
    } else {
        "The request failed".into()
    }
}

/// `reason` cut to one short line.
fn short(reason: &str) -> String {
    let line = reason.lines().next().unwrap_or_default().trim();
    if line.chars().count() <= REASON_CHARS {
        return line.to_owned();
    }
    let mut cut: String = line.chars().take(REASON_CHARS - 1).collect();
    cut.push('…');
    cut
}

#[derive(Debug, Clone)]
struct Found {
    failing: Option<String>,
    at: u64,
    /// When it was found, for spacing out background checks.
    when: Instant,
}

/// What each service's last check found, by id (`ntfy:<username>` for someone's own).
#[derive(Debug, Default)]
pub struct ServiceStatuses {
    found: Mutex<HashMap<String, Found>>,
}

impl ServiceStatuses {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Found>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record(&self, key: &str, outcome: &Result<Option<String>, String>) {
        let failing = outcome.as_ref().err().map(|r| short(r));
        self.lock().insert(key.to_owned(), Found { failing, at: now(), when: Instant::now() });
    }

    fn get(&self, key: &str) -> Option<Found> {
        self.lock().get(key).cloned()
    }

    /// Note how a message to `username`'s ntfy or Discord went.
    pub(crate) fn delivered(&self, username: &str, id: &str, result: &AlertTestResult) {
        let outcome = if result.ok { Ok(None) } else { Err(result.message.clone()) };
        self.record(&format!("{id}:{username}"), &outcome);
    }
}

/// Whether `id` is set up, as far as `username` is concerned.
fn configured(app: &AppState, id: &str, username: &str) -> bool {
    match id {
        "navidrome" => app.navidrome.is_some(),
        "soulseek" => app.soulseek.is_some(),
        "musicbrainz" | "deezer" => true,
        "lastfm" => app.lastfm.enabled(),
        "listenbrainz" => crate::listenbrainz::anyone_linked(app),
        "bandcamp" => app.bandcamp.anyone_linked(),
        "soundcloud" => app.soundcloud.anyone_follows(),
        "ntfy" => crate::alerts::has_channel(app, username, Channel::Ntfy),
        "discord" => crate::alerts::has_channel(app, username, Channel::Discord),
        "apns" => app.alerts.apns.configured(),
        "ticketmaster" => app.watch.ticketmaster.is_some(),
        "external" => {
            let settings = app.external.settings();
            settings.enabled && !settings.program.trim().is_empty()
        }
        _ => false,
    }
}

/// Each person's own: their channel, keyed by who they are.
fn key(id: &str, username: &str) -> String {
    if matches!(id, "ntfy" | "discord") { format!("{id}:{username}") } else { id.to_owned() }
}

/// The name shown: the fetch command goes by its program's name.
fn name(app: &AppState, id: &str, fallback: &str) -> String {
    if id == "external" {
        let program = app.external.settings().program;
        let base = std::path::Path::new(program.trim()).file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !base.is_empty() {
            return base.to_owned();
        }
    }
    fallback.to_owned()
}

/// Whether `program` is a file delune could run.
fn findable(program: &str) -> bool {
    let program = std::path::Path::new(program.trim());
    if program.components().count() > 1 {
        return program.is_file();
    }
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// Check `id` now: `Ok` with anything worth saying, or why it isn't working.
async fn check(app: &AppState, id: &str, username: &str) -> Result<Option<String>, String> {
    match id {
        "navidrome" => {
            let client = app.navidrome.as_ref().ok_or("Not set up")?;
            match client.ping().await {
                Ok(info) => Ok(info.server_version.map(|v| format!("Version {v}"))),
                Err(e) if e.is_bad_credentials() => Err("Navidrome refused the username or password".into()),
                Err(delune_navidrome::Error::Http(e)) => Err(http_reason(&e)),
                Err(delune_navidrome::Error::Api { code, .. }) => Err(format!("Navidrome said no (error {code})")),
                Err(_) => Err("Navidrome's answer wasn't what delune expected".into()),
            }
        }
        "soulseek" => soulseek_now(app),
        "musicbrainz" => app
            .explore
            .services
            .musicbrainz_json("/ws/2/artist", &[("query", "artist:radiohead"), ("fmt", "json"), ("limit", "1")])
            .await
            .map(|_| None)
            .map_err(|_| "MusicBrainz didn't answer".into()),
        "deezer" => crate::music::deezer_at(app, &app.explore.services.endpoints.deezer, "/infos", &[])
            .await
            .map(|_| None)
            .map_err(|_| "Deezer didn't answer".into()),
        "lastfm" => app.lastfm.check().await.map(|()| None),
        "listenbrainz" => app
            .explore
            .services
            .listenbrainz_answers()
            .await
            .map(|()| None)
            .map_err(|_| "ListenBrainz didn't answer".into()),
        "bandcamp" => app.bandcamp.reachable().await.map(|()| None),
        "soundcloud" => app.soundcloud.reachable().await.map(|()| None),
        "ntfy" | "discord" => {
            let channel = if id == "ntfy" { Channel::Ntfy } else { Channel::Discord };
            let result = crate::alerts::test_channel(app, username, channel).await.ok_or("Not set up")?;
            if result.ok { Ok(Some("Sent a test message".into())) } else { Err(result.message) }
        }
        "apns" => app.alerts.apns.check(&app.music_http).await.map(|()| None),
        "ticketmaster" => app.watch.ticketmaster.as_ref().ok_or("Not set up")?.check().await.map(|()| None),
        "external" => {
            let program = app.external.settings().program;
            if findable(&program) {
                Ok(None)
            } else {
                Err(format!("{} isn't installed where delune can see it", name(app, id, "The program")))
            }
        }
        _ => Err("Not set up".into()),
    }
}

/// Check `id` now, within [`TIMEOUT`], and keep what it found.
async fn check_now(app: &AppState, id: &str, username: &str) -> Result<Option<String>, String> {
    let outcome = tokio::time::timeout(TIMEOUT, check(app, id, username))
        .await
        .unwrap_or_else(|_| Err("Didn't answer in time".into()));
    app.service_status.record(&key(id, username), &outcome);
    outcome
}

fn status(app: &AppState, id: &str, title: &str, username: &str) -> ServiceStatus {
    let mut status = ServiceStatus {
        id: id.to_owned(),
        name: name(app, id, title),
        state: ServiceState::NotSetUp,
        reason: None,
        checked_at: None,
    };
    if !configured(app, id, username) {
        return status;
    }
    // Soulseek's state is known without asking anyone.
    if id == "soulseek" {
        let outcome = soulseek_now(app);
        status.checked_at = Some(now());
        status.state = if outcome.is_ok() { ServiceState::Connected } else { ServiceState::Failing };
        status.reason = outcome.err().map(|r| short(&r));
        return status;
    }
    let found = app.service_status.get(&key(id, username));
    status.state = if found.as_ref().is_some_and(|f| f.failing.is_some()) {
        ServiceState::Failing
    } else {
        ServiceState::Connected
    };
    status.checked_at = found.as_ref().map(|f| f.at);
    status.reason = found.and_then(|f| f.failing);
    status
}

/// Soulseek's sign-in, read from the client as it is now.
fn soulseek_now(app: &AppState) -> Result<Option<String>, String> {
    let status = crate::soulseek_status_of(app);
    match status.state {
        SoulseekState::Online => Ok(status.username.map(|u| format!("Signed in as {u}"))),
        SoulseekState::NotConfigured => Err("Not set up".into()),
        SoulseekState::Connecting | SoulseekState::Reconnecting => {
            Err(status.message.unwrap_or_else(|| "Still connecting".into()))
        }
        SoulseekState::Stopped => Err(status.message.unwrap_or_else(|| "Stopped".into())),
    }
}

/// The services `username` sees: the main four, and the rest that are set up.
#[must_use]
pub fn list(app: &AppState, username: &str) -> Vec<ServiceStatus> {
    ALL.iter()
        .filter(|(id, _)| ALWAYS.contains(id) || configured(app, id, username))
        .map(|(id, title)| status(app, id, title, username))
        .collect()
}

/// Check every server-wide service that's due, all at once. ntfy and Discord are left
/// to the messages people get: checking them would mean sending one.
pub async fn refresh(app: &AppState) {
    let due: Vec<&str> = ALL
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !matches!(*id, "ntfy" | "discord" | "soulseek") && configured(app, id, ""))
        .filter(|id| {
            let every = if *id == "ticketmaster" { TICKETMASTER_REFRESH } else { REFRESH };
            app.service_status.get(id).is_none_or(|f| f.when.elapsed() >= every.saturating_sub(Duration::from_secs(5)))
        })
        .collect();
    futures_util::future::join_all(due.into_iter().map(|id| check_now(app, id, ""))).await;
}

/// Keep the statuses fresh in the background. Call once at startup.
pub fn start(app: &AppState) {
    let app = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(REFRESH);
        loop {
            every.tick().await;
            refresh(&app).await;
        }
    });
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// `GET /api/v1/services`
#[utoipa::path(
    get,
    operation_id = "services",
    path = "/api/v1/services",
    tag = "server",
    responses(
        (status = 200, description = "Each service, as last checked", body = Vec<delune_core::api::ServiceStatus>),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn services(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "see services") {
        return denied;
    }
    Json(list(&app, &user.username)).into_response()
}

/// `POST /api/v1/services/{id}/test`: check one service now.
#[utoipa::path(
    post,
    operation_id = "test_service",
    path = "/api/v1/services/{id}/test",
    tag = "server",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "What the check found", body = delune_core::api::ServiceStatus),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "No such service", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn test(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "test services") {
        return denied;
    }
    let Some((id, title)) = ALL.iter().find(|(known, _)| *known == id) else {
        return error(StatusCode::NOT_FOUND, "no-such-service", "There's no such service.");
    };
    let mut status = ServiceStatus {
        id: (*id).to_owned(),
        name: name(&app, id, title),
        state: ServiceState::NotSetUp,
        reason: None,
        checked_at: Some(now()),
    };
    if !configured(&app, id, &user.username) {
        return Json(status).into_response();
    }
    match check_now(&app, id, &user.username).await {
        Ok(said) => {
            status.state = ServiceState::Connected;
            status.reason = Some(short(&said.unwrap_or_else(|| "Working".into())));
        }
        Err(reason) => {
            status.state = ServiceState::Failing;
            status.reason = Some(short(&reason));
        }
    }
    Json(status).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_one_short_line() {
        assert_eq!(short("Couldn't connect\nmore"), "Couldn't connect");
        let long = "x".repeat(200);
        assert_eq!(short(&long).chars().count(), REASON_CHARS);
    }

    #[test]
    fn a_program_is_found_on_the_path() {
        assert!(findable("sh"));
        assert!(!findable("delune-not-a-program"));
        assert!(!findable("/nowhere/delune-not-a-program"));
    }
}
