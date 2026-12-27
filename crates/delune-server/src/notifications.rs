//! Per-person notifications: requests decided, downloads ready for review or failed,
//! albums added to the library, and (for people who manage delune) new requests.
//!
//! Kept in `<data dir>/notifications.json`, newest first, at most
//! a hundred per person. Every change to an inbox is announced on `/api/v1/events`
//! (topic `notifications`), so clients' unread counts follow at once.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{DownloadJob, JobStatus, Notification, NotificationKind, Notifications};
use serde::Deserialize;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::store::Database;

/// Notifications kept per person.
const KEEP: usize = 100;
/// The most of a title an iPhone lock screen shows without cutting it off.
pub const TITLE_CHARS: usize = 30;
/// The most of a body that fits one line there.
pub const DETAIL_CHARS: usize = 60;

/// `text` in at most `max` characters: whole words where it can, then "…".
#[must_use]
pub fn fit(text: impl Into<String>, max: usize) -> String {
    let text = text.into();
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        return if trimmed.len() == text.len() { text } else { trimmed.to_owned() };
    }
    let text = trimmed;
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    // Back up to the last space, unless that throws away most of it.
    let kept = match cut.rfind(' ') {
        Some(space) if space >= cut.len() / 2 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", kept.trim_end_matches([' ', ',', '.', ':', '-']))
}

#[derive(Debug, Default)]
pub struct Notifier {
    store: Option<Arc<Database>>,
    inboxes: Mutex<BTreeMap<String, Vec<Notification>>>,
    counter: Mutex<u64>,
    /// Sends each notification on to push, ntfy and Discord.
    forward: std::sync::OnceLock<Arc<crate::alerts::Alerts>>,
    /// Where inbox changes are announced to clients.
    changes: std::sync::OnceLock<Arc<crate::events::Changes>>,
}

/// What a notification is about, beyond its words.
#[derive(Debug, Default, Clone)]
pub struct About {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<String>,
    /// The username of whoever did it.
    pub actor: Option<String>,
    /// The album hunt it's about.
    pub hunt: Option<String>,
    /// The Explore pick it's about, for a Get best copy button.
    pub pick: Option<String>,
}

impl About {
    #[must_use]
    pub fn album(artist: Option<&str>, album: &str) -> Self {
        Self { artist: artist.map(str::to_owned), album: Some(album.to_owned()), ..Self::default() }
    }

    #[must_use]
    pub fn cover(mut self, cover: Option<&str>) -> Self {
        self.cover = cover.map(str::to_owned);
        self
    }

    #[must_use]
    pub fn pick(mut self, id: &str) -> Self {
        self.pick = Some(id.to_owned());
        self
    }

    #[must_use]
    pub fn by(mut self, actor: &str) -> Self {
        self.actor = Some(actor.to_owned());
        self
    }

