//! Download jobs.
//!
//! A job is one folder from one peer: the release someone picked from search
//! results. All of its files are requested at once (the peer queues them and sends
//! as its upload slots allow) into a staging folder of its own,
//! `<data dir>/staging/<job id>/`.
//! Nothing touches the music library here; a finished job waits for review.
//!
//! When only a few jobs may download at once, the rest wait for a slot in order
//! of priority, then age.
//!
//! Jobs are saved to `<data dir>/jobs.json` whenever they change, and unfinished
//! jobs resume on startup from whatever is already on disk.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::Quality;
use delune_core::api::{
    ApiError, BulkResult, Candidate, ClearDownloads, ClearWhich, DownloadJob, DownloadJobRequest, FileStatus,
    FullRelease, JobFile, JobStatus, RequestedFile, ReviewState,
};
use delune_library::album_check;
use delune_library::import::ReleaseContext;
use delune_resolve::query::search_query;
use delune_soulseek::{DownloadRequest, DownloadState};
use tokio::sync::{Notify, broadcast, watch};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::review::{self, Checked, LibrarySettings};
use crate::store::Database;

/// All jobs plus the cancel switches of the ones still running.
#[derive(Debug)]
pub struct Downloads {
    jobs: Mutex<Vec<Entry>>,
    counter: AtomicU32,
    /// Where jobs are saved; `None` keeps them in memory only (tests).
    store: Option<Arc<Database>>,
    dirty: AtomicBool,
    /// Jobs downloading at once; 0 means no limit.
    slots: AtomicUsize,
    /// Wakes jobs waiting for a slot when one frees up or the order changes.
    slot_freed: Notify,
    /// Each job whose status changed, with the status it had before.
    status_changes: broadcast::Sender<(DownloadJob, JobStatus)>,
    /// Each import, with the tracks it put in the library.
    arrivals: broadcast::Sender<Arrived>,
    /// Finished downloads being checked, and imported when they may be with nobody looking.
    settling: Mutex<std::collections::HashSet<String>>,
}

/// A download is being checked, and maybe imported, until this is dropped.
struct Settling<'a> {
    downloads: &'a Downloads,
    id: &'a str,
}

impl Drop for Settling<'_> {
    fn drop(&mut self) {
        self.downloads.settling.lock().unwrap_or_else(PoisonError::into_inner).remove(self.id);
    }
}

/// An import that just happened: the job, and the tracks it wrote (library-relative).
#[derive(Debug, Clone)]
pub struct Arrived {
    pub job: DownloadJob,
    pub files: Vec<String>,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            jobs: Mutex::default(),
            counter: AtomicU32::new(0),
            store: None,
            dirty: AtomicBool::new(false),
            slots: AtomicUsize::new(0),
            slot_freed: Notify::new(),
            status_changes: broadcast::channel(64).0,
            arrivals: broadcast::channel(64).0,
            settling: Mutex::default(),
        }
    }
}

#[derive(Debug)]
struct Entry {
    job: DownloadJob,
    cancel: watch::Sender<bool>,
    checked: Option<Checked>,
    slot: Slot,
    /// Held while the job's files are being fetched, so its files only change once the
    /// last run has let go of them (see [`fill`]).
    run: Arc<tokio::sync::Mutex<()>>,
    /// While `job.import_queued`: who tapped Import, so it goes in as them.
    queued_by: Option<String>,
    /// A waiting import goes in once the job is checked again: delune stopped, or the
    /// library changed under it.
    resume_import: bool,
    /// The library changed under this waiting import once already: a second time, it
    /// gives up rather than check again and again.
    rechecked: bool,
    /// How many times a waiting import was sent to be checked again, ever.
    rechecks: u32,
}

impl Entry {
    fn new(job: DownloadJob, cancel: watch::Sender<bool>) -> Self {
        Self {
            job,
            cancel,
            checked: None,
            slot: Slot::None,
            run: Arc::default(),
            queued_by: None,
            resume_import: false,
            rechecked: false,
            rechecks: 0,
        }
    }
}

/// Imports waiting for a library fix, by job, with who asked: saved beside the jobs so
/// a restart doesn't drop the tap.
const IMPORT_QUEUE: &str = "import_queue";

/// Where a job stands with the limit on downloads at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Slot {
    #[default]
    None,
    Waiting,
    Holding,
}

