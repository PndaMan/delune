//! Watching for things people want, in the background:
//!
//! - [`releases`]: new albums from the artists each person follows or plays, offered with
//!   Get best copy in a push and at the top of Explore.
//! - [`upgrades`]: library albums a better copy could replace, for admins to upgrade one
//!   at a time or all at once. Nothing is replaced until someone imports the new copy.
//!   [`ahead`] looks for those better copies in the background, a few a day.
//! - [`concerts`]: upcoming concerts by artists each person plays, near the city they set.
//!   Off unless the server has a Ticketmaster key and the person sets a city.
//!
//! Each person only ever sees their own releases and concerts; upgrades are the
//! library's, shown to people who may approve. Outside services are asked through their
//! shared paces (Deezer's `deezer_turn`, MusicBrainz's, Ticketmaster's own), at most
//! once a day per person.

pub mod ahead;
pub mod concerts;
mod merge;
mod musicbrainz;
pub mod releases;
#[cfg(test)]
mod tests;
pub mod upgrades;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use delune_core::api::NotificationKind;
use serde::Serialize;

use crate::AppState;
use crate::store::Database;

/// New-release pushes one person gets a day; the rest go to their inbox only.
const RELEASE_PUSHES_A_DAY: u32 = 3;
/// Concert pushes one person gets a day.
const CONCERT_PUSHES_A_DAY: u32 = 2;
/// Better-copy pushes one person gets a day.
const UPGRADE_PUSHES_A_DAY: u32 = 3;

pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Which day it is, and each person's pushes of each kind that day.
type Pushed = (u64, HashMap<(String, String), u32>);

/// Everything being watched, and what was found.
pub struct Watch {
    store: Option<Arc<Database>>,
    releases: Mutex<releases::Stored>,
    upgrades: Mutex<upgrades::Stored>,
    concerts: Mutex<concerts::Stored>,
    /// Ticketmaster, when the server was given a key.
    pub(crate) ticketmaster: Option<concerts::Ticketmaster>,
    /// Pushes sent today, by person and kind, and which day that is.
    pushed: Mutex<Pushed>,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").field("concerts", &self.ticketmaster.is_some()).finish_non_exhaustive()
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self::new(None, None)
    }
}

impl Watch {
    fn new(store: Option<Arc<Database>>, ticketmaster: Option<concerts::Ticketmaster>) -> Self {
        fn load<T: serde::de::DeserializeOwned + Default>(store: Option<&Arc<Database>>, key: &str) -> Mutex<T> {
            Mutex::new(store.and_then(|db| db.load(key)).unwrap_or_default())
        }
        Self {
            releases: load(store.as_ref(), releases::KEY),
            upgrades: load(store.as_ref(), upgrades::KEY),
            concerts: load(store.as_ref(), concerts::KEY),
            store,
            ticketmaster,
            pushed: Mutex::default(),
        }
    }

    /// What was found before, from `db`; concerts if the environment has a Ticketmaster key.
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        Self::new(Some(db.clone()), concerts::Ticketmaster::from_env())
    }

    /// With Ticketmaster at `base` (a stand-in), for tests.
    #[cfg(test)]
    pub(crate) fn with(db: &Arc<Database>, ticketmaster: Option<concerts::Ticketmaster>) -> Self {
        Self::new(Some(db.clone()), ticketmaster)
    }

    fn save<T: Serialize>(&self, key: &str, value: &T) {
        if let Some(db) = &self.store {
            db.save(key, value);
        }
    }

    /// Whether `username` may get another push of `kind` today, counting this one.
    fn may_push(&self, username: &str, kind: NotificationKind) -> bool {
        let cap = match kind {
            NotificationKind::NewRelease => RELEASE_PUSHES_A_DAY,
            NotificationKind::Concert => CONCERT_PUSHES_A_DAY,
            NotificationKind::UpgradeFound => UPGRADE_PUSHES_A_DAY,
            _ => return true,
        };
        let today = now() / 86_400;
        let mut pushed = self.pushed.lock().unwrap_or_else(PoisonError::into_inner);
        if pushed.0 != today {
            *pushed = (today, HashMap::new());
        }
        let count = pushed.1.entry((username.to_owned(), format!("{kind:?}"))).or_default();
        if *count >= cap {
            return false;
        }
        *count += 1;
        true
    }
}

/// Lock `m`, whatever a panicking holder left.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tell someone about something they're watching: a push while today's allowance for that
/// kind lasts, then the inbox only.
fn tell(
    app: &AppState,
    username: &str,
    kind: NotificationKind,
    title: String,
    detail: Option<String>,
    link: &str,
    about: crate::notifications::About,
) {
    if app.watch.may_push(username, kind) {
        app.notifications.notify_about(username, kind, title, detail, link, about);
    } else {
        app.notifications.record(username, kind, title, detail, link, about);
    }
}

/// Whether `username` still has an account that may use what's watched for them.
fn still_here(app: &AppState, username: &str) -> bool {
    app.accounts.person(username).is_some_and(|p| p.permissions.search || p.permissions.request)
}

/// Check releases and concerts for everyone due, every hour, for as long as the server
/// runs, and look ahead for upgrades. Upgrades walk the library from
/// [`crate::automation`]'s hourly loop. Call once at startup.
pub fn start(app: &AppState) {
    ahead::start(app);
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(150)).await;
        loop {
            releases::check_everyone(&app).await;
            concerts::check_everyone(&app).await;
            tokio::time::sleep(Duration::from_secs(60 * 60)).await;
        }
    });
}
