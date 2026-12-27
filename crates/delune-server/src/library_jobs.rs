//! Library fixes run as jobs: a fix answers `202` with the job at once and does the
//! work in the background, one fix at a time. A fix on a NAS can take far longer than
//! a phone waits for an answer, and a phone that gave up used to see "Can't reach your
//! server" while the fix went on without it.
//!
//! Clients hear `library` changed as a job goes and when it ends, and read it at
//! `GET /api/v1/library/jobs/{id}`. Only the person who started a job can read it, and
//! only while they may still do what it does. Every job ends, done or failed, within
//! [`crate::background::CHECK_LIMIT`]; one that panics ends as failed.

use std::future::Future;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, CheckProgress, LibraryJob, LibraryJobKind, LibraryJobState, LibraryJobs};
use delune_library::{health, splits, trash};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::events::{Topic, changed};
use crate::library_health::error;

/// Finished jobs are kept this long, for a phone that comes back to read one.
const KEPT_FOR: Duration = Duration::from_secs(60 * 60);
/// At most this many jobs are kept; the oldest finished go first.
const KEPT_AT_MOST: usize = 200;

/// Who may start, read and undo a kind of job. Nothing is allowed unless it says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// People who may delete from the library.
    Delete,
    /// Admins only (rewriting tags across the library).
    Admin,
    /// Anyone signed in: the job's own checks decide (Never played: your own albums).
    Anyone,
}

impl Need {
    #[must_use]
    pub fn allows(self, user: &CurrentUser) -> bool {
        match self {
            Self::Delete => user.permissions.delete,
            Self::Admin => user.admin,
            Self::Anyone => true,
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    job: LibraryJob,
    owner: String,
    need: Need,
}

/// Every library job from the last hour.
#[derive(Debug, Default)]
pub struct Jobs {
    list: std::sync::Mutex<Vec<Entry>>,
    /// Held while a job changes the library, so fixes run one at a time.
    writes: tokio::sync::Mutex<()>,
}

impl Jobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.list.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Wait for the library to be free of fixes (and imports, which take the same turn),
    /// and hold it until this is dropped.
    pub(crate) async fn turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.writes.lock().await
    }

