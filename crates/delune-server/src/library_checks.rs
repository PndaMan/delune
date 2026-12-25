//! Settings > Library at a glance: how many each check found and how far it has got, from the last checks and
//! without their lists, and Fix all, which fixes what they found as one job with one Undo.
//!
//! Looking starts whichever check is due, as opening its own page does (see [`crate::background`]), and never waits
//! for one: clients hear `library` changed when it's done.

use std::collections::HashSet;
use std::path::Path;

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, FixAllRequest, LibraryCheck, LibraryChecks, LibraryJob, LibraryJobKind, RecentChange,
};
use delune_library::{health, splits, trash};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Snapshot};
use crate::library_health::{self, count, error};
use crate::library_jobs::{self, Done, Failed, Item, Need, Outcome, Plan, Progress};
use crate::tag_fixer::{self, Proposal, TagsCheck};
use crate::{split_albums, storage, unplayed};

/// Recent changes shown.
const CHANGES: usize = 5;

/// What the last checks found, as their pages list it.
struct Found {
    health: Snapshot<health::Scan>,
    splits: Snapshot<splits::Scan>,
    tags: Snapshot<TagsCheck>,
    /// The library check's findings nobody ignored; until its first is done, those so far.
    kept: Vec<health::Finding>,
    ignored: usize,
}

impl Found {
    fn now(app: &AppState) -> Self {
        let mut health = library_health::pick(app).snapshot();
        let scan = health.value.clone().or_else(|| health.partial.take()).unwrap_or_default();
        let all = scan.findings.len();
        let kept = library_health::unignored(app, scan);
        Self {
            ignored: all - kept.len(),
            kept,
            health,
            splits: split_albums::pick(app).snapshot(),
            tags: tag_fixer::pick(app).snapshot(),
        }
    }

    fn split(&self) -> &[splits::Finding] {
        self.splits.value.as_ref().map_or(&[], |scan| &scan.findings)
    }

    /// Split albums that the library check found, and Split albums' own didn't.
    fn folders(&self) -> Vec<health::Finding> {
        split_albums::unlisted(self.kept.clone(), self.split())
    }

    fn proposals(&self) -> &[Proposal] {
        self.tags.value.as_ref().map_or(&[], TagsCheck::proposals)
    }
}

const fn twice(finding: &health::Finding) -> bool {
    matches!(finding.kind, health::Kind::DuplicateAlbum | health::Kind::DuplicateTracks)
}

fn light<T>(check: &Snapshot<T>, found: usize) -> LibraryCheck {
    LibraryCheck {
        found: count(found),
        checking: check.checking,
        progress: background::shown(check.progress),
        checked_at: check.at,
        error: check.error.clone(),
    }
}

/// One light for two checks: it's done when both are, and has got as far as the one further behind.
fn both(a: LibraryCheck, b: LibraryCheck) -> LibraryCheck {
    let behind = |a: &LibraryCheck, b: &LibraryCheck| {
        let (Some(x), Some(y)) = (a.progress, b.progress) else { return a.progress.is_some() };
        x.done.saturating_mul(y.total) <= y.done.saturating_mul(x.total)
    };
    let progress = if behind(&a, &b) { a.progress } else { b.progress };
    LibraryCheck {
        found: a.found,
        checking: a.checking || b.checking,
        progress,
        checked_at: a.checked_at.zip(b.checked_at).map(|(a, b)| a.min(b)),
        error: a.error.or(b.error),
    }
}

/// Start each check that's due (all of them, when `force`).
fn start(app: &AppState, root: &Path, force: bool) {
    let checks = &app.library_health;
    if force || !checks.health.failed_lately() {
        library_health::start_check(app, root.to_path_buf(), force);
    }
    if force || !checks.splits.failed_lately() {
        split_albums::start_check(app, root.to_path_buf(), force);
    }
    if force || !checks.tags.failed_lately() {
        tag_fixer::start_check(app, root.to_path_buf(), force);
    }
}

