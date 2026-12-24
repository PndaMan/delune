//! A weekly digest: for people who want fewer notifications.
//!
//! With it on, the things that need you (an album ready, a download that gave up, a
//! request to decide) still arrive straight away; everything else (albums added, new
//! releases, requests answered) stays in delune's inbox and goes out once a week, on
//! Sunday evening, as one notification on every channel the person set up.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{Json, extract::State};
use delune_core::api::{Notification, NotificationKind};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

const WEEK: u64 = 7 * 24 * 3600;
/// Local time the digest goes out: Sunday, from 18:00.
const HOUR: i8 = 18;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Prefs {
    weekly: bool,
    /// When the last digest went out (or when it was switched on).
    last_sent: u64,
}

/// Whether someone gets the weekly digest.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DigestSettings {
    pub weekly: bool,
}

#[derive(Debug, Default)]
pub struct Digests {
    store: Option<Arc<Database>>,
    prefs: Mutex<BTreeMap<String, Prefs>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Digests {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        Self { store: Some(db.clone()), prefs: Mutex::new(db.load("digests").unwrap_or_default()) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Prefs>> {
        self.prefs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, prefs: &BTreeMap<String, Prefs>) {
        if let Some(db) = &self.store {
            db.save("digests", prefs);
        }
    }

    /// Whether `username` gets this kind in the digest instead of straight away.
    #[must_use]
    pub fn holds(&self, username: &str, kind: Option<NotificationKind>) -> bool {
        let Some(kind) = kind else { return false };
        quiet(kind) && self.lock().get(username).is_some_and(|p| p.weekly)
    }

    fn set(&self, username: &str, weekly: bool, at: u64) {
        let mut all = self.lock();
        let prefs = all.entry(username.to_owned()).or_default();
        if weekly && !prefs.weekly {
            // Start counting from now, so switching it on doesn't send last month at once.
            prefs.last_sent = at;
        }
        prefs.weekly = weekly;
        all.retain(|_, p| p.weekly);
        self.save(&all);
    }

    fn due(&self, at: u64, sunday_evening: bool) -> Vec<(String, u64)> {
        if !sunday_evening {
            return Vec::new();
        }
        self.lock()
            .iter()
            .filter(|(_, p)| p.weekly && at.saturating_sub(p.last_sent) >= WEEK - 12 * 3600)
            .map(|(name, p)| (name.clone(), p.last_sent))
            .collect()
    }

    fn sent(&self, username: &str, at: u64) {
        let mut all = self.lock();
        if let Some(p) = all.get_mut(username) {
            p.last_sent = at;
        }
        self.save(&all);
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// "Kid A, Amnesiac and 3 more"
fn names(titles: &[&str]) -> String {
    match titles {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// What a weekly digest holds back: everything not worth a push, and new releases, which push
/// only for people who haven't asked for the week in one go.
fn quiet(kind: NotificationKind) -> bool {
    kind == NotificationKind::NewRelease || !crate::apns::worth_pushing(Some(kind))
}

/// The digest for what happened since `since`, or nothing when it was a quiet week.
fn compose(items: &[Notification], since: u64) -> Option<(String, String)> {
    let held: Vec<&Notification> = items.iter().filter(|n| n.at > since && quiet(n.kind)).collect();
    if held.is_empty() {
        return None;
    }
    let of = |kind: NotificationKind| -> Vec<&str> {
        held.iter().filter(|n| n.kind == kind).map(|n| n.title.as_str()).collect()
    };
    let added = of(NotificationKind::Imported);
    let releases = of(NotificationKind::NewRelease);
    let answered = held
        .iter()
        .filter(|n| matches!(n.kind, NotificationKind::RequestApproved | NotificationKind::RequestDeclined))
        .count();

    // One short line: the albums by name, everything else by count.
    let mut lines = Vec::new();
    if !added.is_empty() {
        lines.push(names(&added));
    }
    if !releases.is_empty() {
        lines.push(plural(releases.len(), "new release", "new releases"));
    }
    if answered > 0 {
        lines.push(plural(answered, "request reply", "request replies"));
    }
    let title = match (added.len(), releases.len()) {
        (0, 0) => "Your week in delune".to_owned(),
        (0, r) => format!("{} this week", plural(r, "new release", "new releases")),
        (a, _) => format!("{} added this week", plural(a, "album", "albums")),
    };
    Some((title, crate::notifications::fit(lines.join(", "), crate::notifications::DETAIL_CHARS)))
}

fn sunday_evening() -> bool {
    let local = jiff::ZonedDateTime::now();
    local.weekday() == jiff::civil::Weekday::Sunday && local.hour() >= HOUR
}

/// Check every quarter of an hour whether anyone's digest is due. Call once at startup.
pub fn start(app: &AppState) {
    let app = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(15 * 60));
        loop {
            every.tick().await;
            let at = now();
            for (username, since) in app.digests.due(at, sunday_evening()) {
                let items = app.notifications.inbox(&username).items;
                if let Some((title, detail)) = compose(&items, since) {
                    app.alerts.send_digest(&username, title, detail);
                }
                app.digests.sent(&username, at);
            }
        }
    });
}

/// `GET /api/v1/notifications/digest`
#[utoipa::path(
    get,
    operation_id = "digest_settings",
    path = "/api/v1/notifications/digest",
    tag = "notifications",
    responses(
        (status = 200, description = "OK", body = DigestSettings),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn settings(State(app): State<AppState>, user: CurrentUser) -> Json<DigestSettings> {
    let weekly = app.digests.lock().get(&user.username).is_some_and(|p| p.weekly);
    Json(DigestSettings { weekly })
}

/// `PUT /api/v1/notifications/digest`
#[utoipa::path(
    put,
    operation_id = "digest_update",
    path = "/api/v1/notifications/digest",
    tag = "notifications",
    request_body = DigestSettings,
    responses(
        (status = 200, description = "Saved", body = DigestSettings),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn update(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(body): Json<DigestSettings>,
) -> Json<DigestSettings> {
    app.digests.set(&user.username, body.weekly, now());
    Json(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(kind: NotificationKind, title: &str, at: u64) -> Notification {
        Notification {
            id: "n".into(),
            kind,
            at,
            title: title.into(),
            detail: None,
            link: None,
            read: false,
            artist: None,
            album: None,
            cover: None,
            actor: None,
            actor_avatar: None,
            hunt: None,
            pick: None,
        }
    }

    #[test]
    fn only_the_quiet_kinds_are_held_and_only_when_on() {
        let digests = Digests::default();
        assert!(!digests.holds("sam", Some(NotificationKind::Imported)));
        digests.set("sam", true, 1_000);
        assert!(digests.holds("sam", Some(NotificationKind::Imported)));
        assert!(digests.holds("sam", Some(NotificationKind::NewRelease)));
        assert!(!digests.holds("sam", Some(NotificationKind::ReviewReady)), "needs you: straight away");
        assert!(!digests.holds("sam", Some(NotificationKind::ServerProblem)), "outages: straight away");
        assert!(!digests.holds("sam", None), "tests always go");
        assert!(!digests.holds("alex", Some(NotificationKind::Imported)));
    }

    #[test]
    fn digests_are_weekly_and_start_counting_when_switched_on() {
        let digests = Digests::default();
        digests.set("sam", true, 1_000);
        assert!(digests.due(1_000 + WEEK, false).is_empty(), "only on Sunday evening");
        assert!(digests.due(1_000 + 3600, true).is_empty(), "not an hour after switching on");
        assert_eq!(digests.due(1_000 + WEEK, true), vec![("sam".to_owned(), 1_000)]);
        digests.sent("sam", 1_000 + WEEK);
        assert!(digests.due(1_000 + WEEK + 3600, true).is_empty(), "once a week");
        digests.set("sam", false, 0);
        assert!(digests.due(1_000 + 3 * WEEK, true).is_empty());
    }

    #[test]
    fn the_digest_fits_one_line() {
        let items = vec![
            note(NotificationKind::Imported, "Kid A", 20),
            note(NotificationKind::Imported, "Amnesiac", 21),
            note(NotificationKind::Imported, "Hail to the Thief", 22),
            note(NotificationKind::NewRelease, "Burial: Dreamfear", 23),
            note(NotificationKind::ReviewReady, "Untrue is ready", 24),
            note(NotificationKind::RequestApproved, "Approved", 25),
            note(NotificationKind::Imported, "Old news", 5),
        ];
        let (title, detail) = compose(&items, 10).unwrap();
        assert_eq!(title, "3 albums added this week");
        assert_eq!(detail, "Kid A, Amnesiac and 1 more, 1 new release, 1 request reply");
        assert!(compose(&items, 100).is_none(), "a quiet week sends nothing");
    }
}