    /// The library's turn if nothing holds it now.
    pub(crate) fn try_turn(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        self.writes.try_lock().ok()
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut LibraryJob)) {
        if let Some(entry) = self.lock().iter_mut().find(|e| e.job.id == id) {
            change(&mut entry.job);
        }
    }

    /// Job `id`, when `user` started it and may still do what it does.
    fn read(&self, id: &str, user: &CurrentUser) -> Result<LibraryJob, Box<Response>> {
        let list = self.lock();
        // Someone else's job looks exactly like one that doesn't exist.
        let Some(entry) = list.iter().find(|e| e.job.id == id && e.owner == user.username) else {
            return Err(Box::new(error(StatusCode::NOT_FOUND, "not-found", "There's no such job.")));
        };
        if !entry.need.allows(user) {
            let message = "You don't have permission for that. Ask an admin.";
            return Err(Box::new(error(StatusCode::FORBIDDEN, "not-allowed", message)));
        }
        Ok(entry.job.clone())
    }

    /// The ids of findings a running job is fixing.
    #[must_use]
    pub fn fixing(&self) -> std::collections::HashSet<String> {
        self.lock()
            .iter()
            .filter(|e| e.job.state == LibraryJobState::Running)
            .flat_map(|e| e.job.items.iter().cloned())
            .collect()
    }

    fn prune(list: &mut Vec<Entry>) {
        let now = now();
        list.retain(|e| e.job.finished_at.is_none_or(|at| now.saturating_sub(at) < KEPT_FOR.as_secs()));
        while list.len() > KEPT_AT_MOST {
            let Some(oldest) = list.iter().position(|e| e.job.state != LibraryJobState::Running) else { break };
            list.remove(oldest);
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A new job id: random, so one can't be guessed from another.
fn new_id() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the operating system's random number generator is unavailable");
    format!("lj-{}", hex::encode(bytes))
}

/// How a job ended well.
#[derive(Debug, Clone, Default)]
pub struct Done {
    pub fixed: u32,
    pub skipped: u32,
    pub batch: Option<String>,
    pub left: Vec<String>,
}

/// Why a job failed.
#[derive(Debug, Clone)]
pub struct Failed {
    pub code: &'static str,
    pub message: String,
}

impl Failed {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

pub type Outcome = Result<Done, Failed>;

/// Tells a running job's clients how far it has got.
#[derive(Clone)]
pub struct Progress {
    app: AppState,
    id: String,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress").field("id", &self.id).finish_non_exhaustive()
    }
}

impl Progress {
    #[must_use]
    pub fn app_state(&self) -> AppState {
        self.app.clone()
    }

    pub fn set(&self, done: usize, total: usize) {
        let progress = CheckProgress { done: done as u64, total: total as u64 };
        self.app.library_health.jobs.update(&self.id, |job| job.progress = Some(progress));
        changed(&self.app, Topic::Library);
    }
}

/// What a job is about, for [`start`].
#[derive(Debug)]
pub struct Plan {
    pub kind: LibraryJobKind,
    pub need: Need,
    pub label: String,
    pub items: Vec<String>,
}

/// Start `work` as a job for `user` and answer `202` with it. The caller has already
/// checked that `user` may do it ([`Plan::need`] and anything finer). Jobs run one at a
/// time; each ends, done or failed, within the check limit, and a panic fails it.
#[must_use]
pub fn start<F, Fut>(app: &AppState, user: &CurrentUser, plan: Plan, work: F) -> Response
where
    F: FnOnce(Progress) -> Fut + Send + 'static,
    Fut: Future<Output = Outcome> + Send + 'static,
{
    let job = begin(app, user, plan, work);
    (StatusCode::ACCEPTED, Json(job)).into_response()
}

/// [`start`], giving back the job instead of a response.
#[must_use]
pub fn begin<F, Fut>(app: &AppState, user: &CurrentUser, plan: Plan, work: F) -> LibraryJob
where
    F: FnOnce(Progress) -> Fut + Send + 'static,
    Fut: Future<Output = Outcome> + Send + 'static,
{
    begin_watched(app, user, plan, work).0
}

/// [`begin`], also giving back how the job ends (it always does: done or failed).
pub fn begin_watched<F, Fut>(
    app: &AppState,
    user: &CurrentUser,
    plan: Plan,
    work: F,
) -> (LibraryJob, tokio::sync::oneshot::Receiver<Outcome>)
where
    F: FnOnce(Progress) -> Fut + Send + 'static,
    Fut: Future<Output = Outcome> + Send + 'static,
{
    let (ended, ending) = tokio::sync::oneshot::channel();
    let job = LibraryJob {
        id: new_id(),
        kind: plan.kind,
        state: LibraryJobState::Running,
        label: plan.label,
        progress: None,
        fixed: 0,
        skipped: 0,
        batch: None,
        left: Vec::new(),
        error: None,
        code: None,
        items: plan.items,
        started_at: now(),
        finished_at: None,
    };
    {
        let mut list = app.library_health.jobs.lock();
        Jobs::prune(&mut list);
        list.push(Entry { job: job.clone(), owner: user.username.clone(), need: plan.need });
    }
    let (app, id) = (app.clone(), job.id.clone());
    tokio::spawn(async move {
        let jobs = app.library_health.jobs.clone();
        let outcome = {
            let _one_at_a_time = jobs.writes.lock().await;
            let running = tokio::spawn(work(Progress { app: app.clone(), id: id.clone() }));
            let stop = running.abort_handle();
            match tokio::time::timeout(crate::background::CHECK_LIMIT, running).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => Err(Failed::new("fix-failed", "The fix stopped unexpectedly.")),
                Err(_) => {
                    stop.abort();
                    Err(Failed::new("fix-failed", "The fix took too long."))
                }
            }
        };
        let _ = ended.send(outcome.clone());
        jobs.update(&id, |job| {
            job.finished_at = Some(now());
            job.progress = None;
            match outcome {
                Ok(done) => {
                    job.state = LibraryJobState::Done;
                    job.fixed = done.fixed;
                    job.skipped = done.skipped;
                    job.batch = done.batch;
                    job.left = done.left;
                }
                Err(failed) => {
                    tracing::warn!(job = %job.id, code = failed.code, "a library job failed: {}", failed.message);
                    job.state = LibraryJobState::Failed;
                    job.code = Some(failed.code.to_owned());
                    job.error = Some(failed.message);
                }
            }
        });
        changed(&app, Topic::Library);
    });
    (job, ending)
}

/// `GET /api/v1/library/jobs`: your library jobs from the last hour, newest first.
#[utoipa::path(
    get,
    operation_id = "library_jobs",
    path = "/api/v1/library/jobs",
    tag = "library",
    responses((status = 200, description = "Your jobs", body = LibraryJobs)),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Response {
    let mut jobs: Vec<LibraryJob> = app
        .library_health
        .jobs
        .lock()
        .iter()
        .filter(|e| e.owner == user.username && e.need.allows(&user))
        .map(|e| e.job.clone())
        .collect();
    jobs.reverse();
    Json(LibraryJobs { jobs }).into_response()
}