    #[must_use]
    pub fn hunt(mut self, id: &str) -> Self {
        self.hunt = Some(id.to_owned());
        self
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Notifier {
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let inboxes = db.load("notifications").unwrap_or_default();
        Self {
            store: Some(db.clone()),
            inboxes: Mutex::new(inboxes),
            counter: Mutex::default(),
            forward: std::sync::OnceLock::new(),
            changes: std::sync::OnceLock::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<Notification>>> {
        self.inboxes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep the inboxes, and tell clients they changed.
    fn save(&self, inboxes: &BTreeMap<String, Vec<Notification>>) {
        if let Some(db) = &self.store {
            db.save("notifications", inboxes);
        }
        if let Some(changes) = self.changes.get() {
            changes.send(crate::events::Topic::Notifications);
        }
    }

    /// Announce every change on `changes` from now on.
    pub(crate) fn announce_on(&self, changes: Arc<crate::events::Changes>) {
        let _ = self.changes.set(changes);
    }

    /// Tell `username` about something, here and on their other channels.
    pub fn notify(&self, username: &str, kind: NotificationKind, title: String, detail: Option<String>, link: &str) {
        self.add(username, kind, title, detail, link, About::default(), true);
    }

    /// [`Self::notify`], saying which album it's about and who did it, so clients can show
    /// the cover or the person's picture.
    pub fn notify_about(
        &self,
        username: &str,
        kind: NotificationKind,
        title: String,
        detail: Option<String>,
        link: &str,
        about: About,
    ) {
        self.add(username, kind, title, detail, link, about, true);
    }

    /// Put something in `username`'s inbox only: for parts of something bigger that
    /// gets its own notification (one album of a playlist).
    pub fn record(
        &self,
        username: &str,
        kind: NotificationKind,
        title: String,
        detail: Option<String>,
        link: &str,
        about: About,
    ) {
        self.add(username, kind, title, detail, link, about, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &self,
        username: &str,
        kind: NotificationKind,
        title: String,
        detail: Option<String>,
        link: &str,
        about: About,
        forward: bool,
    ) {
        let id = {
            let mut counter = self.counter.lock().unwrap_or_else(PoisonError::into_inner);
            *counter += 1;
            format!("n{:x}{:04x}", now(), *counter & 0xffff)
        };
        let notification = Notification {
            id,
            kind,
            at: now(),
            title: fit(title, TITLE_CHARS),
            detail: detail.map(|d| fit(d, DETAIL_CHARS)).filter(|d| !d.is_empty()),
            link: Some(link.to_owned()),
            read: false,
            artist: about.artist,
            album: about.album,
            cover: about.cover,
            actor: about.actor,
            actor_avatar: None,
            hunt: about.hunt,
            pick: about.pick,
        };
        if forward && let Some(alerts) = self.forward.get() {
            alerts.send(username, &notification);
        }
        let mut inboxes = self.lock();
        let inbox = inboxes.entry(username.to_owned()).or_default();
        inbox.insert(0, notification);
        inbox.truncate(KEEP);
        self.save(&inboxes);
    }

    #[must_use]
    pub fn inbox(&self, username: &str) -> Notifications {
        let inboxes = self.lock();
        let items = inboxes.get(username).cloned().unwrap_or_default();
        let unread = u32::try_from(items.iter().filter(|n| !n.read).count()).unwrap_or(u32::MAX);
        Notifications { unread, items }
    }

    fn mark_read(&self, username: &str, ids: Option<&[String]>) {
        let mut inboxes = self.lock();
        if let Some(inbox) = inboxes.get_mut(username) {
            for n in inbox.iter_mut().filter(|n| ids.is_none_or(|ids| ids.contains(&n.id))) {
                n.read = true;
            }
        }
        self.save(&inboxes);
    }

    /// Remove one of `username`'s notifications. Nobody else's inbox is touched, whatever the id.
    fn remove(&self, username: &str, id: &str) -> bool {
        let mut inboxes = self.lock();
        let Some(inbox) = inboxes.get_mut(username) else { return false };
        let before = inbox.len();
        inbox.retain(|n| n.id != id);
        let removed = inbox.len() != before;
        if removed {
            self.save(&inboxes);
        }
        removed
    }

    fn clear(&self, username: &str) {
        let mut inboxes = self.lock();
        inboxes.remove(username);
        self.save(&inboxes);
    }
}

/// Follow download status changes for as long as the server runs. Call once at startup,
/// before jobs resume.
pub fn start(app: &AppState) {
    let _ = app.notifications.forward.set(app.alerts.clone());
    app.notifications.announce_on(app.changes.clone());
    let mut changes = app.downloads.status_changes();
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            match changes.recv().await {
                Ok((job, before)) => {
                    job_changed(&app, &job, before);
                    crate::requests::job_changed(&app, &job);
                    crate::wishlist::job_changed(&app, &job);
                    crate::hunts::job_changed(&app, &job);
                    // A notification it led to announces itself.
                    crate::events::changed(&app, crate::events::Topic::Downloads);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "missed some download status changes");
                    // Album hunts catch up from their downloads as they are now.
                    crate::hunts::reconcile(&app);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// A download changed status: tell whoever it was for when it's ready or failed.
pub fn job_changed(app: &AppState, job: &DownloadJob, before: JobStatus) {
    let Some(owner) = job.requested_by.as_deref() else { return };
    // An album hunt speaks for its own downloads: a failed copy is quietly replaced,
    // and it says "ready" only once the album has passed its check.
    if job.hunt_id.is_some() {
        return;
    }
    let name = job.title.clone();
    let about = || About::album(job.parent.as_deref(), &job.title);
    match (before, job.status) {
        (JobStatus::Queued | JobStatus::Downloading, JobStatus::Ready) => app.notifications.notify_about(
            owner,
            NotificationKind::ReviewReady,
            name,
            Some("Downloaded, ready for review".to_owned()),
            "/review",
            about(),
        ),
        // Failing again after resuming by itself isn't news: they heard the first time.
        (JobStatus::Queued | JobStatus::Downloading, JobStatus::Failed)
            if !app.self_heal.resumed_before(app, &job.id) =>
        {
            app.notifications.notify_about(
                owner,
                NotificationKind::DownloadFailed,
                name,
                Some("Download failed".to_owned()),
                "/downloads",
                about(),
            );
        }
        _ => {}
    }
}

/// `GET /api/v1/notifications`
#[utoipa::path(
    get,
    operation_id = "notifications_list",
    path = "/api/v1/notifications",
    tag = "notifications",
    params(("since" = Option<u64>, Query, description = "Only notifications after this (Unix seconds); `unread` still counts them all")),
    responses(
        (status = 200, description = "OK", body = delune_core::api::Notifications),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser, Query(query): Query<Since>) -> Json<Notifications> {
    let mut inbox = inbox(&app, &user.username);
    if let Some(since) = query.since {
        inbox.items.retain(|n| n.at > since);
    }
    Json(inbox)
}

#[derive(Debug, Default, Deserialize)]
pub struct Since {
    /// Only notifications after this, for clients that check in the background.
    #[serde(default)]
    since: Option<u64>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct MarkRead {
    /// Which to mark; all of them when missing.
    #[serde(default)]
    ids: Option<Vec<String>>,
}

/// `POST /api/v1/notifications/read`
#[utoipa::path(
    post,
    operation_id = "notifications_read",
    path = "/api/v1/notifications/read",
    tag = "notifications",
    request_body = MarkRead,
    responses(
        (status = 200, description = "OK", body = delune_core::api::Notifications),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn read(State(app): State<AppState>, user: CurrentUser, Json(body): Json<MarkRead>) -> Json<Notifications> {
    app.notifications.mark_read(&user.username, body.ids.as_deref());
    crate::events::changed(&app, crate::events::Topic::Notifications);
    Json(inbox(&app, &user.username))
}

/// `username`'s inbox, with the current version of each actor's picture.
fn inbox(app: &AppState, username: &str) -> Notifications {
    let mut inbox = app.notifications.inbox(username);
    for n in &mut inbox.items {
        n.actor_avatar = n.actor.as_deref().and_then(|actor| app.accounts.avatar_version(actor));
    }
    inbox
}

/// `DELETE /api/v1/notifications/{id}`: one of your own notifications, gone.
#[utoipa::path(
    delete,
    operation_id = "notifications_remove",
    path = "/api/v1/notifications/{id}",
    tag = "notifications",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "What's left", body = delune_core::api::Notifications),
        (status = 404, description = "Not in your inbox", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if !app.notifications.remove(&user.username, &id) {
        return (
            StatusCode::NOT_FOUND,
            Json(delune_core::api::ApiError::new("no-such-notification", "That notification is already gone.")),
        )
            .into_response();
    }
    crate::events::changed(&app, crate::events::Topic::Notifications);
    Json(inbox(&app, &user.username)).into_response()
}

/// `DELETE /api/v1/notifications`
#[utoipa::path(
    delete,
    operation_id = "notifications_clear",
    path = "/api/v1/notifications",
    tag = "notifications",
    responses(
        (status = 204, description = "Done"),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn clear(State(app): State<AppState>, user: CurrentUser) -> Response {
    app.notifications.clear(&user.username);
    crate::events::changed(&app, crate::events::Topic::Notifications);
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inboxes_are_per_person_capped_and_marked_read() {
        let notifier = Notifier::default();
        for i in 0..(KEEP + 5) {
            notifier.notify("sam", NotificationKind::ReviewReady, format!("album {i}"), None, "/review");
        }
        notifier.notify("alex", NotificationKind::RequestNew, "hello".into(), None, "/downloads");

        let sam = notifier.inbox("sam");
        assert_eq!((sam.items.len(), sam.unread), (KEEP, u32::try_from(KEEP).unwrap()));
        assert_eq!(sam.items[0].title, format!("album {}", KEEP + 4), "newest first");

        let first = sam.items[0].id.clone();
        notifier.mark_read("sam", Some(std::slice::from_ref(&first)));
        assert_eq!(notifier.inbox("sam").unread, u32::try_from(KEEP).unwrap() - 1);
        notifier.mark_read("sam", None);
        assert_eq!(notifier.inbox("sam").unread, 0);
        assert_eq!(notifier.inbox("alex").unread, 1);

        notifier.clear("sam");
        assert!(notifier.inbox("sam").items.is_empty());
    }

    #[test]
    fn long_names_are_trimmed_to_fit_a_lock_screen() {
        assert_eq!(fit("Untrue", TITLE_CHARS), "Untrue");
        let long = "The Rise and Fall of Ziggy Stardust and the Spiders from Mars";
        let title = fit(long, TITLE_CHARS);
        assert!(title.chars().count() <= TITLE_CHARS, "{title}");
        assert_eq!(title, "The Rise and Fall of Ziggy…");
        assert_eq!(fit("Supercalifragilisticexpialidocious-and-more-and-more", 12), "Supercalifr…");

        let notifier = Notifier::default();
        notifier.notify("sam", NotificationKind::ReviewReady, long.into(), Some(long.repeat(2)), "/review");
        let note = &notifier.inbox("sam").items[0];
        assert!(note.title.chars().count() <= TITLE_CHARS);
        assert!(note.detail.as_ref().unwrap().chars().count() <= DETAIL_CHARS);
    }

    #[test]
    fn removing_one_touches_only_your_own_inbox() {
        let notifier = Notifier::default();
        notifier.notify("sam", NotificationKind::ReviewReady, "Punisher".into(), None, "/review");
        notifier.notify_about(
            "alex",
            NotificationKind::RequestNew,
            "sam asked for Untrue".into(),
            None,
            "/downloads",
            About::album(Some("Burial"), "Untrue").by("sam"),
        );
        let sams = notifier.inbox("sam").items[0].id.clone();
        let alexs = notifier.inbox("alex").items[0].clone();
        assert_eq!(alexs.actor.as_deref(), Some("sam"));
        assert_eq!((alexs.artist.as_deref(), alexs.album.as_deref()), (Some("Burial"), Some("Untrue")));

        assert!(!notifier.remove("alex", &sams), "someone else's id does nothing");
        assert_eq!(notifier.inbox("sam").items.len(), 1);
        assert!(!notifier.remove("nobody", &sams));

        assert!(notifier.remove("sam", &sams));
        assert!(notifier.inbox("sam").items.is_empty());
        assert!(!notifier.remove("sam", &sams), "already gone");
        assert_eq!(notifier.inbox("alex").items.len(), 1);
    }

    #[test]
    fn older_notifications_without_the_new_fields_still_load() {
        let old = r#"{"id":"n1","kind":"imported","at":1,"title":"Kid A","detail":null,"link":"/review","read":true}"#;
        let n: Notification = serde_json::from_str(old).unwrap();
        assert_eq!((n.album, n.actor, n.actor_avatar), (None, None, None));
    }

    /// Whatever changes an inbox (a watchdog, a hunt, a request, someone reading),
    /// every client's count follows without that code remembering to say so: it all
    /// goes through `save`.
    #[test]
    fn every_inbox_change_is_announced() {
        use crate::events::{Changes, Topic};
        let notifier = Notifier::default();
        let changes = Arc::new(Changes::default());
        let mut heard = changes.subscribe();
        notifier.announce_on(changes);

        notifier.notify("sam", NotificationKind::ReviewReady, "album".into(), None, "/review");
        assert_eq!(heard.try_recv().unwrap(), Topic::Notifications, "a new one");
        notifier.mark_read("sam", None);
        assert_eq!(heard.try_recv().unwrap(), Topic::Notifications, "read");
        notifier.clear("sam");
        assert_eq!(heard.try_recv().unwrap(), Topic::Notifications, "cleared");
        assert!(heard.try_recv().is_err());
    }
}