impl Downloads {
    /// Load saved jobs. Jobs that were mid-download come back as queued, and reviews
    /// that were in progress will be redone.
    #[must_use]
    pub fn open(db: &Arc<Database>) -> Self {
        let jobs: Vec<DownloadJob> = db.load("jobs").unwrap_or_default();
        let mut queue: std::collections::BTreeMap<String, String> = db.load(IMPORT_QUEUE).unwrap_or_default();
        let entries = jobs
            .into_iter()
            .map(|mut job| {
                // A fetch command that got nothing has no files to work the status out from.
                let failed_empty = job.status == JobStatus::Failed && job.files.is_empty();
                // A fetch (command or Bandcamp) can't pick up where it left off.
                let interrupted = is_external(&job) && matches!(job.status, JobStatus::Queued | JobStatus::Downloading);
                for file in &mut job.files {
                    if !matches!(file.status, FileStatus::Done | FileStatus::Failed | FileStatus::Cancelled) {
                        file.status = FileStatus::Waiting;
                        file.place_in_queue = None;
                    }
                }
                if job.review != ReviewState::Ready {
                    job.review = ReviewState::Waiting;
                }
                job.refresh();
                if failed_empty {
                    job.status = JobStatus::Failed;
                }
                if interrupted {
                    job.status = JobStatus::Failed;
                    job.error = Some("delune restarted before this finished. Fetch it again.".into());
                }
                // A ready job's review isn't saved; it's recomputed on startup.
                if job.status == JobStatus::Ready {
                    job.review = ReviewState::Waiting;
                }
                job.waiting_for_slot = None;
                // An import that was waiting for the library goes in once the job is
                // checked again, if that check still allows it.
                let queued_by = queue.remove(&job.id).filter(|_| job.import_queued && job.status == JobStatus::Ready);
                job.import_queued = queued_by.is_some();
                let mut entry = Entry::new(job, watch::channel(false).0);
                entry.resume_import = queued_by.is_some();
                entry.queued_by = queued_by;
                entry
            })
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            tracing::info!(jobs = entries.len(), "restored saved downloads");
        }
        Self {
            jobs: Mutex::new(entries),
            counter: AtomicU32::new(0),
            store: Some(db.clone()),
            dirty: AtomicBool::new(false),
            slots: AtomicUsize::new(0),
            slot_freed: Notify::new(),
            status_changes: broadcast::channel(64).0,
            arrivals: broadcast::channel(64).0,
            settling: Mutex::default(),
        }
    }

    fn settle<'a>(&'a self, id: &'a str) -> Settling<'a> {
        self.settling.lock().unwrap_or_else(PoisonError::into_inner).insert(id.to_owned());
        Settling { downloads: self, id }
    }

    /// Whether `job` is over as far as delune by itself goes: imported, failed, stopped, or
    /// waiting for someone in Review.
    pub(crate) fn settled(&self, job: &DownloadJob) -> bool {
        match job.status {
            JobStatus::Queued | JobStatus::Downloading => false,
            JobStatus::Ready => {
                matches!(job.review, ReviewState::Ready | ReviewState::Failed)
                    && !self.settling.lock().unwrap_or_else(PoisonError::into_inner).contains(&job.id)
            }
            JobStatus::Imported | JobStatus::Failed | JobStatus::Cancelled => true,
        }
    }

    /// Jobs whose status changes from now on, with their status before.
    pub fn status_changes(&self) -> broadcast::Receiver<(DownloadJob, JobStatus)> {
        self.status_changes.subscribe()
    }

    /// Imports from now on, each with the tracks it wrote.
    pub fn arrivals(&self) -> broadcast::Receiver<Arrived> {
        self.arrivals.subscribe()
    }

    /// How many jobs may download at once; `None` means no limit.
    #[cfg(test)]
    pub(crate) fn slots(&self) -> Option<u32> {
        Some(self.slots.load(Ordering::Relaxed)).filter(|&s| s > 0).map(|s| u32::try_from(s).unwrap_or(u32::MAX))
    }

    /// Change how many jobs may download at once; `None` or 0 means no limit.
    pub fn set_slots(&self, slots: Option<u32>) {
        let slots = slots.map_or(0, |s| usize::try_from(s).unwrap_or(usize::MAX));
        if self.slots.swap(slots, Ordering::Relaxed) != slots {
            self.wake_waiting();
        }
    }

    fn wake_waiting(&self) {
        self.slot_freed.notify_waiters();
    }

    /// Take a slot for `id` if one is free and nothing waiting is ahead of it;
    /// otherwise mark it waiting. Also renumbers the line.
    fn try_take_slot(&self, id: &str) -> bool {
        let limit = self.slots.load(Ordering::Relaxed);
        let mut jobs = self.lock();
        let holding = jobs.iter().filter(|e| e.slot == Slot::Holding).count();
        if let Some(entry) = jobs.iter_mut().find(|e| e.job.id == id)
            && entry.slot == Slot::None
        {
            entry.slot = Slot::Waiting;
        }
        let mut line: Vec<usize> = (0..jobs.len()).filter(|&i| jobs[i].slot == Slot::Waiting).collect();
        line.sort_by(|&a, &b| {
            let (a, b) = (&jobs[a].job, &jobs[b].job);
            b.priority.cmp(&a.priority).then(a.created_at.cmp(&b.created_at)).then(a.id.cmp(&b.id))
        });
        let free = if limit == 0 { usize::MAX } else { limit.saturating_sub(holding) };
        let mut taken = false;
        for (place, &i) in line.iter().enumerate() {
            let entry = &mut jobs[i];
            if place < free && entry.job.id == id {
                entry.slot = Slot::Holding;
                entry.job.waiting_for_slot = None;
                taken = true;
            } else {
                // Places count from the jobs that can't start yet.
                let place = place.saturating_sub(free.min(line.len())) + 1;
                entry.job.waiting_for_slot = Some(u32::try_from(place).unwrap_or(u32::MAX));
            }
        }
        drop(jobs);
        self.changed();
        taken
    }

    /// Give up `id`'s slot, or its place in line.
    fn release_slot(&self, id: &str) {
        if let Some(entry) = self.lock().iter_mut().find(|e| e.job.id == id) {
            entry.slot = Slot::None;
            entry.job.waiting_for_slot = None;
        }
        self.changed();
        self.wake_waiting();
    }

    /// Wait until `id` may download. False if it was cancelled while waiting.
    async fn wait_for_slot(&self, id: &str, cancel: &mut watch::Receiver<bool>) -> bool {
        loop {
            let freed = self.slot_freed.notified();
            tokio::pin!(freed);
            freed.as_mut().enable();
            if self.try_take_slot(id) {
                return true;
            }
            tokio::select! {
                () = &mut freed => {}
                _ = cancel.changed() => {
                    self.release_slot(id);
                    return false;
                }
            }
        }
    }

    /// Move a waiting job to the front of the line.
    fn prioritise(&self, id: &str) -> bool {
        let mut jobs = self.lock();
        let top = jobs.iter().map(|e| e.job.priority).max().unwrap_or(0);
        let Some(entry) = jobs.iter_mut().find(|e| e.job.id == id && e.slot == Slot::Waiting) else {
            return false;
        };
        entry.job.priority = top + 1;
        drop(jobs);
        self.changed();
        self.wake_waiting();
        true
    }

    /// Save jobs if anything changed since the last save.
    /// Save the jobs if anything changed since last time. Returns whether it had.
    pub fn save_if_changed(&self) -> bool {
        if !self.dirty.swap(false, Ordering::Relaxed) {
            return false;
        }
        if let Some(db) = &self.store
            && !(db.save("jobs", &self.list()) && db.save(IMPORT_QUEUE, &self.import_queue()))
        {
            self.dirty.store(true, Ordering::Relaxed);
        }
        true
    }

    fn changed(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// Tell whoever follows download statuses that a job is gone.
    fn announce_removed(&self, mut job: DownloadJob) {
        let before = job.status;
        job.status = JobStatus::Cancelled;
        let _ = self.status_changes.send((job, before));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn new_id(&self) -> String {
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        format!("{millis:x}{:04x}", self.counter.fetch_add(1, Ordering::Relaxed) & 0xffff)
    }

    /// Give a job the album and artist it turned out to be.
    pub(crate) fn retitle(&self, id: &str, title: &str, artist: Option<&str>) {
        self.update(id, |job| {
            title.clone_into(&mut job.title);
            job.parent = artist.map(str::to_owned);
        });
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut DownloadJob)) {
        let changed = self.lock().iter_mut().find(|e| e.job.id == id).and_then(|entry| {
            let before = entry.job.status;
            f(&mut entry.job);
            entry.job.refresh();
            (entry.job.status != before).then(|| (entry.job.clone(), before))
        });
        self.changed();
        if let Some(change) = changed {
            let _ = self.status_changes.send(change);
        }
    }

    /// Status, review state and the review itself, when there is one.
    pub fn review(&self, id: &str) -> Option<(JobStatus, ReviewState, Option<Checked>)> {
        self.lock().iter().find(|e| e.job.id == id).map(|e| (e.job.status, e.job.review, e.checked.clone()))
    }

    /// Who started a job: `None` if there's no such job, `Some(None)` for jobs from before accounts.
    pub fn owner(&self, id: &str) -> Option<Option<String>> {
        self.lock().iter().find(|e| e.job.id == id).map(|e| e.job.requested_by.clone())
    }

    /// What a fetch command left behind. Unlike a Soulseek job the status can't be
    /// worked out from the files: a fetch that got nothing has none.
    fn fetched(&self, id: &str, files: Vec<JobFile>, status: JobStatus, error: Option<String>) {
        self.fetched_saying(id, files, status, error, None);
    }

    /// [`Self::fetched`], with the downloader's own last line when it got nothing.
    fn fetched_saying(
        &self,
        id: &str,
        files: Vec<JobFile>,
        status: JobStatus,
        error: Option<String>,
        last_line: Option<String>,
    ) {
        let changed = self.lock().iter_mut().find(|e| e.job.id == id).map(|entry| {
            let before = entry.job.status;
            entry.job.files = files;
            entry.job.refresh();
            entry.job.status = status;
            entry.job.error.clone_from(&error);
            entry.job.last_line = last_line;
            if let Some(error) = error {
                entry.job.files.iter_mut().for_each(|f| f.error = Some(error.clone()));
            }
            (entry.job.clone(), before)
        });
        self.changed();
        if let Some(change) = changed {
            let _ = self.status_changes.send(change);
        }
    }

    pub fn mark_imported(&self, id: &str, folder: &str) {
        let changed = self.lock().iter_mut().find(|e| e.job.id == id).map(|entry| {
            let before = entry.job.status;
            entry.job.status = JobStatus::Imported;
            entry.job.import_queued = false;
            entry.job.import_error = None;
            entry.queued_by = None;
            entry.resume_import = false;
            entry.job.imported_to = Some(folder.to_owned());
            entry.job.imported_at = Some(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
            // What the import wrote, from the plan it carried out.
            let files = entry.checked.take().map_or_else(Vec::new, |checked| {
                checked.plan.tracks.into_iter().filter(|t| !t.skip).map(|t| t.destination).collect()
            });
            (entry.job.clone(), before, files)
        });
        self.changed();
        if let Some((job, before, files)) = changed {
            let _ = self.status_changes.send((job.clone(), before));
            let _ = self.arrivals.send(Arrived { job, files });
        }
    }

    /// Give job `id` status `status` as if it had got there by itself, for tests elsewhere.
    #[cfg(test)]
    pub(crate) fn set_status(&self, id: &str, status: JobStatus) {
        let changed = self.lock().iter_mut().find(|e| e.job.id == id).map(|entry| {
            let before = entry.job.status;
            entry.job.status = status;
            (entry.job.clone(), before)
        });
        if let Some(change) = changed {
            let _ = self.status_changes.send(change);
        }
    }

    /// Add a job as it would be after its checks, for tests elsewhere.
    #[cfg(test)]
    pub(crate) fn insert_checked(&self, job: DownloadJob, checked: Option<Checked>) {
        let review = if checked.is_some() { ReviewState::Ready } else { ReviewState::Failed };
        let mut entry = Entry::new(DownloadJob { review, ..job }, watch::channel(false).0);
        entry.checked = checked;
        self.lock().push(entry);
    }

    fn set_review(&self, id: &str, state: ReviewState, checked: Option<Checked>) {
        if let Some(entry) = self.lock().iter_mut().find(|e| e.job.id == id) {
            entry.job.review = state;
            entry.checked = checked;
        }
        self.changed();
    }

    /// Stop a running job, keeping what arrived. False if it isn't running.
    pub(crate) fn cancel(&self, id: &str) -> bool {
        self.lock()
            .iter()
            .find(|e| e.job.id == id && matches!(e.job.status, JobStatus::Queued | JobStatus::Downloading))
            .is_some_and(|e| e.cancel.send(true).is_ok())
    }

    /// Mark job `id` as waiting to be imported by `actor` once the library is free:
    /// false if it already was, or there's no such job.
    pub(crate) fn queue_import(&self, id: &str, actor: &str) -> bool {
        let queued = self.lock().iter_mut().find(|e| e.job.id == id).is_some_and(|entry| {
            if entry.job.import_queued {
                return false;
            }
            entry.job.import_queued = true;
            entry.job.import_error = None;
            entry.queued_by = Some(actor.to_owned());
            entry.rechecked = false;
            true
        });
        self.changed();
        queued
    }

    /// Job `id` is no longer waiting to be imported: it went in, or couldn't, and why
    /// not when it couldn't.
    pub(crate) fn unqueue_import(&self, id: &str, failed: Option<String>) {
        if let Some(entry) = self.lock().iter_mut().find(|e| e.job.id == id) {
            entry.job.import_queued = false;
            entry.queued_by = None;
            entry.resume_import = false;
            if failed.is_some() {
                entry.job.import_error = failed;
            }
        }
        self.changed();
    }

    /// The library changed under job `id`'s waiting import: it goes in once the job is
    /// checked again, if that check allows it. Once per tap.
    pub(crate) fn import_after_recheck(&self, id: &str) {
        let mut jobs = self.lock();
        let Some(entry) = jobs.iter_mut().find(|e| e.job.id == id) else { return };
        if entry.job.import_queued && entry.queued_by.is_some() && !entry.rechecked {
            entry.rechecked = true;
            entry.resume_import = true;
            entry.rechecks += 1;
        }
    }

    /// How many times job `id`'s waiting imports were sent to be checked again.
    pub(crate) fn import_rechecks(&self, id: &str) -> u32 {
        self.lock().iter().find(|e| e.job.id == id).map_or(0, |e| e.rechecks)
    }

    /// Someone tapped Import by hand: an old reason it didn't go in no longer stands.
    pub(crate) fn clear_import_error(&self, id: &str) {
        if let Some(entry) = self.lock().iter_mut().find(|e| e.job.id == id && e.job.import_error.is_some()) {
            entry.job.import_error = None;
            self.changed();
        }
    }

    /// Who an import that was waiting when delune stopped is for, once: it's then
    /// either carried on or given up.
    pub(crate) fn take_resumed_import(&self, id: &str) -> Option<String> {
        let mut jobs = self.lock();
        let entry = jobs.iter_mut().find(|e| e.job.id == id && e.resume_import)?;
        entry.resume_import = false;
        entry.queued_by.clone()
    }

    /// Imports waiting for the library, by job, with who asked.
    fn import_queue(&self) -> std::collections::BTreeMap<String, String> {
        self.lock()
            .iter()
            .filter(|e| e.job.import_queued)
            .filter_map(|e| Some((e.job.id.clone(), e.queued_by.clone()?)))
            .collect()
    }

    /// Give job `id` what a check found, as if it had just been checked, for tests elsewhere.
    #[cfg(test)]
    pub(crate) fn set_checked(&self, id: &str, checked: Option<Checked>) {
        let state = if checked.is_some() { ReviewState::Ready } else { ReviewState::Failed };
        self.set_review(id, state, checked);
    }

    /// One job, as it is now.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<DownloadJob> {
        self.lock().iter().find(|e| e.job.id == id).map(|e| e.job.clone())
    }

    /// Someone accepted a job's album faults: it may be imported despite them.
    pub(crate) fn accept_faults(&self, id: &str) -> bool {
        let mut jobs = self.lock();
        let Some(entry) = jobs.iter_mut().find(|e| e.job.id == id) else { return false };
        entry.job.faults_accepted = true;
        if let Some(checked) = &mut entry.checked
            && checked.report.blocked_reason.as_deref().is_some_and(|r| r.starts_with(review::FAULTS_BLOCK))
        {
            checked.report.blocked_reason = None;
        }
        drop(jobs);
        self.changed();
        true
    }

    /// Someone said a job's songs are the rest of the album in `folder`.
    pub(crate) fn join_to(&self, id: &str, folder: &str) {
        self.update(id, |job| job.join_to = Some(folder.to_owned()));
    }

    /// Someone said a job's songs go after the album in `folder`, numbered on from it.
    pub(crate) fn put_after(&self, id: &str, folder: &str) {
        self.update(id, |job| job.put_after = Some(folder.to_owned()));
    }

    /// A join that would crowd the album was refused: the job is as before it.
    pub(crate) fn unjoin(&self, id: &str) {
        self.update(id, |job| {
            job.join_to = None;
            job.put_after = None;
        });
    }

    #[must_use]
    pub fn list(&self) -> Vec<DownloadJob> {
        let mut jobs: Vec<DownloadJob> = self.lock().iter().map(|e| e.job.clone()).collect();
        jobs.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        jobs
    }
}

/// `GET /api/v1/downloads`: your downloads, or everyone's if you may approve.
#[utoipa::path(
    get,
    operation_id = "downloads_list",
    path = "/api/v1/downloads",
    tag = "downloads",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::DownloadJob>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<DownloadJob>> {
    Json(app.downloads.list().into_iter().filter(|job| user.can_see(job.requested_by.as_deref())).collect())
}

/// `POST /api/v1/downloads`
#[utoipa::path(
    post,
    operation_id = "downloads_create",
    path = "/api/v1/downloads",
    tag = "downloads",
    request_body = delune_core::api::DownloadJobRequest,
    responses(
        (status = 201, description = "Started", body = delune_core::api::DownloadJob),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 400, description = "Bad request", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn create(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(request): Json<DownloadJobRequest>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.download, "download") {
        return denied;
    }
    if let Some(refused) = crate::quotas::refuse(&app, &user.username, true) {
        return refused;
    }
    let mut request = request;
    request.target_album = match crate::library::check_target(&app, &user, request.target_album).await {
        Ok(target) => target,
        Err(refused) => return *refused,
    };
    match begin(&app, request, &user.username) {
        Ok(job) => (StatusCode::CREATED, Json(job)).into_response(),
        Err((status, code, message)) => error(status, code, &message),
    }
}

/// Create and start a download job for `requested_by`.
///
/// # Errors
///
/// The status, code and message to report when the request can't be started.
pub fn begin(
    app: &AppState,
    request: DownloadJobRequest,
    requested_by: &str,
) -> Result<DownloadJob, (StatusCode, &'static str, String)> {
    begin_with(app, request, requested_by, None)
}