/// `GET /api/v1/library/jobs/{id}`: one of your library jobs.
#[utoipa::path(
    get,
    operation_id = "library_job",
    path = "/api/v1/library/jobs/{id}",
    tag = "library",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "The job", body = LibraryJob),
        (status = 403, description = "You may no longer do what it does", body = ApiError),
        (status = 404, description = "No such job of yours", body = ApiError),
    ),
)]
pub async fn read(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    match app.library_health.jobs.read(&id, &user) {
        Ok(job) => Json(job).into_response(),
        Err(response) => *response,
    }
}

// MARK: Fixing findings

/// One finding a fix job acts on.
#[derive(Debug, Clone)]
pub enum Item {
    /// From the library check: albums held twice, tracks held twice, folder splits, mixed albums.
    Health(health::Finding),
    /// From Split albums: tracks that disagree on album tags.
    Split(splits::Finding),
}

impl Item {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Health(f) => &f.id,
            Self::Split(f) => &f.id,
        }
    }

    pub(crate) fn folders(&self) -> Vec<String> {
        match self {
            Self::Health(f) => f.folders.clone(),
            Self::Split(f) => f.folders.clone(),
        }
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Health(f) => health::label(f),
            Self::Split(f) => splits::label(f),
        }
    }

    /// Why a fix of this can't even start, as the API says it.
    #[must_use]
    pub fn refusal(&self) -> Option<Response> {
        match self {
            Self::Health(f) if f.kind == health::Kind::MixedQuality => {
                Some(error(StatusCode::CONFLICT, "flag-only", &health::FixError::FlagOnly.to_string()))
            }
            Self::Split(f) if f.blocked.is_some() => {
                Some(error(StatusCode::CONFLICT, "blocked", &splits::ApplyError::Blocked.to_string()))
            }
            _ => None,
        }
    }
}

/// What [`fix_items`] did.
#[derive(Debug, Default)]
struct Fixes {
    done: Done,
    /// Ids of the findings fixed.
    ids: Vec<String>,
    /// Folders the fixes changed, library-relative.
    folders: Vec<String>,
    /// Where each fixed album with folders kept is now.
    kept: Vec<String>,
}

