//! Problem reports: what an app saw just before something went wrong, kept with what this server
//! logged in the same minutes, for whoever fixes delune.
//!
//! Anyone signed in can send one; only admins can read them. They stay on this server, in
//! `reports/` in the data folder, oldest dropped first. The app sends codes and path patterns
//! rather than names, and `clean` holds it to that: whatever isn't shaped like one is dropped.

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, NewReport, ProblemReport, ReportCrash, ReportEventKind, ReportReceived, ReportSummary,
};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::redact::{self, HIDDEN};

/// The biggest report taken; the app's are around 20 KB.
pub const MAX_BYTES: usize = 64 * 1024;
/// Reports kept.
const KEPT: usize = 100;
/// How many reports one person may send in [`WINDOW`].
const PER_PERSON: usize = 10;
const WINDOW: Duration = Duration::from_secs(10 * 60);
/// The server's log around a report: most of what matters came before it.
const BEFORE: Duration = Duration::from_secs(5 * 60);
const AFTER: Duration = Duration::from_secs(60);

const MAX_EVENTS: usize = 200;
const MAX_FRAMES: usize = 40;
const MAX_NOTE: usize = 2000;

/// Who sent reports lately, for the limit.
#[derive(Debug, Default)]
pub struct Reports {
    recent: Mutex<HashMap<String, VecDeque<u64>>>,
}

impl Reports {
    /// Count one more from `who`, unless they've sent too many.
    fn allow(&self, who: &str, now: u64) -> bool {
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.retain(|_, times| {
            times.retain(|t| now.saturating_sub(*t) < WINDOW.as_secs());
            !times.is_empty()
        });
        let times = recent.entry(who.to_owned()).or_default();
        if times.len() >= PER_PERSON {
            return false;
        }
        times.push_back(now);
        true
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn millis(seconds: u64) -> u64 {
    seconds.saturating_mul(1000)
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("reports")
}

/// `text` when it's short and made of letters, digits and `also`, else a sign that something was there.
fn plain(text: &str, max: usize, also: &str) -> String {
    let ok = text.chars().all(|c| c.is_ascii_alphanumeric() || also.contains(c));
    if text.is_empty() || (ok && text.len() <= max) { text.to_owned() } else { HIDDEN.to_owned() }
}

/// The report with everything the app shouldn't have sent left out. Only the note is free text.
fn clean(mut report: NewReport, now: u64) -> NewReport {
    // A phone's clock may run ahead; nothing happened later than now.
    report.at = report.at.min(now);
    for field in [&mut report.app.version, &mut report.app.build] {
        *field = plain(field, 24, ".-");
    }
    for field in [&mut report.app.system, &mut report.app.device] {
        *field = plain(field, 40, " .,-");
    }
    let screen = |name: &str| plain(name, 60, "/-");
    report.screen = report.screen.filter(|s| !s.is_empty()).map(|s| screen(&s));
    report.note = report
        .note
        .map(|note| note.trim().chars().filter(|c| !c.is_control() || *c == '\n').take(MAX_NOTE).collect::<String>())
        .filter(|note| !note.is_empty());
    let extra = report.events.len().saturating_sub(MAX_EVENTS);
    report.events.drain(..extra);
    for event in &mut report.events {
        event.name = match event.kind {
            ReportEventKind::Request => redact::path(&event.name),
            ReportEventKind::Screen | ReportEventKind::Phase => screen(&event.name),
            ReportEventKind::Error => plain(&event.name, 80, "+_-.:"),
        };
        event.method = event.method.take().map(|m| plain(&m, 7, ""));
        event.code = event.code.take().map(|c| redact::code(&c).unwrap_or(HIDDEN).to_owned());
    }
    if let Some(ReportCrash { build, reason, image, frames, .. }) = &mut report.crash {
        *build = plain(build, 24, ".-");
        *reason = plain(reason, 240, " .,:;_()<>|-");
        *image = image.take().map(|i| plain(&i, 36, "-"));
        frames.truncate(MAX_FRAMES);
        for frame in frames {
            *frame = plain(frame, 100, "._+-");
        }
    }
    report
}

fn log_around(at: u64) -> Vec<delune_core::api::ServerLogLine> {
    crate::server_log::between(
        millis(at.saturating_sub(BEFORE.as_secs())),
        millis(at.saturating_add(AFTER.as_secs())),
        millis(at),
    )
}

/// Where a report is, unless `id` isn't one of ours (`report-` and hex digits, by arrival).
fn file(data_dir: &Path, id: &str) -> Option<PathBuf> {
    let ok = !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    ok.then(|| folder(data_dir).join(format!("{id}.json")))
}

fn read(path: &Path) -> Option<ProblemReport> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Every report's file, oldest first.
fn files(data_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder(data_dir)) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    files
}

fn write(data_dir: &Path, report: &ProblemReport) -> std::io::Result<()> {
    std::fs::create_dir_all(folder(data_dir))?;
    let Some(path) = file(data_dir, &report.id) else { return Err(std::io::ErrorKind::InvalidInput.into()) };
    let partial = path.with_extension("part");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&partial)?.write_all(&serde_json::to_vec(report)?)?;
    std::fs::rename(partial, path)
}

