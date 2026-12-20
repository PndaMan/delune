//! A check that reads the whole library runs in the background, and asking for it
//! answers at once with the last result and whether a newer one is on its way.
//!
//! Reading every file can take minutes on a big library: far longer than a phone
//! waits for an answer. So a request starts a check when the last one is old (or
//! something changed), waits a moment in case it's quick, and otherwise answers with
//! what it has. When the check finishes, clients are told `library` changed.

use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::watch;

use crate::AppState;
use crate::events::{Topic, changed};

/// A result older than this is checked again when asked for.
pub const FRESH_FOR: Duration = Duration::from_secs(15 * 60);
/// How long a request waits for a first result before answering without one.
pub const FIRST_WAIT: Duration = Duration::from_secs(8);

#[derive(Debug)]
struct Slot<T> {
    value: Option<T>,
    /// When `value` was checked, in seconds since 1970.
    at: Option<u64>,
    running: bool,
    /// Something changed while a check ran: run it again once it's done.
    again: bool,
    /// Something changed since `value` was checked.
    stale: bool,
}

/// The last result of one kind of check.
#[derive(Debug)]
pub struct Background<T> {
    slot: Mutex<Slot<T>>,
    /// Counts finished checks, to wait for the next.
    done: watch::Sender<u64>,
}

impl<T> Default for Background<T> {
    fn default() -> Self {
        Self {
            slot: Mutex::new(Slot { value: None, at: None, running: false, again: false, stale: false }),
            done: watch::channel(0).0,
        }
    }
}

/// What a request gets: the last result, when it was checked, and whether a newer
/// check is running.
#[derive(Debug, Clone)]
pub struct Snapshot<T> {
    pub value: Option<T>,
    pub at: Option<u64>,
    pub checking: bool,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl<T: Clone> Background<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, Slot<T>> {
        self.slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot<T> {
        let slot = self.lock();
        Snapshot { value: slot.value.clone(), at: slot.at, checking: slot.running }
    }

    /// Change the last result in place: a fix taking out what it fixed.
    pub fn update(&self, change: impl FnOnce(&mut T)) {
        if let Some(value) = self.lock().value.as_mut() {
            change(value);
        }
    }

    /// The library changed: the next request checks again, and a running check
    /// runs again once it's done.
    pub fn changed(&self) {
        let mut slot = self.lock();
        slot.stale = true;
        if slot.running {
            slot.again = true;
        }
    }

    /// Forget the last result: the next request waits for a new one.
    pub fn forget(&self) {
        let mut slot = self.lock();
        slot.value = None;
        slot.at = None;
        if slot.running {
            slot.again = true;
        }
    }

    fn wants_check(&self, force: bool) -> bool {
        let slot = self.lock();
        !slot.running
            && (force
                || slot.stale
                || slot.value.is_none()
                || slot.at.is_none_or(|at| now().saturating_sub(at) >= FRESH_FOR.as_secs()))
    }

    /// Take the right to run a check; `false` when one is running.
    fn claim(&self) -> bool {
        let mut slot = self.lock();
        if slot.running {
            return false;
        }
        slot.running = true;
        slot.again = false;
        slot.stale = false;
        true
    }

    /// Store a result. `true` when something changed while it ran, so it should run again.
    fn finish(&self, value: Option<T>) -> bool {
        let mut slot = self.lock();
        if let Some(value) = value {
            slot.value = Some(value);
            slot.at = Some(now());
        }
        let again = std::mem::take(&mut slot.again);
        if again {
            slot.stale = false;
        } else {
            slot.running = false;
        }
        drop(slot);
        self.done.send_modify(|n| *n += 1);
        again
    }

    /// Wait until no check is running, for at most `wait`.
    pub async fn settled(&self, wait: Duration) {
        let mut done = self.done.subscribe();
        let _ = tokio::time::timeout(wait, async {
            while self.lock().running {
                if done.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }
}

/// Start the check `pick` names when it's due (or `force`), in the background. `job`
/// is the check; `None` from it keeps the last result. Clients hear `library` changed
/// when it finishes.
pub fn start<T, F, Fut>(app: &AppState, pick: fn(&AppState) -> &Background<T>, force: bool, job: F)
where
    T: Clone + Send + 'static,
    F: Fn(AppState) -> Fut + Send + 'static,
    Fut: Future<Output = Option<T>> + Send + 'static,
{
    let background = pick(app);
    if !background.wants_check(force) || !background.claim() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            // A check that panics keeps the last result and lets the next one run.
            let result = tokio::spawn(job(app.clone())).await.ok().flatten();
            if !pick(&app).finish(result) {
                break;
            }
        }
        changed(&app, Topic::Library);
    });
}

/// Start the check when it's due and answer with what there is: waiting up to
/// [`FIRST_WAIT`] when there's no result yet.
pub async fn answer<T, F, Fut>(
    app: &AppState,
    pick: fn(&AppState) -> &Background<T>,
    force: bool,
    job: F,
) -> Snapshot<T>
where
    T: Clone + Send + 'static,
    F: Fn(AppState) -> Fut + Send + 'static,
    Fut: Future<Output = Option<T>> + Send + 'static,
{
    start(app, pick, force, job);
    let background = pick(app);
    if background.snapshot().value.is_none() {
        background.settled(FIRST_WAIT).await;
    }
    background.snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter(app: &AppState) -> &Background<u32> {
        &app.library_health.test_counter
    }

    #[tokio::test]
    async fn a_quick_check_answers_at_once_and_a_cached_one_isnt_repeated() {
        let app = AppState::default();
        let runs = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let job = |runs: std::sync::Arc<std::sync::atomic::AtomicU32>| {
            move |_| {
                let runs = runs.clone();
                async move { Some(runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1) }
            }
        };
        let first = answer(&app, counter, false, job(runs.clone())).await;
        assert_eq!(first.value, Some(1));
        assert!(!first.checking && first.at.is_some());
        let again = answer(&app, counter, false, job(runs.clone())).await;
        assert_eq!(again.value, Some(1), "a fresh result is reused");
        counter(&app).changed();
        let _ = answer(&app, counter, false, job(runs.clone())).await;
        counter(&app).settled(FIRST_WAIT).await;
        assert_eq!(counter(&app).snapshot().value, Some(2), "a change checks again");
    }

    #[tokio::test]
    async fn a_slow_check_answers_with_the_last_result_and_says_its_checking() {
        let app = AppState::default();
        let mut events = app.changes.subscribe();
        let (go, wait) = tokio::sync::watch::channel(false);
        let slow = move |_| {
            let mut wait = wait.clone();
            async move {
                let _ = wait.wait_for(|go| *go).await;
                Some(7)
            }
        };
        counter(&app).finish(Some(3));
        counter(&app).changed();
        let shown = answer(&app, counter, false, slow).await;
        assert_eq!(shown.value, Some(3), "the last result, without waiting");
        assert!(shown.checking);
        go.send(true).unwrap();
        assert_eq!(events.recv().await.unwrap(), Topic::Library, "clients hear when it's done");
        let done = counter(&app).snapshot();
        assert_eq!((done.value, done.checking), (Some(7), false));
    }
}
