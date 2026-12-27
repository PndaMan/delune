//! Telling clients what changed, as it changes.
//!
//! The web UI keeps a stream open to `/api/v1/events`. Whenever something it shows
//! changes — a download moves on, a request is decided, settings are saved — the
//! server names the topic and the client refreshes just that. Without this the UI
//! only caught up on its next poll, which is why things used to need a page refresh.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    extract::State,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};

use crate::AppState;
use crate::accounts::CurrentUser;

/// What changed. Each matches what the web UI keeps under that name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[derive(utoipa::ToSchema)]
pub enum Topic {
    Downloads,
    Requests,
    Notifications,
    Wishlist,
    Follows,
    Sharing,
    People,
    Naming,
    Session,
    Soulseek,
    Chat,
    Favourites,
    Bandcamp,
    Soundcloud,
    Automation,
    ImportOptions,
    External,
    /// Integrations: their logins' state and order.
    Integrations,
    /// Album hunts.
    Hunts,
    /// Someone's Explore picks.
    Explore,
    /// Download progress: only the download list needs refreshing.
    Progress,
    /// Server-wide settings: addresses and the trash.
    Settings,
    /// Someone's diary or ratings.
    Diary,
    /// Someone's saved playlists, or which of their songs the library has.
    Playlists,
    /// A library check (Library check, Tags and covers, Split albums) finished.
    Library,
}

impl Topic {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Requests => "requests",
            Self::Notifications => "notifications",
            Self::Wishlist => "wishlist",
            Self::Follows => "follows",
            Self::Sharing => "sharing",
            Self::People => "people",
            Self::Naming => "naming",
            Self::Session => "session",
            Self::Soulseek => "soulseek",
            Self::Chat => "chat",
            Self::Favourites => "favourites",
            Self::Bandcamp => "bandcamp",
            Self::Soundcloud => "soundcloud",
            Self::Automation => "automation",
            Self::ImportOptions => "import-options",
            Self::External => "external",
            Self::Integrations => "integrations",
            Self::Hunts => "hunts",
            Self::Explore => "explore",
            Self::Progress => "progress",
            Self::Settings => "settings",
            Self::Diary => "diary",
            Self::Playlists => "playlists",
            Self::Library => "library",
        }
    }
}

/// Everyone listening for changes.
#[derive(Debug)]
pub struct Changes(broadcast::Sender<Topic>);

impl Default for Changes {
    fn default() -> Self {
        Self(broadcast::channel(256).0)
    }
}

impl Changes {
    /// Say that `topic` changed. Cheap, and fine to call when nobody is listening.
    pub fn send(&self, topic: Topic) {
        let _ = self.0.send(topic);
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Topic> {
        self.0.subscribe()
    }
}

/// Note a change for every client watching.
pub fn changed(app: &AppState, topic: Topic) {
    app.changes.send(topic);
}

/// How often a busy source (a chat room in full flow) may say it changed.
const CHAT_AT_MOST_EVERY: Duration = Duration::from_secs(1);

/// Hook up the changes no handler makes: Soulseek's connection coming and going, and
/// chat lines arriving. Call once at startup.
pub fn start(app: &AppState) {
    if let Some(client) = &app.soulseek {
        follow(app.changes.clone(), client.state(), Topic::Soulseek);
    }
    relay(app.changes.clone(), app.chat.subscribe(), Topic::Chat, CHAT_AT_MOST_EVERY);
}

/// Say `topic` changed each time `state` does.
pub(crate) fn follow<T: Send + Sync + 'static>(
    changes: Arc<Changes>,
    mut state: watch::Receiver<T>,
    topic: Topic,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while state.changed().await.is_ok() {
            changes.send(topic);
        }
    })
}