async fn report(app: &AppState, user: &CurrentUser, force: bool) -> Response {
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    unplayed::refresh(app);
    let mut answer = LibraryChecks {
        unplayed: unplayed::count(app, user).map(count),
        upgrades: crate::watch::upgrades::listed(app, user).map(count),
        library_bytes: storage::total(app, user),
        ..LibraryChecks::default()
    };
    if user.permissions.delete {
        start(app, &root, force);
        let found = Found::now(app);
        let split = light(&found.splits, found.split().len() + found.folders().len());
        let (checked_at, unreachable) =
            found.tags.value.as_ref().map_or((None, None), |check| check.standing(found.tags.at));
        let tags = light(&found.tags, found.proposals().len());
        answer.duplicates = Some(light(&found.health, found.kept.iter().filter(|f| twice(f)).count()));
        answer.mixed_quality =
            Some(light(&found.health, found.kept.iter().filter(|f| f.kind == health::Kind::MixedQuality).count()));
        answer.split_albums = Some(both(split, light(&found.health, 0)));
        answer.tags = Some(LibraryCheck { checked_at, error: tags.error.clone().or(unreachable), ..tags });
        answer.fixable = fixable(app, user, &found).iter().map(|fix| fix.id().to_owned()).collect();
        answer.ignored = found.health.value.as_ref().map_or(0, |_| count(found.ignored));
        answer.changes = tokio::task::spawn_blocking(move || trash::newest(&root, CHANGES))
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|b| RecentChange { id: b.id, created_at: b.created_at, label: b.label })
            .collect();
        // The first check knows how many there are before it's done.
        let reading = found.health.progress.and_then(|(_, total)| u32::try_from(total).ok());
        answer.albums = found.health.value.map(|scan| count(scan.albums)).or(reading);
    }
    Json(answer).into_response()
}

/// `GET /api/v1/library/checks`: how each library check stands, checking again in the background what's old.
#[utoipa::path(
    get,
    operation_id = "library_checks",
    path = "/api/v1/library/checks",
    tag = "library",
    responses(
        (status = 200, description = "Counts and progress; null for what you may not see", body = LibraryChecks),
        (status = 409, description = "No library folder", body = ApiError),
    ),
)]
pub async fn glance(State(app): State<AppState>, user: CurrentUser) -> Response {
    report(&app, &user, false).await
}

/// `POST /api/v1/library/checks/run`: every check again, now.
#[utoipa::path(
    post,
    operation_id = "library_checks_run",
    path = "/api/v1/library/checks/run",
    tag = "library",
    responses(
        (status = 200, description = "The last counts, with new checks running", body = LibraryChecks),
        (status = 409, description = "No library folder", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn run(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "check the library") {
        return denied;
    }
    report(&app, &user, true).await
}

// MARK: Fix all

/// One thing Fix all does.
#[derive(Debug, Clone)]
enum Fix {
    Tidy(Box<Item>),
    Tags(Box<Proposal>),
}

impl Fix {
    fn id(&self) -> &str {
        match self {
            Self::Tidy(item) => item.id(),
            Self::Tags(proposal) => &proposal.finding().id,
        }
    }

    fn folders(&self) -> Vec<String> {
        match self {
            Self::Tidy(item) => item.folders(),
            Self::Tags(proposal) => vec![proposal.finding().folder.clone()],
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Tidy(item) => item.label(),
            Self::Tags(proposal) => tag_fixer::label(proposal.finding()),
        }
    }

    /// Fix it into `batch`, its own: one that fails is put back, and the others stay fixed.
    async fn make(&self, app: &AppState, root: &Path, batch: &str) -> Result<(), Failed> {
        match self {
            Self::Tidy(item) => library_jobs::fix_alone(root, item, batch).await,
            Self::Tags(proposal) => tag_fixer::apply_in(app, root, proposal, batch).await.map(drop),
        }
    }

    /// It leaves the last checks.
    fn settle(&self, app: &AppState) {
        match self {
            Self::Tidy(item) => library_jobs::settle(app, &[item.id().to_owned()], &item.folders()),
            Self::Tags(proposal) => tag_fixer::fixed(app, &proposal.finding().id),
        }
    }
}

/// What Fix all would do for `user`: split albums, then what's held twice, then tags and covers. One per album folder,
/// since a second fix would find an album that isn't the one it was made for; the next check finds what's left.
fn fixable(app: &AppState, user: &CurrentUser, found: &Found) -> Vec<Fix> {
    if found.health.value.is_none() && found.splits.value.is_none() && found.tags.value.is_none() {
        return Vec::new();
    }
    // Retagging a whole album is for admins, as on Split albums. One with nothing to change can't be made one album that
    // way: guests in the artist and no album artist, which Tags and covers fills in.
    let split = found
        .split()
        .iter()
        .filter(|f| user.admin && f.blocked.is_none() && !f.changes.is_empty())
        .cloned()
        .map(Item::Split);
    let held = found.kept.iter().filter(|f| twice(f)).cloned();
    let tidied = found
        .folders()
        .into_iter()
        .chain(held)
        .filter(|f| found.health.value.is_some() && f.files <= health::MAX_FIX_FILES)
        .map(Item::Health);
    let tags = found.proposals().iter().cloned().map(|p| Fix::Tags(Box::new(p)));
    let fixing = app.library_health.jobs.fixing();
    let mut taken = HashSet::new();
    split
        .chain(tidied)
        .map(|item| Fix::Tidy(Box::new(item)))
        .chain(tags)
        .filter(|fix| !fixing.contains(fix.id()))
        .filter(|fix| {
            let folders = fix.folders();
            let free = !folders.iter().any(|f| taken.contains(f));
            if free {
                taken.extend(folders);
            }
            free
        })
        .collect()
}

/// `POST /api/v1/library/fix-all`: fix everything the last checks found (or these) as one job with one trash batch.
/// One that can't be fixed is left alone, and the rest still are: the finished job counts it as skipped.
#[utoipa::path(
    post,
    operation_id = "library_fix_all",
    path = "/api/v1/library/fix-all",
    tag = "library",
    request_body = FixAllRequest,
    responses(
        (status = 202, description = "Fixing", body = LibraryJob),
        (status = 400, description = "Not confirmed", body = ApiError),
        (status = 409, description = "Nothing to fix", body = ApiError),
        (status = 403, description = "Not allowed", body = ApiError),
    ),
)]
pub async fn fix_all(State(app): State<AppState>, user: CurrentUser, Json(request): Json<FixAllRequest>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.delete, "tidy the library") {
        return denied;
    }
    if !request.confirm {
        return error(StatusCode::BAD_REQUEST, "confirm", "Confirm Fix all: it changes these albums.");
    }
    let Some(root) = app.library.library_dir.clone() else {
        return error(StatusCode::CONFLICT, "no-library", "No library folder is configured.");
    };
    let mut fixes = fixable(&app, &user, &Found::now(&app));
    fixes.retain(|fix| request.ids.is_empty() || request.ids.iter().any(|id| id == fix.id()));
    let label = match fixes.as_slice() {
        [] => return error(StatusCode::CONFLICT, "changed", "That's not in the latest check."),
        [one] => one.label(),
        many => format!("Fixing {} albums", many.len()),
    };
    let items = fixes.iter().map(|fix| fix.id().to_owned()).collect();
    let plan = Plan { kind: LibraryJobKind::FixAll, need: Need::Delete, label, items };
    let by = user.username.clone();
    library_jobs::start(&app, &user, plan, move |progress| async move { make_all(&progress, &root, fixes, &by).await })
}