/// [`begin`], for an album hunt: the job remembers the hunt, which checks the album
/// once it arrives and decides what happens next.
///
/// # Errors
///
/// The status, code and message to report when the request can't be started.
pub fn begin_with(
    app: &AppState,
    request: DownloadJobRequest,
    requested_by: &str,
    hunt_id: Option<String>,
) -> Result<DownloadJob, (StatusCode, &'static str, String)> {
    let Some(client) = app.soulseek.clone() else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "soulseek-not-configured",
            "Soulseek isn't set up, so nothing can be downloaded.".into(),
        ));
    };
    if request.files.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "no-files", "Choose at least one file to download.".into()));
    }
    if let Some(stray) = request.files.iter().find(|f| !within(folder_of(&f.path), &request.folder)) {
        return Err((
            StatusCode::BAD_REQUEST,
            "file-outside-folder",
            format!("{} isn't in the folder being downloaded.", stray.path),
        ));
    }

    let id = app.downloads.new_id();
    let job = DownloadJob {
        id: id.clone(),
        username: request.username.clone(),
        folder: request.folder.clone(),
        title: request.title,
        parent: request.parent,
        created_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        status: JobStatus::Queued,
        files: request
            .files
            .iter()
            .map(|f| JobFile {
                path: f.path.clone(),
                name: staging_name(&request.folder, &f.path),
                size: f.size,
                status: FileStatus::Waiting,
                bytes: 0,
                place_in_queue: None,
                error: None,
            })
            .collect(),
        bytes: 0,
        total_bytes: request.files.iter().map(|f| f.size).sum(),
        review: ReviewState::Waiting,
        requested_by: Some(requested_by.to_owned()),
        imported_to: None,
        imported_at: None,
        priority: 0,
        waiting_for_slot: None,
        error: None,
        hunt_id,
        faults_accepted: false,
        join_to: None,
        put_after: None,
        finding_another: false,
        last_line: None,
        target_album: request.target_album,
        import_queued: false,
        import_error: None,
    };
    let (cancel, cancel_rx) = watch::channel(false);
    app.downloads.lock().push(Entry::new(job.clone(), cancel));
    app.downloads.changed();
    tracing::info!(%id, username = %request.username, folder = %request.folder, files = job.files.len(), "download job created");
    crate::events::changed(app, crate::events::Topic::Downloads);
    start(app, client, &job, cancel_rx);
    Ok(job)
}

/// Start a job that something other than Soulseek fills in, such as a fetch command.
/// A job fetched by a command or from Bandcamp rather than downloaded from a peer;
/// only Soulseek downloads name a folder.
pub(crate) fn is_external(job: &DownloadJob) -> bool {
    job.folder.is_empty()
}

/// Begin a fetch job. The receiver turns `true` when someone stops it.
#[must_use]
pub fn begin_external(
    app: &AppState,
    source: &str,
    title: &str,
    artist: Option<&str>,
    requested_by: &str,
) -> (DownloadJob, watch::Receiver<bool>) {
    begin_fetch(app, source, title, artist, requested_by, None)
}

/// [`begin_external`], tied to album hunt `hunt_id` when there is one: the hunt then
/// checks and speaks for the job.
pub(crate) fn begin_fetch(
    app: &AppState,
    source: &str,
    title: &str,
    artist: Option<&str>,
    requested_by: &str,
    hunt_id: Option<String>,
) -> (DownloadJob, watch::Receiver<bool>) {
    let id = app.downloads.new_id();
    // Just the program's name; the full path would read oddly in "Downloading from…".
    let name = Path::new(source).file_name().and_then(|n| n.to_str()).unwrap_or(source);
    let job = DownloadJob {
        id,
        username: name.to_owned(),
        folder: String::new(),
        title: title.to_owned(),
        parent: artist.map(str::to_owned),
        created_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        status: JobStatus::Downloading,
        files: Vec::new(),
        bytes: 0,
        total_bytes: 0,
        review: ReviewState::Waiting,
        requested_by: Some(requested_by.to_owned()),
        imported_to: None,
        imported_at: None,
        priority: 0,
        waiting_for_slot: None,
        error: None,
        hunt_id,
        faults_accepted: false,
        join_to: None,
        put_after: None,
        finding_another: false,
        last_line: None,
        target_album: None,
        import_queued: false,
        import_error: None,
    };
    let (cancel, cancelled) = watch::channel(false);
    app.downloads.lock().push(Entry::new(job.clone(), cancel));
    app.downloads.changed();
    (job, cancelled)
}

/// Aim job `id` at library album `target`, checked already (see
/// [`crate::library::check_target`]): its tracks join that album.
pub(crate) fn aim(app: &AppState, id: &str, target: Option<delune_core::api::TargetAlbum>) -> Option<DownloadJob> {
    if target.is_some() {
        app.downloads.update(id, |job| job.target_album = target);
    }
    app.downloads.get(id)
}

/// Run a fetch for job `id` until it finishes or someone stops it, then record the outcome.
pub async fn run_external(
    app: &AppState,
    id: &str,
    cancelled: watch::Receiver<bool>,
    work: impl std::future::Future<Output = Result<(), String>>,
) {
    run_fetch(app, id, cancelled, async { work.await.map(|()| None) }).await;
}

/// [`run_external`] for the outside downloader, whose work says how it ended, to
/// explain a fetch that left nothing.
pub(crate) async fn run_fetch(
    app: &AppState,
    id: &str,
    mut cancelled: watch::Receiver<bool>,
    work: impl std::future::Future<Output = Result<Option<crate::external::Ending>, String>>,
) {
    let stop = async {
        while !*cancelled.borrow() {
            if cancelled.changed().await.is_err() {
                // The job was removed; nobody is waiting for the result.
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        outcome = work => finish_fetch(app, id, outcome).await,
        () = stop => stopped_external(app, id),
    }
}

/// Someone stopped a fetch before it finished. Dropping the work stops it: a command
/// is killed, a transfer is abandoned.
fn stopped_external(app: &AppState, id: &str) {
    app.downloads.fetched(id, Vec::new(), JobStatus::Cancelled, Some("Stopped.".into()));
    crate::events::changed(app, crate::events::Topic::Downloads);
}

/// A fetch command finished: list what it left and send the job on to review.
pub async fn finish_external(app: &AppState, id: &str, outcome: Result<(), String>) {
    finish_fetch(app, id, outcome.map(|()| None)).await;
}

/// [`finish_external`], with how the fetch ended when it says.
async fn finish_fetch(app: &AppState, id: &str, ending: Result<Option<crate::external::Ending>, String>) {
    let outcome = ending.as_ref().map(|_| ()).map_err(Clone::clone);
    let staging = staging_dir(&app.data_dir, id);
    let found = tokio::task::spawn_blocking({
        let staging = staging.clone();
        move || collect(&staging)
    })
    .await
    .unwrap_or_default();
    let status = crate::external::status_of(found.len(), &outcome);
    let last_line = match &ending {
        Ok(Some(ending)) if found.is_empty() => ending.said.clone(),
        _ => None,
    };
    let reason = match &outcome {
        Err(reason) => Some(reason.clone()),
        Ok(()) if found.is_empty() => Some(match &ending {
            Ok(Some(ending)) => {
                let name = app.downloads.get(id).map(|job| job.username).unwrap_or_default();
                crate::external::left_nothing(if name.is_empty() { "The downloader" } else { &name }, ending)
            }
            _ => crate::external::NO_MUSIC.to_owned(),
        }),
        Ok(()) => None,
    };
    if let Some(reason) = &reason {
        tracing::warn!(%id, %reason, last_line = last_line.as_deref().unwrap_or(""), "fetch command didn't work out");
    }
    let files = found
        .iter()
        .map(|(name, size)| JobFile {
            path: name.clone(),
            name: name.clone(),
            size: *size,
            status: if status == JobStatus::Ready { FileStatus::Done } else { FileStatus::Failed },
            bytes: *size,
            place_in_queue: None,
            error: reason.clone(),
        })
        .collect();
    app.downloads.fetched_saying(id, files, status, reason, last_line);
    if status == JobStatus::Ready {
        let job = app.downloads.list().into_iter().find(|j| j.id == id);
        if let Some(job) = job {
            recheck(app, &job);
        }
    }
}

/// Files a fetch left in the staging folder, by name and size, deepest paths flattened.
fn collect(staging: &Path) -> Vec<(String, u64)> {
    let mut files = Vec::new();
    let mut folders = vec![staging.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let Some(name) = path.strip_prefix(staging).ok().and_then(|p| p.to_str()).map(str::to_owned) else {
                continue;
            };
            let size = entry.metadata().map_or(0, |m| m.len());
            files.push((name, size));
        }
    }
    files.sort();
    files
}

/// Download a job's remaining files, then check them for review.
fn start(app: &AppState, client: delune_soulseek::Client, job: &DownloadJob, cancel: watch::Receiver<bool>) {
    let context = ReleaseContext {
        artist: job.parent.clone(),
        album: job.title.clone(),
        source: "Soulseek".into(),
        ..ReleaseContext::default()
    };
    let staging = staging_dir(&app.data_dir, &job.id);
    let downloads = app.downloads.clone();
    let (id, username, files) = (job.id.clone(), job.username.clone(), job.files.clone());
    let app = app.clone();
    let run = downloads.lock().iter().find(|e| e.job.id == id).map(|e| e.run.clone()).unwrap_or_default();
    tokio::spawn(async move {
        let mut cancel = cancel;
        let held = run.lock().await;
        if !downloads.wait_for_slot(&id, &mut cancel).await {
            downloads.update(&id, |job| job.status = JobStatus::Cancelled);
            return;
        }
        run_job(&downloads, client, &id, username, files, staging.clone(), cancel).await;
        downloads.release_slot(&id);
        drop(held);
        let ready = downloads.review(&id).is_some_and(|(status, ..)| status == JobStatus::Ready);
        if ready {
            let _settling = downloads.settle(&id);
            check_job(&app, &id, staging, context).await;
            if crate::hunts::checked(&app, &id).await {
                crate::review::auto_import(&app, &id).await;
            }
        }
    });
}

/// Pick up where saved jobs left off: resume unfinished downloads and redo
/// reviews. Call once at startup.
pub fn resume(app: &AppState) {
    tidy(app);
    let pending: Vec<(DownloadJob, watch::Receiver<bool>)> = {
        let mut jobs = app.downloads.lock();
        jobs.iter_mut()
            .filter(|e| matches!(e.job.status, JobStatus::Queued | JobStatus::Downloading | JobStatus::Ready))
            .map(|e| {
                let (cancel, rx) = watch::channel(false);
                e.cancel = cancel;
                (e.job.clone(), rx)
            })
            .collect()
    };
    for (job, cancel) in pending {
        if job.status == JobStatus::Ready {
            recheck(app, &job);
        } else if let Some(client) = app.soulseek.clone() {
            tracing::info!(id = %job.id, title = %job.title, "resuming download");
            start(app, client, &job, cancel);
        }
    }
}

/// Finished jobs are kept this long after they finish, then forgotten.
const KEEP_FINISHED: u64 = 60 * 24 * 60 * 60;

/// Forget long-finished jobs, and what album hunts left behind: a hunt that's over
/// needs none of its stopped copies, one still going only its last, and of that only
/// the tracks that arrived whole. Then sweep the staging folder: anything no job owns
/// is left from before, older than every job that's still live.
fn tidy(app: &AppState) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let hunts = app.hunts.snapshot();
    let (kept, trimmed) = {
        let mut jobs = app.downloads.lock();
        let before = jobs.len();
        jobs.retain(|e| {
            let finished = matches!(e.job.status, JobStatus::Imported | JobStatus::Failed | JobStatus::Cancelled);
            let at = e.job.imported_at.unwrap_or(e.job.created_at);
            !finished || now.saturating_sub(at) < KEEP_FINISHED
        });
        if jobs.len() != before {
            tracing::info!(forgotten = before - jobs.len(), "forgot long-finished downloads");
        }
        let before = jobs.len();
        jobs.retain(|e| !left_by_hunt(&e.job, &hunts));
        if jobs.len() != before {
            tracing::info!(forgotten = before - jobs.len(), "forgot what album hunts left behind");
        }
        let trimmed: Vec<(String, Vec<String>)> = jobs
            .iter()
            .filter(|e| e.job.hunt_id.is_some() && matches!(e.job.status, JobStatus::Failed | JobStatus::Cancelled))
            .map(|e| {
                let unfinished = e.job.files.iter().filter(|f| f.status != FileStatus::Done).map(|f| f.name.clone());
                (e.job.id.clone(), unfinished.collect())
            })
            .collect();
        (jobs.iter().map(|e| e.job.id.clone()).collect::<std::collections::HashSet<String>>(), trimmed)
    };
    app.downloads.changed();
    let staging = app.data_dir.join("staging");
    tokio::task::spawn_blocking(move || sweep(&staging, &kept, &trimmed));
}