/// Say `topic` changed for each update, but at most once per `every`: the first at
/// once, and one more at the end of the wait if anything else came in meanwhile.
pub(crate) fn relay<T: Clone + Send + 'static>(
    changes: Arc<Changes>,
    mut updates: broadcast::Receiver<T>,
    topic: Topic,
    every: Duration,
) -> tokio::task::JoinHandle<()> {
    use broadcast::error::{RecvError, TryRecvError};
    tokio::spawn(async move {
        loop {
            if let Err(RecvError::Closed) = updates.recv().await {
                return;
            }
            loop {
                changes.send(topic);
                tokio::time::sleep(every).await;
                let mut more = false;
                loop {
                    match updates.try_recv() {
                        Ok(_) | Err(TryRecvError::Lagged(_)) => more = true,
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Closed) => {
                            if more {
                                changes.send(topic);
                            }
                            return;
                        }
                    }
                }
                if !more {
                    break;
                }
            }
        }
    })
}

/// `GET /api/v1/events`: topics that changed, as Server-Sent Events.
#[utoipa::path(
    get,
    operation_id = "events",
    path = "/api/v1/events",
    tag = "system",
    responses(
        (status = 200, description = "A stream of topic names", body = Topic, content_type = "text/event-stream"),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn stream(State(app): State<AppState>, _user: CurrentUser) -> Response {
    let changes = app.changes.subscribe();
    let events = futures_util::stream::unfold(changes, |mut changes| async move {
        match changes.recv().await {
            Ok(topic) => Some((Ok::<_, Infallible>(Event::default().data(topic.as_str())), changes)),
            // Behind after a burst: ask for everything rather than miss something.
            Err(broadcast::error::RecvError::Lagged(_)) => Some((Ok(Event::default().data("all")), changes)),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    });
    Sse::new(events).keep_alive(KeepAlive::default()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn listeners_hear_about_changes() {
        let changes = Changes::default();
        let mut listener = changes.subscribe();
        changes.send(Topic::Downloads);
        changes.send(Topic::Requests);
        assert_eq!(listener.recv().await.unwrap(), Topic::Downloads);
        assert_eq!(listener.recv().await.unwrap(), Topic::Requests);
        assert_eq!(Topic::Notifications.as_str(), "notifications");
        assert_eq!(Topic::Playlists.as_str(), "playlists");
        assert_eq!(serde_json::to_value(Topic::Playlists).unwrap(), "playlists", "the name clients know it by");
    }

    #[tokio::test]
    async fn a_state_that_moves_is_heard() {
        let changes = Arc::new(Changes::default());
        let mut listener = changes.subscribe();
        let (state, rx) = watch::channel(0u8);
        follow(changes.clone(), rx, Topic::Soulseek);
        state.send(1).unwrap();
        assert_eq!(listener.recv().await.unwrap(), Topic::Soulseek);
        state.send(2).unwrap();
        assert_eq!(listener.recv().await.unwrap(), Topic::Soulseek);
    }

    #[tokio::test]
    async fn a_burst_is_two_changes_not_hundreds() {
        const EVERY: Duration = Duration::from_millis(100);
        let changes = Arc::new(Changes::default());
        let mut listener = changes.subscribe();
        let (updates, rx) = broadcast::channel(16);
        let relaying = relay(changes.clone(), rx, Topic::Chat, EVERY);
        updates.send(()).unwrap();
        assert_eq!(listener.recv().await.unwrap(), Topic::Chat, "the first is told at once");
        for _ in 0..50 {
            updates.send(()).unwrap();
        }
        tokio::time::sleep(EVERY * 3).await;
        assert_eq!(listener.try_recv().unwrap(), Topic::Chat, "the rest are one more change");
        assert!(listener.try_recv().is_err());
        tokio::time::sleep(EVERY * 3).await;
        assert!(listener.try_recv().is_err(), "nothing new, nothing said");
        updates.send(()).unwrap();
        assert_eq!(listener.recv().await.unwrap(), Topic::Chat, "a later line is told at once");
        drop(updates);
        tokio::time::sleep(EVERY * 3).await;
        assert!(relaying.is_finished());
    }
}