enum ItemError {
    /// It changed since the check, or can't be fixed: left alone.
    Skip(&'static str, String),
    /// Writing failed part way.
    Fail(String),
}

fn fix_one(root: &Path, item: &Item, batch: &str) -> Result<(), ItemError> {
    match item {
        Item::Health(f) => health::fix_in(root, f, batch, false).map(drop).map_err(|e| match e {
            health::FixError::Io(e) => ItemError::Fail(e.to_string()),
            e @ health::FixError::FlagOnly => ItemError::Skip("flag-only", e.to_string()),
            e @ health::FixError::TooBig(_) => ItemError::Skip("blocked", e.to_string()),
            e @ health::FixError::Changed => ItemError::Skip("changed", e.to_string()),
        }),
        Item::Split(f) => splits::apply_in(root, f, batch, false).map(drop).map_err(|e| match e {
            splits::ApplyError::Failed(why) => ItemError::Fail(why),
            e @ splits::ApplyError::Blocked => ItemError::Skip("blocked", e.to_string()),
            e @ splits::ApplyError::Changed => ItemError::Skip("changed", e.to_string()),
        }),
    }
}

/// Fix `item` into `batch`, which holds nothing else: when it fails, everything goes back.
pub(crate) async fn fix_alone(root: &Path, item: &Item, batch: &str) -> Result<(), Failed> {
    let (root, item, batch) = (root.to_path_buf(), item.clone(), batch.to_owned());
    tokio::task::spawn_blocking(move || {
        fix_one(&root, &item, &batch).map_err(|e| {
            // What couldn't go back stays in the trash, where it can still be undone.
            if delune_library::tidy::undo(&root, &batch).is_ok_and(|left| left.is_empty()) {
                let _ = std::fs::remove_dir_all(root.join(trash::DIR).join(&batch));
            }
            match e {
                ItemError::Skip(code, why) => Failed::new(code, why),
                ItemError::Fail(why) => {
                    Failed::new("fix-failed", format!("That didn't work, and nothing changed: {why}."))
                }
            }
        })
    })
    .await
    .unwrap_or_else(|_| Err(Failed::new("fix-failed", "The fix stopped unexpectedly.")))
}

/// Fix `items` into one trash batch, telling `progress` as each is done. A finding that
/// changed since the check is skipped; a write that fails undoes the whole batch, so a
/// job changes everything it says or nothing.
fn fix_items(
    root: &Path,
    items: &[Item],
    label: Option<&str>,
    progress: &dyn Fn(usize, usize),
) -> Result<Fixes, Failed> {
    let batch = trash::batch_name();
    let mut fixes = Fixes::default();
    let mut last_skip = None;
    for (n, item) in items.iter().enumerate() {
        match fix_one(root, item, &batch) {
            Ok(()) => {
                fixes.done.fixed += 1;
                fixes.ids.push(item.id().to_owned());
                fixes.folders.extend(item.folders());
                if let Some(kept) = item.folders().into_iter().next() {
                    fixes.kept.push(kept);
                }
            }
            Err(ItemError::Skip(code, why)) => {
                fixes.done.skipped += 1;
                last_skip = Some((code, why));
            }
            Err(ItemError::Fail(why)) => {
                let _ = delune_library::tidy::undo(root, &batch);
                let _ = std::fs::remove_dir_all(root.join(trash::DIR).join(&batch));
                return Err(Failed::new("fix-failed", format!("That didn't work, and nothing changed: {why}.")));
            }
        }
        progress(n + 1, items.len());
    }
    if fixes.done.fixed == 0 {
        if trash::contents(root, &batch).is_empty() {
            let _ = std::fs::remove_dir_all(root.join(trash::DIR).join(&batch));
        }
        // One finding that couldn't be fixed fails with why; for several, nothing to do is done.
        if let (1, Some((code, why))) = (items.len(), last_skip) {
            return Err(Failed::new(code, why));
        }
        return Ok(fixes);
    }
    let label = match (label, items.len(), fixes.done.fixed) {
        (Some(label), ..) => label.to_owned(),
        (None, 1, _) => items[0].label(),
        (None, _, n) => format!("Tidied {n} albums"),
    };
    trash::describe(root, &batch, &label);
    fixes.done.batch = Some(batch);
    Ok(fixes)
}

/// Start a job fixing `items` (already checked against what `user` may do) as one trash
/// batch. Each fixed finding leaves the last checks at once; the folders it changed are
/// read again on the next check, and albums kept get artwork.
#[must_use]
pub fn fix(app: &AppState, user: &CurrentUser, kind: LibraryJobKind, need: Need, items: Vec<Item>) -> Response {
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    if items.is_empty() {
        return error(StatusCode::CONFLICT, "changed", "That's not in the latest check.");
    }
    let label = match items.as_slice() {
        [one] => one.label(),
        many => format!("Tidying {} albums", many.len()),
    };
    let plan = Plan { kind, need, label, items: items.iter().map(|i| i.id().to_owned()).collect() };
    let by = user.username.clone();
    start(app, user, plan, move |progress| async move { fix_now(&progress, root, items, None, &by).await })
}

/// Findings `ids` are fixed, in `folders`: they leave the last checks.
pub(crate) fn settle(app: &AppState, ids: &[String], folders: &[String]) {
    // What the library check said about a folder a fix changed is checked again.
    app.library_health.health.update(|scan| {
        scan.findings.retain(|f| !ids.contains(&f.id) && !f.folders.iter().any(|d| folders.contains(d)));
    });
    app.library_health.splits.update(|scan| scan.findings.retain(|f| !ids.contains(&f.id)));
}

/// What a fix job does: fix `items` into one trash batch (called `label` in Recent
/// changes, when given), then let the checks and artwork catch up.
pub(crate) async fn fix_now(
    progress: &Progress,
    root: std::path::PathBuf,
    items: Vec<Item>,
    label: Option<String>,
    by: &str,
) -> Outcome {
    let app = progress.app_state();
    let fixes = {
        let (root, progress) = (root.clone(), progress.clone());
        tokio::task::spawn_blocking(move || {
            fix_items(&root, &items, label.as_deref(), &|done, total| progress.set(done, total))
        })
        .await
        .unwrap_or_else(|_| Err(Failed::new("fix-failed", "The fix stopped unexpectedly.")))?
    };
    settle(&app, &fixes.ids, &fixes.folders);
    tracing::info!(%by, fixed = fixes.done.fixed, skipped = fixes.done.skipped, batch = ?fixes.done.batch, "tidied the library");
    if fixes.done.fixed > 0 {
        crate::library_health::after_change_in(&app, &fixes.folders);
        if let Some(batch) = &fixes.done.batch {
            for kept in &fixes.kept {
                crate::finishing::cover_folder(&app, &root, kept, batch).await;
            }
        }
    }
    Ok(fixes.done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(name: &str, delete: bool) -> CurrentUser {
        CurrentUser {
            username: name.to_owned(),
            admin: false,
            permissions: delune_core::api::Permissions { delete, ..delune_core::api::Permissions::MEMBER },
            can_import: false,
            session: None,
        }
    }

    fn plan() -> Plan {
        Plan { kind: LibraryJobKind::HealthFix, need: Need::Delete, label: "Test".into(), items: vec!["f1".into()] }
    }

    async fn ended(app: &AppState, id: &str, who: &CurrentUser) -> LibraryJob {
        let mut events = app.changes.subscribe();
        loop {
            let job = app.library_health.jobs.read(id, who).unwrap();
            if job.state != LibraryJobState::Running {
                return job;
            }
            let _ = tokio::time::timeout(Duration::from_secs(5), events.recv()).await;
        }
    }

    #[tokio::test]
    async fn a_job_answers_at_once_and_ends_with_its_batch() {
        let app = AppState::default();
        let sam = user("sam", true);
        let (go, wait) = tokio::sync::watch::channel(false);
        let job = begin(&app, &sam, plan(), move |_| async move {
            let mut wait = wait;
            let _ = wait.wait_for(|go| *go).await;
            Ok(Done { fixed: 1, batch: Some("b1".into()), ..Done::default() })
        });
        assert_eq!(job.state, LibraryJobState::Running, "it answers before the work is done");
        assert!(app.library_health.jobs.fixing().contains("f1"));
        go.send(true).unwrap();
        let done = ended(&app, &job.id, &sam).await;
        assert_eq!((done.state, done.fixed, done.batch.as_deref()), (LibraryJobState::Done, 1, Some("b1")));
        assert!(done.finished_at.is_some() && done.progress.is_none());
        assert!(app.library_health.jobs.fixing().is_empty());
    }

    #[tokio::test]
    async fn a_job_that_fails_or_panics_ends_as_failed() {
        fn choke() -> Outcome {
            panic!("a file the writer chokes on")
        }
        let app = AppState::default();
        let sam = user("sam", true);
        let failing = begin(&app, &sam, plan(), |_| async { Err(Failed::new("changed", "It changed.")) });
        let panicking = begin(&app, &sam, plan(), |_| async { choke() });
        let failed = ended(&app, &failing.id, &sam).await;
        assert_eq!((failed.state, failed.code.as_deref()), (LibraryJobState::Failed, Some("changed")));
        let panicked = ended(&app, &panicking.id, &sam).await;
        assert_eq!(panicked.state, LibraryJobState::Failed, "a panic never leaves it running");
        assert_eq!(panicked.error.as_deref(), Some("The fix stopped unexpectedly."));
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_that_never_ends_fails_at_the_limit() {
        let app = AppState::default();
        let sam = user("sam", true);
        let job = begin(&app, &sam, plan(), |_| std::future::pending::<Outcome>());
        tokio::time::sleep(crate::background::CHECK_LIMIT + Duration::from_secs(1)).await;
        let after = ended(&app, &job.id, &sam).await;
        assert_eq!((after.state, after.error.as_deref()), (LibraryJobState::Failed, Some("The fix took too long.")));
    }

    #[tokio::test]
    async fn jobs_run_one_at_a_time() {
        let app = AppState::default();
        let sam = user("sam", true);
        let running = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let most = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut ids = Vec::new();
        for _ in 0..4 {
            let (running, most) = (running.clone(), most.clone());
            let job = begin(&app, &sam, plan(), move |_| async move {
                let now = running.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                most.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
                tokio::task::yield_now().await;
                tokio::time::sleep(Duration::from_millis(5)).await;
                running.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                Ok(Done::default())
            });
            ids.push(job.id);
        }
        for id in &ids {
            assert_eq!(ended(&app, id, &sam).await.state, LibraryJobState::Done);
        }
        assert_eq!(most.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn only_whoever_started_a_job_can_read_it_while_they_may() {
        let app = AppState::default();
        let (sam, kim) = (user("sam", true), user("kim", true));
        let job = begin(&app, &sam, plan(), |_| async { Ok(Done::default()) });
        let not_yours = app.library_health.jobs.read(&job.id, &kim).unwrap_err();
        assert_eq!(not_yours.status(), StatusCode::NOT_FOUND, "another person's job looks like none");
        let unknown = app.library_health.jobs.read("lj-nope", &sam).unwrap_err();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        // Sam loses the permission: the job can't be read any more.
        let demoted = user("sam", false);
        assert_eq!(app.library_health.jobs.read(&job.id, &demoted).unwrap_err().status(), StatusCode::FORBIDDEN);
        assert!(app.library_health.jobs.read(&job.id, &sam).is_ok());
        assert_ne!(new_id(), new_id());
    }
}