/// Whether a stopped job is one an album hunt has no more use for.
fn left_by_hunt(job: &DownloadJob, hunts: &[delune_core::api::Hunt]) -> bool {
    use delune_core::api::HuntStatus;
    let Some(hunt_id) = &job.hunt_id else { return false };
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
        return false;
    }
    let Some(hunt) = hunts.iter().find(|h| &h.id == hunt_id) else { return true };
    match hunt.status {
        HuntStatus::Done => true,
        // Stopped from Downloads: kept, like any stopped download, until someone clears it.
        HuntStatus::Cancelled => false,
        _ => hunt
            .attempts
            .iter()
            .rev()
            .find(|a| !a.job_id.is_empty() && a.free.is_none())
            .is_none_or(|a| a.job_id != job.id),
    }
}

/// Delete what's in `staging` that no job in `kept` owns, and the named unfinished
/// files of the stopped hunt copies in `trimmed`.
fn sweep(staging: &Path, kept: &std::collections::HashSet<String>, trimmed: &[(String, Vec<String>)]) {
    let Ok(entries) = std::fs::read_dir(staging) else { return };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if kept.contains(&name) {
            continue;
        }
        let path = entry.path();
        let removed = if entry.file_type().is_ok_and(|t| t.is_dir()) {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(error) = removed {
            tracing::warn!(%error, entry = %name, "couldn't remove something left in staging");
        }
    }
    for (id, names) in trimmed {
        for name in names {
            remove_staged(&staging.join(id), name);
        }
    }
}

/// Check a finished job again, for example after the naming template changed.
pub(crate) fn recheck(app: &AppState, job: &DownloadJob) {
    let context = ReleaseContext {
        artist: job.parent.clone(),
        album: job.title.clone(),
        source: "Soulseek".into(),
        ..ReleaseContext::default()
    };
    let (id, staging) = (job.id.clone(), staging_dir(&app.data_dir, &job.id));
    let app = app.clone();
    tokio::spawn(async move {
        let _settling = app.downloads.settle(&id);
        check_job(&app, &id, staging, context).await;
        // Fetched jobs and restarts come through here too.
        after_recheck(&app, &id).await;
    });
}

/// Check a finished job again now, waiting for it.
pub(crate) async fn check_again(app: &AppState, id: &str) {
    let Some(job) = app.downloads.get(id) else { return };
    let context = ReleaseContext {
        artist: job.parent.clone(),
        album: job.title.clone(),
        source: "Soulseek".into(),
        ..ReleaseContext::default()
    };
    let _settling = app.downloads.settle(id);
    check_job(app, id, staging_dir(&app.data_dir, id), context).await;
}

/// A job was checked again: an import someone tapped before a restart carries on if
/// the check still allows it; otherwise it may import itself, as after any check.
pub(crate) async fn after_recheck(app: &AppState, id: &str) {
    let auto = crate::hunts::checked(app, id).await;
    if let Some(actor) = app.downloads.take_resumed_import(id) {
        crate::review::resume_import(app, id, &actor).await;
    } else if auto {
        crate::review::auto_import(app, id).await;
    }
}

/// Check every album waiting in review again, so planned paths follow new naming settings.
pub fn recheck_reviews(app: &AppState) {
    let ready: Vec<DownloadJob> = app
        .downloads
        .lock()
        .iter()
        .filter(|e| e.job.status == JobStatus::Ready && e.job.review != ReviewState::Checking)
        .map(|e| e.job.clone())
        .collect();
    for job in &ready {
        recheck(app, job);
    }
}

/// `POST /api/v1/downloads/{id}/stop`: stop downloading but keep what arrived, to resume later.
#[utoipa::path(
    post,
    operation_id = "downloads_stop",
    path = "/api/v1/downloads/{id}/stop",
    tag = "downloads",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 204, description = "Done"),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn stop(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let stopped = {
        let jobs = app.downloads.lock();
        jobs.iter()
            .find(|e| e.job.id == id && user.can_remove(e.job.requested_by.as_deref()))
            .filter(|e| matches!(e.job.status, JobStatus::Queued | JobStatus::Downloading))
            .map(|e| e.cancel.send(true).is_ok())
    };
    match stopped {
        Some(_) => StatusCode::NO_CONTENT.into_response(),
        None => error(StatusCode::CONFLICT, "not-running", "That download isn't running."),
    }
}

/// `POST /api/v1/downloads/{id}/resume`: start a stopped or failed download again,
/// keeping finished files and resuming partial ones.
#[utoipa::path(
    post,
    operation_id = "downloads_resume_one",
    path = "/api/v1/downloads/{id}/resume",
    tag = "downloads",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 403, description = "Over quota", body = delune_core::api::ApiError),
        (status = 200, description = "OK", body = delune_core::api::DownloadJob),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn resume_one(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let external = app.downloads.lock().iter().any(|e| e.job.id == id && is_external(&e.job));
    if external {
        return error(
            StatusCode::CONFLICT,
            "fetch-again",
            "This came from a fetch, not Soulseek. Fetch it again from where you found it.",
        );
    }
    let Some(client) = app.soulseek.clone() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "soulseek-not-configured", "Soulseek isn't set up.");
    };
    if let Some(refused) = own_restart_refusal(&app, &user, &id) {
        return refused;
    }
    if app.downloads.get(&id).is_some_and(|job| crate::hunts::looks_after(&app, &job)) {
        return error(StatusCode::CONFLICT, "hunting", "Its album hunt is on it.");
    }
    let visible = app.downloads.lock().iter().any(|e| e.job.id == id && user.can_see(e.job.requested_by.as_deref()));
    if !visible {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    }
    let Some(restarted) = app.downloads.restart(&id) else {
        return error(StatusCode::CONFLICT, "not-stopped", "That download is already running or finished.");
    };
    let (job, cancel_rx) = restarted;
    tracing::info!(%id, by = %user.username, "download resumed");
    start(&app, client, &job, cancel_rx);
    Json(job).into_response()
}

impl Downloads {
    /// Set stopped or failed job `id` going again: finished files are kept, the rest
    /// wait their turn. `None` unless it was stopped or failed.
    pub(crate) fn restart(&self, id: &str) -> Option<(DownloadJob, watch::Receiver<bool>)> {
        let restarted = {
            let mut jobs = self.lock();
            let entry = jobs.iter_mut().find(|e| e.job.id == id)?;
            if !matches!(entry.job.status, JobStatus::Failed | JobStatus::Cancelled) {
                return None;
            }
            for file in &mut entry.job.files {
                if file.status != FileStatus::Done {
                    file.status = FileStatus::Waiting;
                    file.error = None;
                    file.place_in_queue = None;
                }
            }
            entry.job.status = JobStatus::Queued;
            entry.job.refresh();
            let (cancel, cancel_rx) = watch::channel(false);
            entry.cancel = cancel;
            (entry.job.clone(), cancel_rx)
        };
        self.changed();
        Some(restarted)
    }
}

/// Start failed download `id` again from the same person, as delune itself: the same
/// guards as Resume (Soulseek, not a fetch, not an album hunt's, whoever started it may
/// still download and is under their limit). Whether it started.
pub(crate) fn resume_by_itself(app: &AppState, id: &str) -> Result<(), &'static str> {
    let client = app.soulseek.clone().ok_or("soulseek-not-configured")?;
    let job = app.downloads.get(id).ok_or("gone")?;
    if job.status != JobStatus::Failed {
        return Err("not-failed");
    }
    if is_external(&job) || job.hunt_id.is_some() {
        return Err("not-plain");
    }
    let Some(owner) = job.requested_by.as_deref() else { return Err("no-owner") };
    if !app.accounts.person(owner).is_some_and(|p| p.permissions.download) {
        return Err("not-allowed");
    }
    // Starting a stopped download again counts like a new one, as when its owner does it.
    if crate::quotas::refusal(app, owner, true).is_some() {
        return Err("quota");
    }
    let (job, cancel_rx) = app.downloads.restart(id).ok_or("not-failed")?;
    tracing::info!(%id, "download resumed by itself: its sharer is back");
    start(app, client, &job, cancel_rx);
    Ok(())
}

/// `POST /api/v1/downloads/{id}/another-source`: search for the same release again and
/// start it from the next best person, skipping everyone it has already failed with.
/// Answers straight away; the search runs in the background (see `find_another`).
#[utoipa::path(
    post,
    operation_id = "downloads_another_source",
    path = "/api/v1/downloads/{id}/another-source",
    tag = "downloads",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 202, description = "Looking for someone else; the download, marked `finding_another`", body = delune_core::api::DownloadJob),
        (status = 403, description = "Not allowed, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 503, description = "Soulseek isn't set up", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn another_source(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.download, "download") {
        return denied;
    }
    let jobs = app.downloads.list();
    let Some(job) = jobs.iter().find(|j| j.id == id && user.can_see(j.requested_by.as_deref())) else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    if is_external(job) {
        return error(
            StatusCode::CONFLICT,
            "fetch-again",
            "This came from a fetch, not Soulseek. Fetch it again from where you found it.",
        );
    }
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
        return error(StatusCode::CONFLICT, "not-stopped", "That download is already running or finished.");
    }
    if crate::hunts::looks_after(&app, job) {
        return error(StatusCode::CONFLICT, "hunting", "Its album hunt is on it.");
    }
    let Some(client) = app.soulseek.clone() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "soulseek-not-configured", "Soulseek isn't set up.");
    };
    if let Some(refused) = own_restart_refusal(&app, &user, &id) {
        return refused;
    }

    if job.finding_another {
        return (StatusCode::ACCEPTED, Json(job.clone())).into_response();
    }
    // Marked now, searched in the background: the answer comes as a new download, or
    // as this one's `error` saying why there's none.
    app.downloads.update(&id, |j| {
        j.finding_another = true;
        j.error = None;
    });
    crate::events::changed(&app, crate::events::Topic::Downloads);
    let marked = app.downloads.get(&id).unwrap_or_else(|| job.clone());
    let (app, actor) = (app.clone(), user.username.clone());
    tokio::spawn(async move {
        let outcome = find_another(&app, &client, &actor, &id).await;
        app.downloads.update(&id, |j| {
            j.finding_another = false;
            if let Err(reason) = outcome {
                j.error = Some(reason);
            }
        });
        crate::events::changed(&app, crate::events::Topic::Downloads);
    });
    (StatusCode::ACCEPTED, Json(marked)).into_response()
}

/// The release a stopped download is a copy of, when delune knows it: its hunt's
/// tracklist (not a guess from copies on offer), or the release of the wishlist item
/// that started it. None for a download someone picked by hand.
async fn known_release_tracks(app: &AppState, job: &DownloadJob) -> Option<u32> {
    if let Some(hunt) = job.hunt_id.as_deref().and_then(|id| app.hunts.get(id)) {
        return hunt_release_tracks(hunt.tracks.len(), hunt.tracks_guessed);
    }
    // A stopped download frees its wishlist item, but the item still holds the copy it started.
    let item = app.wishlist.snapshot().into_iter().find(|i| {
        i.download_id.as_deref() == Some(job.id.as_str())
            || i.best.as_ref().is_some_and(|b| b.username == job.username && b.folder == job.folder)
    })?;
    if item.track.is_some() {
        return None;
    }
    crate::wishlist::release_tracks(app, item.artist.as_deref(), item.album.as_deref()?).await
}

/// A hunt's track count, when its tracklist is the release's own and not a guess.
fn hunt_release_tracks(tracks: usize, guessed: bool) -> Option<u32> {
    if guessed {
        return None;
    }
    u32::try_from(tracks).ok().filter(|&n| n > 0)
}

/// What another copy of a stopped download with `stopped_tracks` files must have to
/// count as complete: the release's tracklist when it's known, else about as many
/// tracks as the stopped copy.
fn other_copy_bar(stopped_tracks: usize, release_tracks: Option<u32>) -> FullRelease {
    match release_tracks.filter(|&n| n > 0) {
        Some(n) => FullRelease::Tracklist(n),
        None => FullRelease::Typical(u32::try_from(stopped_tracks).unwrap_or(u32::MAX)),
    }
}

