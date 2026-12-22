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
/// A check still going after this has failed: it says so, and the next ask starts again.
pub const CHECK_LIMIT: Duration = Duration::from_secs(30 * 60);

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
    /// Why the last check failed; cleared when one succeeds.
    error: Option<String>,
    /// How far the running check has got: done of total.
    progress: Option<(u64, u64)>,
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
            slot: Mutex::new(Slot {
                value: None,
                at: None,
                running: false,
                again: false,
                stale: false,
                error: None,
                progress: None,
            }),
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
    /// Why the last check failed, when it did.
    pub error: Option<String>,
    /// How far the running check has got: done of total.
    pub progress: Option<(u64, u64)>,
}

/// The music folder can be read: a check of one that can't fails instead of finding nothing.
///
/// # Errors
///
/// A short line saying the folder can't be read.
pub fn readable(root: &std::path::Path) -> Result<(), String> {
    std::fs::read_dir(root).map(drop).map_err(|_| "Can't read the music folder.".to_owned())
}

/// A check's progress, as the API sends it.
#[must_use]
pub fn shown(progress: Option<(u64, u64)>) -> Option<delune_core::api::CheckProgress> {
    progress.map(|(done, total)| delune_core::api::CheckProgress { done, total })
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
        Snapshot {
            value: slot.value.clone(),
            at: slot.at,
            checking: slot.running,
            error: slot.error.clone(),
            progress: if slot.running { slot.progress } else { None },
        }
    }

    /// The running check has read `done` of `total`.
    pub fn progress(&self, done: usize, total: usize) {
        let mut slot = self.lock();
        if slot.running {
            slot.progress = Some((done as u64, total as u64));
        }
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

    /// Store a result, or why there isn't one (keeping the last). `true` when something
    /// changed while it ran, so it should run again.
    fn finish(&self, result: Result<T, String>) -> bool {
        let mut slot = self.lock();
        match result {
            Ok(value) => {
                slot.value = Some(value);
                slot.at = Some(now());
                slot.error = None;
            }
            Err(why) => {
                tracing::warn!("library check failed: {why}");
                slot.error = Some(why);
            }
        }
        slot.progress = None;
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
/// is the check; an error from it keeps the last result and is shown with it. A check
/// that panics or runs past [`CHECK_LIMIT`] fails the same way. Clients hear `library`
/// changed when it finishes.
pub fn start<T, F, Fut>(app: &AppState, pick: fn(&AppState) -> &Background<T>, force: bool, job: F)
where
    T: Clone + Send + 'static,
    F: Fn(AppState) -> Fut + Send + 'static,
    Fut: Future<Output = Result<T, String>> + Send + 'static,
{
    let background = pick(app);
    if !background.wants_check(force) || !background.claim() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            let running = tokio::spawn(job(app.clone()));
            let stop = running.abort_handle();
            let result = match tokio::time::timeout(CHECK_LIMIT, running).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err("The check stopped unexpectedly.".to_owned()),
                Err(_) => {
                    stop.abort();
                    Err("The check took too long.".to_owned())
                }
            };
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
    Fut: Future<Output = Result<T, String>> + Send + 'static,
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
                async move { Ok(runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1) }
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
                Ok(7)
            }
        };
        counter(&app).finish(Ok(3));
        counter(&app).changed();
        let shown = answer(&app, counter, false, slow).await;
        assert_eq!(shown.value, Some(3), "the last result, without waiting");
        assert!(shown.checking);
        go.send(true).unwrap();
        assert_eq!(events.recv().await.unwrap(), Topic::Library, "clients hear when it's done");
        let done = counter(&app).snapshot();
        assert_eq!((done.value, done.checking), (Some(7), false));
    }

    #[tokio::test]
    async fn a_failed_check_says_why_and_the_next_ask_tries_again() {
        let app = AppState::default();
        let shown =
            answer(&app, counter, false, |_| async { Err::<u32, _>("Can't read the music folder.".to_owned()) }).await;
        assert_eq!(shown.value, None);
        assert!(!shown.checking, "a failure ends the check: no endless loading");
        assert_eq!(shown.error.as_deref(), Some("Can't read the music folder."));
        let fixed = answer(&app, counter, false, |_| async { Ok(5) }).await;
        assert_eq!((fixed.value, fixed.error), (Some(5), None), "a later success clears it");
    }

    #[tokio::test]
    async fn a_check_that_panics_fails_instead_of_hanging() {
        fn choke() -> Result<u32, String> {
            panic!("a file the reader chokes on")
        }
        let app = AppState::default();
        let shown = answer(&app, counter, false, |_| async { choke() }).await;
        assert!(!shown.checking);
        assert_eq!(shown.error.as_deref(), Some("The check stopped unexpectedly."));
    }

    #[tokio::test(start_paused = true)]
    async fn a_check_that_never_ends_fails_at_the_limit() {
        let app = AppState::default();
        let shown = answer(&app, counter, false, |_| std::future::pending::<Result<u32, String>>()).await;
        assert!(shown.checking && shown.error.is_none(), "still going after the first wait");
        counter(&app).settled(CHECK_LIMIT + Duration::from_secs(1)).await;
        let after = counter(&app).snapshot();
        assert!(!after.checking);
        assert_eq!(after.error.as_deref(), Some("The check took too long."));
    }

    #[tokio::test]
    async fn a_running_check_shows_how_far_it_has_got() {
        let app = AppState::default();
        let (go, wait) = tokio::sync::watch::channel(false);
        let job = move |app: AppState| {
            let mut wait = wait.clone();
            async move {
                counter(&app).progress(120, 5000);
                let _ = wait.wait_for(|go| *go).await;
                Ok(1)
            }
        };
        let shown = answer(&app, counter, false, job).await;
        assert_eq!((shown.checking, shown.progress), (true, Some((120, 5000))));
        go.send(true).unwrap();
        counter(&app).settled(FIRST_WAIT).await;
        assert_eq!(counter(&app).snapshot().progress, None, "a finished check has no progress");
    }
}