/// Keep [`KEPT`] reports: past that, the oldest from whoever has the most goes, so one person
/// can't push out everyone else's.
fn prune(data_dir: &Path) {
    let files = files(data_dir);
    if files.len() <= KEPT {
        return;
    }
    let mut by_person: HashMap<String, VecDeque<PathBuf>> = HashMap::new();
    for path in &files {
        let from = read(path).map(|r| r.from).unwrap_or_default();
        by_person.entry(from).or_default().push_back(path.clone());
    }
    for _ in KEPT..files.len() {
        let Some(oldest) = by_person.values_mut().max_by_key(|f| f.len()).and_then(VecDeque::pop_front) else { return };
        let _ = std::fs::remove_file(oldest);
    }
}

/// `POST /api/v1/reports`
#[utoipa::path(
    post,
    operation_id = "send_report",
    path = "/api/v1/reports",
    tag = "system",
    request_body = delune_core::api::NewReport,
    responses(
        (status = 201, description = "Kept", body = delune_core::api::ReportReceived),
        (status = 413, description = "Bigger than 64 KB"),
        (status = 429, description = "Too many reports in a short time", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn send(State(app): State<AppState>, user: CurrentUser, Json(report): Json<NewReport>) -> Response {
    let received_at = now();
    if !app.reports.allow(&user.username, received_at) {
        return error(StatusCode::TOO_MANY_REQUESTS, "too-many-reports", "That's a lot of reports. Try again later.");
    }
    let report = clean(report, received_at);
    let at = report.at;
    let saved = ProblemReport {
        id: crate::store::new_id("report-"),
        from: user.username,
        received_at,
        server_version: env!("CARGO_PKG_VERSION").to_owned(),
        server_commit: crate::build::commit(app.commit_file.as_deref()),
        server_log: log_around(at),
        report,
    };
    let id = saved.id.clone();
    let data_dir = app.data_dir.clone();
    let kept = {
        let saved = saved.clone();
        tokio::task::spawn_blocking(move || write(&data_dir, &saved).map(|()| prune(&data_dir))).await
    };
    match kept {
        Ok(Ok(())) => {}
        Ok(Err(error_)) => {
            tracing::warn!(error = %error_, "couldn't keep a problem report");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "report-not-kept", "Couldn't keep that report.");
        }
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "report-not-kept", "Couldn't keep that report."),
    }
    tracing::info!(%id, "a problem report arrived");

    // The minute after it hasn't happened yet: add its lines once it has.
    let until = at.saturating_add(AFTER.as_secs());
    if until > received_at {
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(until - received_at)).await;
            let saved = ProblemReport { server_log: log_around(at), ..saved };
            let _ = tokio::task::spawn_blocking(move || {
                if file(&app.data_dir, &saved.id).is_some_and(|f| f.is_file()) {
                    let _ = write(&app.data_dir, &saved);
                }
            })
            .await;
        });
    }
    (StatusCode::CREATED, Json(ReportReceived { id })).into_response()
}

fn refuse_unless_admin(user: &CurrentUser) -> Option<Response> {
    (!user.admin).then(|| error(StatusCode::FORBIDDEN, "not-allowed", "Only an admin can read problem reports."))
}

fn summary(report: ProblemReport) -> ReportSummary {
    let failed = |e: &&delune_core::api::ReportEvent| match e.kind {
        ReportEventKind::Error => true,
        // Cancelled is a screen that closed before the answer came.
        ReportEventKind::Request => {
            e.status.is_some_and(|s| s >= 400) || e.code.as_deref().is_some_and(|c| c != "cancelled")
        }
        _ => false,
    };
    ReportSummary {
        errors: u32::try_from(report.report.events.iter().filter(failed).count()).unwrap_or(u32::MAX),
        id: report.id,
        from: report.from,
        at: report.report.at,
        trigger: report.report.trigger,
        version: report.report.app.version,
        build: report.report.app.build,
        screen: report.report.screen,
        note: report.report.note,
        crash: report.report.crash.map(|c| c.kind),
    }
}

/// `GET /api/v1/reports`
#[utoipa::path(
    get,
    operation_id = "reports",
    path = "/api/v1/reports",
    tag = "system",
    responses(
        (status = 200, description = "Every report kept, newest first", body = Vec<delune_core::api::ReportSummary>),
        (status = 403, description = "Not an admin", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    let mut reports = tokio::task::spawn_blocking(move || {
        files(&app.data_dir).iter().filter_map(|f| read(f)).map(summary).collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    reports.sort_by_key(|r| std::cmp::Reverse(r.at));
    Json(reports).into_response()
}

/// `GET /api/v1/reports/{id}`
#[utoipa::path(
    get,
    operation_id = "report",
    path = "/api/v1/reports/{id}",
    tag = "system",
    params(("id" = String, Path, description = "The report's id")),
    responses(
        (status = 200, description = "The report and the server's log around it", body = delune_core::api::ProblemReport),
        (status = 403, description = "Not an admin", body = delune_core::api::ApiError),
        (status = 404, description = "No such report", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn one(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = refuse_unless_admin(&user) {
        return denied;
    }
    let found = tokio::task::spawn_blocking(move || read(&file(&app.data_dir, &id)?)).await.ok().flatten();
    match found {
        Some(report) => Json(report).into_response(),
        None => error(StatusCode::NOT_FOUND, "no-such-report", "That report isn't here any more."),
    }
}