/// Search for stopped download `id` again as `actor` and start it from the next best
/// person, for whoever started it. `Err` is why not, in a line.
async fn find_another(
    app: &AppState,
    client: &delune_soulseek::Client,
    actor: &str,
    id: &str,
) -> Result<DownloadJob, String> {
    // Still allowed, and the same stopped download someone asked about.
    if !app.accounts.person(actor).is_some_and(|p| p.permissions.download) {
        return Err("You can't download any more. Ask an admin.".into());
    }
    let jobs = app.downloads.list();
    let Some(job) = jobs.iter().find(|j| j.id == id && matches!(j.status, JobStatus::Failed | JobStatus::Cancelled))
    else {
        return Err("That download changed meanwhile.".into());
    };
    let query = search_query(job.parent.as_deref(), &job.title);
    let mut search = client.search(&query).await.map_err(|e| format!("Couldn't search Soulseek: {e}."))?;
    let mut found = Vec::new();
    while let Some(response) = search.next().await {
        found.extend(crate::search::candidates(&response));
    }

    let tried = already_tried(&jobs, job);
    found.retain(|c| c.audio_files > 0 && !tried.contains(&c.username));
    let names: Vec<&str> = found.iter().map(|c| c.username.as_str()).collect();
    let history = app.db.peers(&names);
    for candidate in &mut found {
        candidate.peer = history.get(&candidate.username).cloned();
    }
    let full = other_copy_bar(job.files.len(), known_release_tracks(app, job).await);
    found.sort_by(|a, b| Candidate::compare_with(a, b, full));

    // Tracks that arrived whole stay: someone else's copy only brings the rest.
    let (data_dir, stopped) = (app.data_dir.clone(), job.clone());
    let needed = tokio::task::spawn_blocking(move || still_needed(&data_dir, &stopped)).await;
    if let Ok(Some((missing, kept))) = needed
        && let Some((from, files)) =
            crate::hunts::pick_fill(&missing, kept, &found, &std::collections::HashSet::<(String, String)>::new())
    {
        match fill(app, id, &from.username, &from.folder, &files).await {
            Ok(job) => return Ok(job),
            Err(reason) => tracing::info!(%id, %reason, "couldn't finish the download; starting a whole copy"),
        }
    }
    let Some(best) = found.first() else {
        return Err("Nobody else is sharing this right now. Try again in a while.".into());
    };
    tracing::info!(%id, from = %job.username, to = %best.username, "download moved to another source");
    let request = DownloadJobRequest {
        username: best.username.clone(),
        folder: best.folder.clone(),
        title: best.title.clone(),
        parent: best.parent.clone(),
        files: best.files.iter().map(|f| RequestedFile { path: f.path.clone(), size: f.size }).collect(),
        // Still filling in the album it was aimed at.
        target_album: job.target_album.clone(),
    };
    let requested_by = job.requested_by.clone().unwrap_or_else(|| actor.to_owned());
    begin(app, request, &requested_by).map_err(|(_, _, message)| message)
}

/// Starting a stopped or failed download of your own again counts like a new one: it
/// didn't count while stopped. A hunt's download was counted with its hunt, and starting
/// someone else's again (as someone who may approve) counts against nobody.
fn own_restart_refusal(app: &AppState, user: &CurrentUser, id: &str) -> Option<Response> {
    let job = app.downloads.list().into_iter().find(|j| j.id == id)?;
    if job.hunt_id.is_some() || job.requested_by.as_deref() != Some(user.username.as_str()) {
        return None;
    }
    crate::quotas::refuse(app, &user.username, true)
}

/// Everyone this release has already been asked for and didn't come from: the job we're
/// replacing, plus anyone else a stopped job for the same title used.
fn already_tried(jobs: &[DownloadJob], job: &DownloadJob) -> Vec<String> {
    let same = |other: &DownloadJob| other.title.eq_ignore_ascii_case(&job.title) && other.parent == job.parent;
    jobs.iter()
        .filter(|other| {
            other.id == job.id || (same(other) && matches!(other.status, JobStatus::Failed | JobStatus::Cancelled))
        })
        .map(|other| other.username.clone())
        .collect()
}

/// `POST /api/v1/downloads/{id}/prioritise`: start this waiting download next.
#[utoipa::path(
    post,
    operation_id = "downloads_prioritise",
    path = "/api/v1/downloads/{id}/prioritise",
    tag = "downloads",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 204, description = "Done"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Can't right now", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn prioritise(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if app.downloads.owner(&id).is_none_or(|owner| !user.can_see(owner.as_deref())) {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    }
    if app.downloads.prioritise(&id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        error(StatusCode::CONFLICT, "not-waiting", "That download isn't waiting for a turn.")
    }
}

/// `DELETE /api/v1/downloads/{id}`: cancel if running, remove staged files, forget the job.
#[utoipa::path(
    delete,
    operation_id = "downloads_remove",
    path = "/api/v1/downloads/{id}",
    tag = "downloads",
    params(
        ("id" = String, Path),
    ),
    responses(
        (status = 204, description = "Done"),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let removed = {
        let mut jobs = app.downloads.lock();
        jobs.iter()
            .position(|e| e.job.id == id && user.can_remove(e.job.requested_by.as_deref()))
            .map(|i| jobs.remove(i))
    };
    let Some(entry) = removed else {
        return error(StatusCode::NOT_FOUND, "no-such-download", "That download doesn't exist.");
    };
    forget(&app, entry).await;
    StatusCode::NO_CONTENT.into_response()
}

/// `POST /api/v1/downloads/clear`: forget every finished (imported) or every failed and
/// stopped download this person may remove. Others' downloads stay unless they may delete.
#[utoipa::path(
    post,
    operation_id = "downloads_clear",
    path = "/api/v1/downloads/clear",
    tag = "downloads",
    request_body = delune_core::api::ClearDownloads,
    responses(
        (status = 200, description = "OK", body = delune_core::api::BulkResult),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn clear(State(app): State<AppState>, user: CurrentUser, Json(body): Json<ClearDownloads>) -> Response {
    let wanted = |status: JobStatus| match body.which {
        ClearWhich::Finished => status == JobStatus::Imported,
        ClearWhich::Failed => matches!(status, JobStatus::Failed | JobStatus::Cancelled),
    };
    let removed: Vec<Entry> = {
        let mut jobs = app.downloads.lock();
        let (gone, kept) = std::mem::take(&mut *jobs)
            .into_iter()
            .partition(|e| wanted(e.job.status) && user.can_remove(e.job.requested_by.as_deref()));
        *jobs = kept;
        gone
    };
    let count = u32::try_from(removed.len()).unwrap_or(u32::MAX);
    for entry in removed {
        forget(&app, entry).await;
    }
    tracing::info!(count, by = %user.username, which = ?body.which, "downloads cleared");
    Json(BulkResult { count }).into_response()
}

/// `POST /api/v1/downloads/pause-all`: stop every running download this person may stop.
/// Stopped downloads keep their files and can be resumed.
#[utoipa::path(
    post,
    operation_id = "downloads_pause_all",
    path = "/api/v1/downloads/pause-all",
    tag = "downloads",
    responses(
        (status = 200, description = "OK", body = delune_core::api::BulkResult),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn pause_all(State(app): State<AppState>, user: CurrentUser) -> Response {
    let count = {
        let jobs = app.downloads.lock();
        jobs.iter()
            .filter(|e| {
                matches!(e.job.status, JobStatus::Queued | JobStatus::Downloading)
                    && user.can_remove(e.job.requested_by.as_deref())
            })
            .inspect(|e| {
                e.cancel.send_replace(true);
            })
            .count()
    };
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    Json(BulkResult { count }).into_response()
}

/// Remove a job and its staged files: an album hunt is done with a copy it rejected.
pub(crate) async fn discard(app: &AppState, id: &str) {
    let removed = {
        let mut jobs = app.downloads.lock();
        jobs.iter().position(|e| e.job.id == id).map(|i| jobs.remove(i))
    };
    if let Some(entry) = removed {
        forget(app, entry).await;
    }
}

/// What a stopped download still needs from someone: the tracks that didn't arrive,
/// and the one quality of those that did. `None` when nothing whole arrived, every
/// track did, or the ones here aren't all one quality, so there's nothing to finish.
/// Reads the staged files; call from a blocking thread.
#[must_use]
pub(crate) fn still_needed(data_dir: &Path, job: &DownloadJob) -> Option<(Vec<album_check::ExpectedTrack>, Quality)> {
    let staging = staging_dir(data_dir, &job.id);
    let (here, missing): (Vec<&JobFile>, Vec<&JobFile>) =
        job.files.iter().partition(|f| f.status == FileStatus::Done && staging.join(&f.name).is_file());
    if here.is_empty() || missing.is_empty() {
        return None;
    }
    let qualities = here
        .iter()
        .map(|f| delune_library::inspect::properties(&staging.join(&f.name)).ok().map(|(q, _)| q))
        .collect::<Option<Vec<Quality>>>()?;
    if !album_check::same_quality(qualities.iter().copied()) {
        return None;
    }
    let tracks = missing
        .iter()
        .map(|f| {
            let track = crate::hunts::offered_file(&job.folder, &f.path, None, None);
            let (disc, position) = match (track.disc, track.number) {
                (Some(disc), n) => (disc, n.unwrap_or(0)),
                (None, Some(n)) if n > 100 => (n / 100, n % 100),
                (None, n) => (1, n.unwrap_or(0)),
            };
            album_check::ExpectedTrack { disc, position, title: track.title, duration_secs: None }
        })
        .collect();
    Some((tracks, qualities[0]))
}

/// Finish stopped download `id` from `username`'s `folder`: keep every file that
/// arrived whole, throw away the rest (partial bytes too, since they came from someone
/// else), and fetch `files` in their place. Waits for the job's last run to let go.
/// `Err` says why not, in a line.
pub(crate) async fn fill(
    app: &AppState,
    id: &str,
    username: &str,
    folder: &str,
    files: &[RequestedFile],
) -> Result<DownloadJob, String> {
    let Some(client) = app.soulseek.clone() else { return Err("Soulseek isn't set up.".into()) };
    let (job, cancel) = app.downloads.refill(&app.data_dir, id, username, folder, files).await?;
    app.downloads.changed();
    crate::events::changed(app, crate::events::Topic::Downloads);
    tracing::info!(%id, from = %username, files = files.len(), "finishing a download from someone else");
    start(app, client, &job, cancel);
    Ok(job)
}

impl Downloads {
    /// [`fill`]'s bookkeeping: the job as it now is, queued, and its new cancel switch.
    pub(crate) async fn refill(
        &self,
        data_dir: &Path,
        id: &str,
        username: &str,
        folder: &str,
        files: &[RequestedFile],
    ) -> Result<(DownloadJob, watch::Receiver<bool>), String> {
        if files.is_empty() || files.iter().any(|f| !within(folder_of(&f.path), folder)) {
            return Err("Those files aren't one folder.".into());
        }
        let run = self.lock().iter().find(|e| e.job.id == id).map(|e| e.run.clone());
        let Some(run) = run else { return Err("That download is gone.".into()) };
        let _stopped = run.lock().await;
        let staging = staging_dir(data_dir, id);
        let (job, cancel, dropped) = {
            let mut jobs = self.lock();
            let Some(entry) = jobs.iter_mut().find(|e| e.job.id == id) else {
                return Err("That download is gone.".into());
            };
            if is_external(&entry.job) || !matches!(entry.job.status, JobStatus::Failed | JobStatus::Cancelled) {
                return Err("That download is running or finished.".into());
            }
            let whole = |f: &JobFile| f.status == FileStatus::Done && staging.join(&f.name).is_file();
            let kept: Vec<JobFile> = entry.job.files.iter().filter(|f| whole(f)).cloned().collect();
            let names: Vec<String> = files.iter().map(|f| staging_name(folder, &f.path)).collect();
            let clash =
                names.iter().enumerate().any(|(i, n)| names[..i].contains(n) || kept.iter().any(|k| &k.name == n));
            if clash {
                return Err("Those files would land on ones already here.".into());
            }
            let dropped: Vec<String> = entry.job.files.iter().filter(|f| !whole(f)).map(|f| f.name.clone()).collect();
            entry.job.files = kept;
            entry.job.files.extend(files.iter().zip(names).map(|(f, name)| JobFile {
                path: f.path.clone(),
                name,
                size: f.size,
                status: FileStatus::Waiting,
                bytes: 0,
                place_in_queue: None,
                error: None,
            }));
            username.clone_into(&mut entry.job.username);
            folder.clone_into(&mut entry.job.folder);
            entry.job.status = JobStatus::Queued;
            entry.job.review = ReviewState::Waiting;
            entry.job.error = None;
            entry.job.finding_another = false;
            entry.job.refresh();
            entry.checked = None;
            let (cancel, cancel_rx) = watch::channel(false);
            entry.cancel = cancel;
            (entry.job.clone(), cancel_rx, dropped)
        };
        for name in &dropped {
            remove_staged(&staging, name);
        }
        Ok((job, cancel))
    }

    /// Once stopped download `id` has let go of its files, throw away what didn't
    /// arrive whole: partial files only ever pile up otherwise.
    pub(crate) async fn trim(&self, data_dir: &Path, id: &str) {
        let run = self.lock().iter().find(|e| e.job.id == id).map(|e| e.run.clone());
        let Some(run) = run else { return };
        let _stopped = run.lock().await;
        let unfinished: Vec<String> = self
            .lock()
            .iter()
            .find(|e| e.job.id == id && matches!(e.job.status, JobStatus::Failed | JobStatus::Cancelled))
            .map(|e| e.job.files.iter().filter(|f| f.status != FileStatus::Done).map(|f| f.name.clone()).collect())
            .unwrap_or_default();
        let staging = staging_dir(data_dir, id);
        for name in &unfinished {
            remove_staged(&staging, name);
        }
    }
}

/// Remove a staged file and its partial download, if they're there.
fn remove_staged(staging: &Path, name: &str) {
    let path = staging.join(name);
    let mut part = path.clone().into_os_string();
    part.push(".part");
    for path in [path, PathBuf::from(part)] {
        if let Err(error) = std::fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %path.display(), "couldn't remove a staged file");
        }
    }
}