async fn make_all(progress: &Progress, root: &Path, fixes: Vec<Fix>, by: &str) -> Outcome {
    let app = progress.app_state();
    let batch = trash::batch_name();
    let (mut done, mut touched, mut kept, mut last) = (Done::default(), Vec::new(), Vec::new(), None);
    for (n, fix) in fixes.iter().enumerate() {
        let own = format!("{batch}-{n}");
        match fix.make(&app, root, &own).await {
            Ok(()) => {
                done.fixed += 1;
                let label = if done.fixed == 1 { fix.label() } else { format!("Fixed {} albums", done.fixed) };
                let (at, all, alone) = (root.to_path_buf(), batch.clone(), fix.label());
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(error) = trash::absorb(&at, &own, &all) {
                        // It stays a change of its own, with an Undo of its own.
                        tracing::warn!(%error, batch = %own, "couldn't add a fix to Fix all's batch");
                        trash::describe(&at, &own, &alone);
                    }
                    trash::describe(&at, &all, &label);
                })
                .await;
                let folders = fix.folders();
                if let (Fix::Tidy(_), Some(folder)) = (fix, folders.first()) {
                    kept.push(folder.clone());
                }
                touched.extend(folders);
                fix.settle(&app);
            }
            Err(why) => {
                tracing::warn!(code = why.code, fix = %fix.label(), "Fix all left one alone: {}", why.message);
                done.skipped += 1;
                last = Some(why);
            }
        }
        progress.set(n + 1, fixes.len());
    }
    if let (0, Some(why)) = (done.fixed, last) {
        return Err(why);
    }
    tracing::info!(%by, fixed = done.fixed, skipped = done.skipped, %batch, "fixed everything the checks found");
    done.batch = Some(batch);
    library_health::after_change_in(&app, &touched);
    for folder in &kept {
        crate::finishing::cover_folder(&app, &root.join(folder)).await;
    }
    Ok(done)
}