/// Remove album hunt `hunt_id`'s downloads that stopped or failed, and their staged
/// files, except `keep`: what a hunt leaves when it ends or moves on.
pub(crate) async fn forget_stopped(app: &AppState, hunt_id: &str, keep: Option<&str>) {
    let stopped: Vec<String> = app
        .downloads
        .lock()
        .iter()
        .filter(|e| e.job.hunt_id.as_deref() == Some(hunt_id) && Some(e.job.id.as_str()) != keep)
        .filter(|e| matches!(e.job.status, JobStatus::Failed | JobStatus::Cancelled))
        .map(|e| e.job.id.clone())
        .collect();
    for id in stopped {
        discard(app, &id).await;
    }
}

async fn forget(app: &AppState, entry: Entry) {
    app.downloads.changed();
    app.downloads.wake_waiting();
    crate::events::changed(app, crate::events::Topic::Downloads);
    let _ = entry.cancel.send(true);
    app.downloads.announce_removed(entry.job.clone());
    // Job ids are generated here, so this path can't escape the staging folder.
    let staging = app.data_dir.join("staging").join(&entry.job.id);
    if let Err(error) = tokio::fs::remove_dir_all(&staging).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, path = %staging.display(), "couldn't remove staged files");
    }
}

/// Verify and plan a finished job so it can be reviewed.
async fn check_job(app: &AppState, id: &str, staging: PathBuf, mut context: ReleaseContext) {
    let downloads = &app.downloads;
    let (template, options) = app.naming.current();
    let library = LibrarySettings { library_dir: app.library.library_dir.clone(), template, options };
    downloads.set_review(id, ReviewState::Checking, None);
    let target = target_of(app, id);
    let alone = context.clone();
    let (note, unsure) = if let Some(target) = &target {
        (joining_target(app, &mut context, &library, target).await, None)
    } else {
        let confirmed = downloads.get(id).and_then(|job| job.put_after.or(job.join_to));
        joining_existing(app, &mut context, &library, &staging, confirmed).await
    };
    let mut joining = context.existing.is_some();
    context.after = joining && downloads.get(id).is_some_and(|job| job.put_after.is_some());
    // Maybe the rest of an album: what joining it would be, for putting these after it.
    let mut joined = None;
    if let Some(folder) = &unsure {
        let mut trial = alone.clone();
        joining_existing(app, &mut trial, &library, &staging, Some(folder.clone())).await;
        joined = trial.existing.is_some().then_some(trial);
    }
    let aimed = target.is_some();
    // What the library already has of the album counts towards it being whole.
    let had: Vec<album_check::OfferedTrack> = context
        .existing
        .iter()
        .flat_map(|e| &e.tracks)
        .map(|t| album_check::OfferedTrack {
            title: t.title.clone(),
            number: t.track,
            disc: t.disc,
            duration_secs: None,
            quality: None,
        })
        .collect();
    let result = tokio::task::spawn_blocking(move || {
        let mut checked = review::check(&staging, &context, &library)?;
        let mut joined = joined;
        let mut rest_of = None;
        // Joined as they are, two songs would share a track: held as maybe the rest
        // instead, to import as its own album or put after the album. Only a download
        // aimed at the album has nowhere else to go.
        if checked.plan.crowded && !aimed && !context.after {
            rest_of = context.existing.as_ref().map(|e| e.folder.clone());
            checked = review::check(&staging, &alone, &library)?;
            joined = Some(context.clone());
        }
        let crowded = match &joined {
            Some(joined) => {
                rest_of.is_some() || review::check(&staging, joined, &library).is_ok_and(|c| c.plan.crowded)
            }
            None => checked.plan.crowded,
        };
        if crowded {
            checked.report.put_after = review::put_after(&staging, joined.as_ref().unwrap_or(&context), &library);
        }
        Ok::<_, std::io::Error>((checked, rest_of))
    })
    .await;
    let result = result.map(|checked| {
        checked.map(|(checked, rest_of)| {
            if rest_of.is_some() {
                joining = false;
            }
            (checked, rest_of)
        })
    });
    match result {
        Ok(Ok((mut checked, rest_of))) => {
            let unsure = unsure.or(rest_of);
            // An album hunt promises the whole release, joining the library's copy or
            // not. Other downloads adding tracks to an album the library has aren't
            // checked against its tracklist: the rest are already there.
            // Music someone adds themselves is held to what delune would share: the
            // whole album, its tracklist found, lossless only.
            let upload = downloads.get(id).is_some_and(|job| crate::uploads::is_upload(&job));
            let release = crate::hunts::release_of_job(app, id);
            let whole = release.is_some() || upload;
            let expected = match release {
                Some(release) => release,
                None if joining && !upload => Vec::new(),
                None => crate::hunts::expected_tracks(app, id, &checked.report).await,
            };
            let accepted = downloads.get(id).is_some_and(|job| job.faults_accepted);
            let album = review::Album { expected: &expected, had: if whole { &had } else { &[] }, whole };
            review::apply_faults(&mut checked, &album, accepted);
            if upload {
                review::apply_lossless_only(&mut checked, accepted);
            }
            // An outside downloader is a black box: its track count is checked too.
            if let Some(expected) = crate::hunts::fallback_track_count(app, id) {
                review::apply_track_count(&mut checked, expected, accepted);
            }
            if let Some(note) = note {
                checked.report.warnings.push(note);
            }
            // Maybe the rest of an album the library has part of, maybe another album
            // of that name: someone looks before it goes in, as an album of its own.
            if let Some(folder) = unsure {
                review::apply_unsure_rest(&mut checked, &folder, accepted);
            }
            tracing::info!(%id, tracks = checked.report.tracks.len(), blocked = ?checked.report.blocked_reason, "review ready");
            downloads.set_review(id, ReviewState::Ready, Some(checked));
        }
        Ok(Err(error)) => {
            tracing::warn!(%id, %error, "couldn't check downloaded files");
            downloads.set_review(id, ReviewState::Failed, None);
        }
        Err(_) => downloads.set_review(id, ReviewState::Failed, None),
    }
}

/// The library album job `id` was started to fill in: its own, or its album hunt's.
fn target_of(app: &AppState, id: &str) -> Option<delune_core::api::TargetAlbum> {
    let job = app.downloads.get(id)?;
    job.target_album.or_else(|| app.hunts.get(&job.hunt_id?)?.target_album)
}

/// Join the library album the download was started for: its folder, its album tags and
/// its numbering, whatever edition the new tracks' own tags name. What to tell the
/// person when its folder can't be found.
async fn joining_target(
    app: &AppState,
    context: &mut ReleaseContext,
    library: &LibrarySettings,
    target: &delune_core::api::TargetAlbum,
) -> Option<String> {
    let root = library.library_dir.clone()?;
    let (template, options) = (library.template.clone(), library.options.clone());
    let (artist, album) = (target.artist.clone(), target.album.clone());
    let existing = tokio::task::spawn_blocking(move || {
        delune_library::merge::target_album(&root, &template, &options, &artist, &album)
    })
    .await
    .ok()
    .flatten();
    let Some(existing) = existing else {
        tracing::info!(album = %target.album, artist = %target.artist, "the album to fill in has no folder in the library");
        return Some(format!(
            "{} wasn't found in your library's folders, so these songs will be an album of their own.",
            target.album
        ));
    };
    context.tracklist = crate::music::tracklist(app, Some(&existing.album_artist), &existing.album).await;
    context.existing = Some(existing);
    context.target = true;
    None
}

/// Every staged track's album tags, the staging folder and below.
fn staged_reads(staging: &std::path::Path) -> Vec<(PathBuf, delune_library::album_tags::Read)> {
    use delune_library::album_tags;
    let mut dirs = vec![staging.to_path_buf()];
    let mut reads = Vec::new();
    while let Some(dir) = dirs.pop() {
        reads.extend(album_tags::audio_in(&dir).into_iter().filter_map(|f| album_tags::read(&f).ok().map(|r| (f, r))));
        dirs.extend(std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    reads
}

/// When the library already has this album, find its folder and current tracklist so
/// the new tracks join it instead of starting a second copy: the very same edition, or a
/// copy of another edition these fill in (half an album and the rest of it). Returns
/// what to tell the person when the library's album is another, whole edition, and the
/// folder of a part of an album by this name these may be the rest of, from another year:
/// that one waits in Review rather than joining or importing by itself.
async fn joining_existing(
    app: &AppState,
    context: &mut ReleaseContext,
    library: &LibrarySettings,
    staging: &std::path::Path,
    confirmed: Option<String>,
) -> (Option<String>, Option<String>) {
    let Some(root) = library.library_dir.clone() else { return (None, None) };
    // Navidrome gives the album's own spelling when it knows it; the folders on disk
    // are checked either way, since Navidrome may not have scanned a recent import.
    let found = crate::library::lookup(app, context.artist.as_deref(), &context.album, None).await;
    let known = found.state == delune_core::api::LibraryState::InLibrary;
    let year = found.year.filter(|_| known);
    let (template, options) = (library.template.clone(), library.options.clone());
    let (staging, called) = (staging.to_path_buf(), (context.artist.clone(), context.album.clone()));
    let navidrome = found.artist.clone().zip(found.album.clone()).filter(|_| known);
    let joining = tokio::task::spawn_blocking(move || {
        let staged = staged_reads(&staging);
        let names = delune_library::merge::join_names(navidrome, called, &staged);
        delune_library::merge::joining(&root, &template, &options, &names, year, &staged, confirmed.as_deref())
    })
    .await
    .unwrap_or_default();
    let Some(existing) = joining.existing else {
        if joining.other_edition {
            tracing::info!(album = %context.album, unsure = ?joining.unsure, "not joining the library's copy of this album");
        }
        // Said once, in the review, when the library has the album but these don't join it.
        let note = (joining.other_edition && joining.unsure.is_none()).then(|| {
            format!(
                "Your library has {}, but these songs name another edition of it, so they'll be an album of their own.",
                found.album.clone().filter(|_| known).unwrap_or_else(|| context.album.clone())
            )
        });
        return (note, joining.unsure);
    };
    context.tracklist = crate::music::tracklist(app, Some(&existing.album_artist), &existing.album).await;
    // Half an album and the rest of it: the rest takes the album's tags, as when aimed at it.
    context.target = joining.fills_in;
    context.existing = Some(existing);
    (None, None)
}

async fn run_job(
    downloads: &Arc<Downloads>,
    client: delune_soulseek::Client,
    id: &str,
    username: String,
    files: Vec<JobFile>,
    staging: PathBuf,
    mut cancel: watch::Receiver<bool>,
) {
    // Queue every remaining file with the peer at once. Uploaders serve their queue
    // in order through their slot, so asking for one file at a time would send us
    // to the back of the line after every track.
    let mut tasks = tokio::task::JoinSet::new();
    let mut handles = Vec::new();
    for (index, file) in files.iter().enumerate() {
        // Already downloaded before a restart.
        if file.status == FileStatus::Done && staging.join(&file.name).exists() {
            continue;
        }
        let download = client.download(DownloadRequest {
            username: username.clone(),
            filename: file.path.clone(),
            destination: staging.join(&file.name),
        });
        handles.push(download.clone());
        let (downloads, id) = (downloads.clone(), id.to_owned());
        tasks.spawn(async move {
            let mut state = download.state();
            // Timed from the first byte, so waiting in the peer's queue doesn't count.
            let mut transferring_since = None;
            loop {
                let current = state.borrow_and_update().clone();
                downloads.update(&id, |job| apply(&mut job.files[index], &current));
                if matches!(current, DownloadState::Transferring { .. }) && transferring_since.is_none() {
                    transferring_since = Some(std::time::Instant::now());
                }
                if current.is_finished() || state.changed().await.is_err() {
                    let elapsed = transferring_since.map_or(0, |at| at.elapsed().as_secs().max(1));
                    return match current {
                        DownloadState::Completed { bytes } => Outcome::Done { bytes, seconds: elapsed },
                        DownloadState::Failed { .. } => Outcome::Failed,
                        _ => Outcome::Other,
                    };
                }
            }
        });
    }

    let mut peer = (0u32, 0u32, 0u64, 0u64);
    tokio::select! {
        () = async {
            while let Some(outcome) = tasks.join_next().await {
                match outcome {
                    Ok(Outcome::Done { bytes, seconds }) => {
                        peer.0 += 1;
                        peer.2 += bytes;
                        peer.3 += seconds;
                    }
                    Ok(Outcome::Failed) => peer.1 += 1,
                    _ => {}
                }
            }
        } => {}
        _ = cancel.changed() => {
            for download in &handles {
                download.cancel();
            }
            downloads.update(id, |job| job.status = JobStatus::Cancelled);
            tasks.abort_all();
            return;
        }
    }
    let status = downloads.lock().iter().find(|e| e.job.id == id).map(|e| e.job.status);
    tracing::info!(id, ?status, "download job finished");
    if let (Some(db), true) = (&downloads.store, peer.0 + peer.1 > 0) {
        db.record_peer(&username, peer.0, peer.1, peer.2, peer.3);
    }
}

/// How one file's download ended, for the peer's history.
enum Outcome {
    Done { bytes: u64, seconds: u64 },
    Failed,
    Other,
}

fn apply(file: &mut JobFile, state: &DownloadState) {
    file.place_in_queue = None;
    match state {
        DownloadState::Connecting => file.status = FileStatus::Connecting,
        DownloadState::Queued { place } => {
            file.status = FileStatus::Queued;
            file.place_in_queue = *place;
        }
        DownloadState::Starting { .. } => file.status = FileStatus::Starting,
        DownloadState::Transferring { bytes, .. } => {
            file.status = FileStatus::Transferring;
            file.bytes = *bytes;
        }
        DownloadState::Completed { bytes } => {
            file.status = FileStatus::Done;
            file.bytes = *bytes;
        }
        DownloadState::Failed { reason } => {
            file.status = FileStatus::Failed;
            file.error = Some(reason.clone());
        }
        DownloadState::Cancelled => file.status = FileStatus::Cancelled,
    }
}

fn folder_of(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or("", |i| &path[..i])
}

/// Whether `folder` is `top` or inside it: albums on several discs keep each disc in
/// a folder of its own under the album's.
fn within(folder: &str, top: &str) -> bool {
    folder == top || folder.strip_prefix(top).is_some_and(|rest| rest.starts_with(['\\', '/']) && !rest.contains(".."))
}

/// A file's name in the staging folder. Files in a disc folder keep the disc in their
/// name, so "CD1/01.flac" and "CD2/01.flac" don't land on each other.
fn staging_name(top: &str, path: &str) -> String {
    let name = safe_file_name(path);
    let folder = folder_of(path);
    if folder == top || !within(folder, top) {
        return name;
    }
    let disc = safe_file_name(folder);
    format!("{disc} - {name}")
}

/// The last path component, made safe to use as a file name in the staging folder.
fn safe_file_name(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() { "file".to_owned() } else { trimmed.to_owned() }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Where staged files for `job_id` live.
#[must_use]
pub fn staging_dir(data_dir: &Path, job_id: &str) -> PathBuf {
    data_dir.join("staging").join(job_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_source_is_judged_by_the_release_when_known() {
        // The stopped copy had 10 files; the release has 12.
        assert_eq!(other_copy_bar(10, Some(12)), FullRelease::Tracklist(12));
        assert_eq!(other_copy_bar(10, None), FullRelease::Typical(10));
        assert_eq!(other_copy_bar(10, Some(0)), FullRelease::Typical(10));
        // A hunt's tracklist counts only when it's the release's, not a guess from copies.
        assert_eq!(hunt_release_tracks(12, false), Some(12));
        assert_eq!(hunt_release_tracks(12, true), None);
        assert_eq!(hunt_release_tracks(0, false), None);

        // With the tracklist, a full 16-bit copy beats a hi-res copy with the stopped
        // copy's 10 tracks; by the stopped copy alone, both look complete.
        let copy = |id: &str, quality: Quality, files: u32| Candidate {
            id: id.into(),
            username: id.into(),
            folder: id.into(),
            title: id.into(),
            parent: None,
            files: vec![],
            audio_files: files,
            total_bytes: 1,
            duration_secs: None,
            quality_label: None,
            quality_rank: quality.rank(),
            quality: Some(quality),
            mixed_quality: false,
            has_cover: false,
            free_slot: true,
            avg_speed: 1,
            queue_length: 0,
            peer: None,
        };
        let hires = copy("ten-24", Quality::lossless(delune_core::Codec::Flac, 24, 96_000), 10);
        let full = copy("full-16", Quality::lossless(delune_core::Codec::Flac, 16, 44_100), 12);
        let mut found = [hires, full];
        found.sort_by(|a, b| Candidate::compare_with(a, b, other_copy_bar(10, Some(12))));
        assert_eq!(found[0].id, "full-16");
        found.sort_by(|a, b| Candidate::compare_with(a, b, other_copy_bar(10, None)));
        assert_eq!(found[0].id, "ten-24");
    }

    #[test]
    fn disc_folders_keep_their_files_apart() {
        let top = r"@@moon\Music\The Wall";
        assert!(within(r"@@moon\Music\The Wall\CD1", top));
        assert!(!within(r"@@moon\Music\The Wall 2", top));
        assert!(!within(r"@@moon\Music\The Wall\..\Other", top));
        assert_eq!(staging_name(top, r"@@moon\Music\The Wall\CD1\01.flac"), "CD1 - 01.flac");
        assert_eq!(staging_name(top, r"@@moon\Music\The Wall\CD2\01.flac"), "CD2 - 01.flac");
        assert_eq!(staging_name(top, r"@@moon\Music\The Wall\cover.jpg"), "cover.jpg");
    }

    #[test]
    fn file_names_cannot_escape_staging() {
        assert_eq!(safe_file_name(r"@@moon\Music\Album\01 - Airbag.flac"), "01 - Airbag.flac");
        assert_eq!(safe_file_name(r"@@moon\Music\..\.."), "file");
        assert_eq!(safe_file_name("a/b/.hidden.flac"), "hidden.flac");
        assert_eq!(safe_file_name(r"x\What?: yes.mp3"), "What__ yes.mp3");
    }

    #[test]
    fn saved_jobs_restore_as_resumable() {
        let dir = std::env::temp_dir().join(format!("delune-jobs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |status, bytes| JobFile {
            path: format!("x\\{bytes}.flac"),
            name: format!("{bytes}.flac"),
            size: 10,
            status,
            bytes,
            place_in_queue: Some(3),
            error: None,
        };
        let saved = vec![DownloadJob {
            id: "job1".into(),
            username: "peer".into(),
            folder: "x".into(),
            title: "Album".into(),
            parent: None,
            created_at: 1,
            status: JobStatus::Downloading,
            files: vec![file(FileStatus::Done, 10), file(FileStatus::Transferring, 4), file(FileStatus::Queued, 0)],
            bytes: 14,
            total_bytes: 30,
            review: ReviewState::Checking,
            requested_by: None,
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: None,
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        }];
        std::fs::write(dir.join("jobs.json"), serde_json::to_vec(&saved).unwrap()).unwrap();

        let db = Arc::new(Database::open(&dir).unwrap());
        let downloads = Downloads::open(&db);
        let job = &downloads.list()[0];
        let statuses: Vec<_> = job.files.iter().map(|f| f.status).collect();
        assert_eq!(statuses, [FileStatus::Done, FileStatus::Waiting, FileStatus::Waiting]);
        assert_eq!(job.files[2].place_in_queue, None);
        assert_eq!(job.status, JobStatus::Downloading);
        assert_eq!(job.review, ReviewState::Waiting);

        // Changes are saved and read back.
        downloads.update("job1", |job| job.files[1].status = FileStatus::Done);
        downloads.save_if_changed();
        drop(db);
        let reopened = Arc::new(Database::open(&dir).unwrap());
        assert_eq!(Downloads::open(&reopened).list()[0].files[1].status, FileStatus::Done);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn waiting_job(id: &str, created_at: u64) -> Entry {
        Entry {
            job: DownloadJob {
                id: id.into(),
                username: "peer".into(),
                folder: "x".into(),
                title: id.into(),
                parent: None,
                created_at,
                status: JobStatus::Queued,
                files: vec![],
                bytes: 0,
                total_bytes: 0,
                review: ReviewState::Waiting,
                requested_by: None,
                imported_to: None,
                imported_at: None,
                priority: 0,
                waiting_for_slot: None,
                error: None,
                hunt_id: None,
                faults_accepted: false,
                join_to: None,
                put_after: None,
                finding_another: false,
                last_line: None,
                target_album: None,
                import_queued: false,
                import_error: None,
            },
            cancel: watch::channel(false).0,
            checked: None,
            slot: Slot::None,
            run: Arc::default(),
            queued_by: None,
            resume_import: false,
            rechecked: false,
            rechecks: 0,
        }
    }

    fn stopped_job(id: &str, files: &[(&str, FileStatus)]) -> Entry {
        let mut entry = waiting_job(id, 1);
        entry.job.status = JobStatus::Failed;
        entry.job.folder = "@@a\\Untrue".into();
        entry.job.files = files
            .iter()
            .map(|(name, status)| JobFile {
                path: format!("@@a\\Untrue\\{name}"),
                name: (*name).into(),
                size: 10,
                status: *status,
                bytes: 0,
                place_in_queue: None,
                error: None,
            })
            .collect();
        entry
    }

    #[tokio::test]
    async fn finishing_a_download_keeps_whole_tracks_and_fetches_only_the_rest() {
        let data_dir = std::env::temp_dir().join(format!("delune-refill-{}", std::process::id()));
        let staging = staging_dir(&data_dir, "j");
        std::fs::create_dir_all(&staging).unwrap();
        delune_library::testing::flac_at(&staging.join("01 - Untitled.flac"), &[], 16, 44_100);
        delune_library::testing::flac_at(&staging.join("02 - Archangel.flac"), &[], 16, 44_100);
        std::fs::write(staging.join("03 - Near Dark.flac.part"), "half of someone else's file").unwrap();
        let whole = std::fs::read(staging.join("01 - Untitled.flac")).unwrap();
        let downloads = Downloads::default();
        downloads.lock().push(stopped_job(
            "j",
            &[
                ("01 - Untitled.flac", FileStatus::Done),
                ("02 - Archangel.flac", FileStatus::Done),
                ("03 - Near Dark.flac", FileStatus::Failed),
                // Said done, but its file is gone: it's fetched again too.
                ("04 - Ghost Hardware.flac", FileStatus::Done),
            ],
        ));

        let job = downloads.get("j").unwrap();
        let (missing, kept) = still_needed(&data_dir, &job).expect("two tracks to finish");
        let titles: Vec<(u32, &str)> = missing.iter().map(|t| (t.position, t.title.as_str())).collect();
        assert_eq!(titles, [(3, "Near Dark"), (4, "Ghost Hardware")]);
        assert_eq!(kept.to_string(), "FLAC 16/44.1");

        let files = |names: &[&str]| -> Vec<RequestedFile> {
            names.iter().map(|n| RequestedFile { path: format!("@@b\\Burial - Untrue\\{n}"), size: 20 }).collect()
        };
        // A file that would land on a kept track is refused, and nothing changes.
        let clash =
            downloads.refill(&data_dir, "j", "sam", "@@b\\Burial - Untrue", &files(&["01 - Untitled.flac"])).await;
        assert!(clash.is_err());
        assert_eq!(downloads.get("j").unwrap().files.len(), 4);
        assert!(staging.join("03 - Near Dark.flac.part").exists());

        let wanted = files(&["03 - Near Dark.flac", "04 - Ghost Hardware.flac"]);
        let (job, _) = downloads.refill(&data_dir, "j", "sam", "@@b\\Burial - Untrue", &wanted).await.unwrap();
        let shown: Vec<(&str, FileStatus)> = job.files.iter().map(|f| (f.name.as_str(), f.status)).collect();
        assert_eq!(
            shown,
            [
                ("01 - Untitled.flac", FileStatus::Done),
                ("02 - Archangel.flac", FileStatus::Done),
                ("03 - Near Dark.flac", FileStatus::Waiting),
                ("04 - Ghost Hardware.flac", FileStatus::Waiting),
            ]
        );
        assert_eq!((job.username.as_str(), job.status), ("sam", JobStatus::Downloading), "on its way again");
        assert_eq!(std::fs::read(staging.join("01 - Untitled.flac")).unwrap(), whole, "kept as it was");
        assert!(!staging.join("03 - Near Dark.flac.part").exists(), "another person's bytes never join these");
        // Running now: it isn't changed under itself.
        assert!(downloads.refill(&data_dir, "j", "kim", "@@c\\Untrue", &wanted).await.is_err());

        // Tracks here at two qualities: nothing to finish, a whole copy is needed.
        delune_library::testing::flac_at(&staging.join("02 - Archangel.flac"), &[], 24, 96_000);
        let mut mixed = downloads.get("j").unwrap();
        mixed.files[2].status = FileStatus::Failed;
        assert!(still_needed(&data_dir, &mixed).is_none());
        std::fs::remove_dir_all(&data_dir).unwrap();
    }

    #[test]
    fn the_startup_sweep_keeps_only_what_live_jobs_and_hunts_need() {
        use delune_core::api::{AttemptOutcome, Hunt, HuntAttempt, HuntStatus};
        let hunt = |id: &str, status, jobs: &[&str]| {
            let mut hunt: Hunt = serde_json::from_value(serde_json::json!({
                "id": id, "artist": "Burial", "album": "Untrue", "year": null, "cover": null, "tracks": [],
                "requested_by": "sam", "created_at": 1, "status": "searching", "min_quality": "any",
                "attempts": [], "options": [], "download_id": null, "playlist": null, "message": null,
                "last_searched": null, "no_flac": false, "deezer_id": null,
            }))
            .unwrap();
            hunt.status = status;
            hunt.attempts = jobs
                .iter()
                .map(|j| HuntAttempt {
                    username: "u".into(),
                    folder: "f".into(),
                    quality_label: None,
                    job_id: (*j).into(),
                    outcome: AttemptOutcome::Failed,
                    reason: None,
                    picked: false,
                    started_at: 1,
                    free: None,
                    external: None,
                })
                .collect();
            hunt
        };
        let hunts = [
            hunt("going", HuntStatus::Watching, &["older", "last"]),
            hunt("done", HuntStatus::Done, &["d"]),
            hunt("stopped", HuntStatus::Cancelled, &["s"]),
        ];
        let of = |id: &str, hunt: Option<&str>, status| {
            let mut job = stopped_job(id, &[]).job;
            job.hunt_id = hunt.map(str::to_owned);
            job.status = status;
            job
        };
        let left = |job: &DownloadJob| left_by_hunt(job, &hunts);
        assert!(!left(&of("last", Some("going"), JobStatus::Failed)), "the copy a hunt may finish");
        assert!(left(&of("older", Some("going"), JobStatus::Failed)));
        assert!(left(&of("d", Some("done"), JobStatus::Cancelled)));
        assert!(left(&of("x", Some("gone"), JobStatus::Failed)), "its hunt is gone");
        assert!(!left(&of("s", Some("stopped"), JobStatus::Cancelled)), "stopped by hand, kept to resume");
        assert!(!left(&of("r", Some("done"), JobStatus::Ready)), "waiting in Review");
        assert!(!left(&of("p", None, JobStatus::Failed)), "not a hunt's");

        let root = std::env::temp_dir().join(format!("delune-sweep-{}", std::process::id()));
        for (dir, file) in [("live", "01.flac"), ("last", "01.flac"), ("last", "02.flac.part"), ("orphan", "01.flac")] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join(file), "x").unwrap();
        }
        std::fs::write(root.join("stray.part"), "x").unwrap();
        let kept: std::collections::HashSet<String> = ["live".to_owned(), "last".to_owned()].into();
        sweep(&root, &kept, &[("last".to_owned(), vec!["02.flac".to_owned()])]);
        let mut found: Vec<String> = walk(&root);
        found.sort();
        assert_eq!(found, ["last/01.flac", "live/01.flac"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn walk(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(root).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path).into_iter().map(|p| format!("{}/{p}", entry.file_name().to_string_lossy())));
            } else {
                out.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        out
    }

    #[test]
    fn another_source_skips_everyone_the_album_already_failed_with() {
        let job = |id: &str, who: &str, title: &str, status| DownloadJob {
            username: who.into(),
            title: title.into(),
            status,
            ..waiting_job(id, 1).job
        };
        let failed = job("a", "technoknight", "Tricky Trials", JobStatus::Failed);
        let jobs = [
            failed.clone(),
            job("b", "marrow", "Tricky Trials", JobStatus::Cancelled),
            // Someone else's copy that worked, and a different album, are both fair game.
            job("c", "velvetbat", "Tricky Trials", JobStatus::Imported),
            job("d", "n0h0pe", "Wonder What's Next", JobStatus::Failed),
        ];

        let tried = already_tried(&jobs, &failed);
        assert_eq!(tried, ["technoknight", "marrow"]);
    }

    #[tokio::test]
    async fn jobs_take_turns_when_only_some_may_download() {
        let downloads = Arc::new(Downloads::default());
        downloads.set_slots(Some(1));
        downloads.lock().extend([waiting_job("a", 1), waiting_job("b", 2), waiting_job("c", 3)]);
        let place = |id: &str| downloads.list().into_iter().find(|j| j.id == id).unwrap().waiting_for_slot;

        assert!(downloads.try_take_slot("a"));
        assert!(!downloads.try_take_slot("c"));
        assert!(!downloads.try_take_slot("b"));
        assert_eq!((place("a"), place("b"), place("c")), (None, Some(1), Some(2)));

        // Moving c to the front lets it start before b once a finishes.
        assert!(downloads.prioritise("c"));
        assert!(!downloads.prioritise("a"), "a is downloading, not waiting");
        let ((_keep_b, mut cancel_b), (_keep_c, mut cancel_c)) = (watch::channel(false), watch::channel(false));
        let (d, e) = (downloads.clone(), downloads.clone());
        let b = tokio::spawn(async move { d.wait_for_slot("b", &mut cancel_b).await });
        let c = tokio::spawn(async move { e.wait_for_slot("c", &mut cancel_c).await });
        tokio::task::yield_now().await;
        assert!(!b.is_finished() && !c.is_finished());
        downloads.release_slot("a");
        assert!(c.await.unwrap());
        assert!(!b.is_finished());
        assert_eq!(place("b"), Some(1));

        // Raising the limit lets b start too.
        downloads.set_slots(None);
        assert!(b.await.unwrap());
    }

    #[tokio::test]
    async fn cancelling_a_waiting_job_leaves_the_line() {
        let downloads = Downloads::default();
        downloads.set_slots(Some(1));
        downloads.lock().extend([waiting_job("a", 1), waiting_job("b", 2)]);
        assert!(downloads.try_take_slot("a"));
        let (cancel, mut cancel_rx) = watch::channel(false);
        let waiting = downloads.wait_for_slot("b", &mut cancel_rx);
        tokio::pin!(waiting);
        tokio::select! {
            biased;
            _ = &mut waiting => panic!("b started while a held the only slot"),
            () = tokio::task::yield_now() => {}
        }
        cancel.send(true).unwrap();
        assert!(!waiting.await);
        assert_eq!(downloads.lock()[1].slot, Slot::None);
    }

    #[tokio::test]
    async fn another_source_answers_at_once_and_says_why_none_was_found() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt as _;

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        // A Soulseek that's never online: its searches fail.
        // Never sent anywhere; random so no fixed secret sits in the code.
        let mut secret = [0u8; 16];
        getrandom::fill(&mut secret).unwrap();
        let mut config = delune_soulseek::Config::new("nobody", hex::encode(secret));
        config.server = "127.0.0.1:9".into();
        let app = AppState { accounts, soulseek: Some(delune_soulseek::Client::start(config)), ..AppState::default() };
        let mut failed = waiting_job("job1", 1);
        failed.job.status = JobStatus::Failed;
        failed.job.files = vec![JobFile {
            path: "x\\01.flac".into(),
            name: "01.flac".into(),
            size: 10,
            status: FileStatus::Failed,
            bytes: 0,
            place_in_queue: None,
            error: Some("nope".into()),
        }];
        failed.job.requested_by = Some("sam".into());
        app.downloads.lock().push(failed);
        let router = crate::router(app.clone());
        let call = |token: &str| {
            let request = Request::builder()
                .method("POST")
                .uri("/api/v1/downloads/job1/another-source")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
                (status, serde_json::from_slice::<serde_json::Value>(&body).unwrap())
            }
        };

        let (status, _) = call(&anns).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "not someone else's");
        assert!(!app.downloads.get("job1").unwrap().finding_another);

        let (status, body) = call(&sams).await;
        assert_eq!((status, body["finding_another"].as_bool()), (StatusCode::ACCEPTED, Some(true)));
        let mut job = app.downloads.get("job1").unwrap();
        for _ in 0..250 {
            if !job.finding_another {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            job = app.downloads.get("job1").unwrap();
        }
        assert!(!job.finding_another, "the search ended");
        assert!(job.error.as_deref().is_some_and(|e| e.starts_with("Couldn't search Soulseek")), "{:?}", job.error);
        assert_eq!((job.status, job.requested_by.as_deref()), (JobStatus::Failed, Some("sam")));
        assert_eq!(app.downloads.list().len(), 1, "nothing started");
    }

    #[test]
    fn folders() {
        assert_eq!(folder_of(r"@@moon\Music\Album\01.flac"), r"@@moon\Music\Album");
        assert_eq!(folder_of("01.flac"), "");
    }

    #[test]
    fn download_states_map_to_file_statuses() {
        let mut file = JobFile {
            path: String::new(),
            name: String::new(),
            size: 100,
            status: FileStatus::Waiting,
            bytes: 0,
            place_in_queue: None,
            error: None,
        };
        apply(&mut file, &DownloadState::Queued { place: Some(4) });
        assert_eq!((file.status, file.place_in_queue), (FileStatus::Queued, Some(4)));
        apply(&mut file, &DownloadState::Transferring { bytes: 40, size: 100 });
        assert_eq!((file.status, file.bytes, file.place_in_queue), (FileStatus::Transferring, 40, None));
        apply(&mut file, &DownloadState::Failed { reason: "nope".into() });
        assert_eq!((file.status, file.error.as_deref()), (FileStatus::Failed, Some("nope")));
    }
}
