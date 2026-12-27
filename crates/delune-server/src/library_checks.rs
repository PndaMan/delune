//! Settings > Library at a glance: how many each check found and how far it has got, from the last checks and
//! without their lists, and Fix all, which fixes what they found as one job with one Undo.
//!
//! Looking starts whichever check is due, as opening its own page does (see [`crate::background`]), and never waits
//! for one: clients hear `library` changed when it's done.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, FixAllRequest, LibraryCheck, LibraryChecks, LibraryJob, LibraryJobKind, RecentChange,
};
use delune_library::{health, splits, tagcheck, trash};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::background::{self, Snapshot};
use crate::library_health::{self, count, error};
use crate::library_jobs::{self, Done, Failed, Item, Need, Outcome, Plan, Progress};
use crate::music::Unreachable;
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

    /// Albums whose tags or cover have a fix; until the first check is done, those so far.
    fn untagged(&self) -> usize {
        self.tags.value.as_ref().or(self.tags.partial.as_ref()).map_or(0, |check| check.proposals().len())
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
    if force {
        checks.forget_left();
    }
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
        let tags = light(&found.tags, found.untagged());
        answer.duplicates = Some(light(&found.health, found.kept.iter().filter(|f| twice(f)).count()));
        answer.mixed_quality =
            Some(light(&found.health, found.kept.iter().filter(|f| f.kind == health::Kind::MixedQuality).count()));
        answer.split_albums = Some(both(split, light(&found.health, 0)));
        answer.tags = Some(LibraryCheck { checked_at, error: tags.error.clone().or(unreachable), ..tags });
        answer.fixable = fixable(app, user, &found).iter().map(|fix| fix.id().to_owned()).collect();
        answer.ignored = found.health.value.as_ref().map_or(0, |_| count(found.ignored));
        let asking = user.clone();
        answer.changes = tokio::task::spawn_blocking(move || {
            trash::newest(&root, CHANGES)
                .into_iter()
                .map(|b| RecentChange {
                    may_undo: library_health::may_undo(&root, &b.id, &asking),
                    id: b.id,
                    created_at: b.created_at,
                    label: b.label,
                })
                .collect()
        })
        .await
        .unwrap_or_default();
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

/// Fix all starts nothing new after this long, so it ends by itself, saying how many it did.
const STOP_AFTER: Duration = Duration::from_secs(background::CHECK_LIMIT.as_secs() / 2);

/// What Fix all does to one album: makes it one album or one copy, then puts its tags and cover right.
#[derive(Debug, Clone)]
struct Fix {
    tidy: Option<Item>,
    /// Without `tidy` there's one.
    tags: Vec<Proposal>,
}

impl Fix {
    fn ids(&self) -> impl Iterator<Item = &str> {
        self.tidy.iter().map(Item::id).chain(self.tags.iter().map(|p| p.finding().id.as_str()))
    }

    /// The one that names the whole album in `fixable`.
    fn id(&self) -> &str {
        self.ids().next().unwrap_or_default()
    }

    fn label(&self) -> String {
        match &self.tidy {
            Some(item) => item.label(),
            None => self.tags.first().map(|p| tag_fixer::label(p.finding())).unwrap_or_default(),
        }
    }

    /// Fix it, each step in a trash batch of its own (named after `batch`), so one that fails is put back and the others
    /// stay fixed. Gives back the batches that hold something, the folders changed, and why it isn't all done, if so.
    async fn make(&self, progress: &Progress, root: &Path, batch: &str) -> (Vec<String>, Vec<String>, Option<Failed>) {
        let app = &progress.app_state();
        let (mut batches, mut folders, mut last) = (Vec::new(), Vec::new(), None);
        if let Some(item) = &self.tidy {
            match library_jobs::fix_alone(progress, root, item, batch).await {
                Err(why) => {
                    app.library_health.leave(item.id());
                    // What couldn't go back is undone as the fix needed.
                    if let Some(kept) = &why.batch {
                        let need = if matches!(item, Item::Split(_)) { "admin" } else { "delete" };
                        let _ = trash::record_need(root, kept, need);
                    }
                    return (batches, folders, Some(why));
                }
                Ok(partly) => {
                    batches.push(batch.to_owned());
                    folders.extend(item.folders());
                    // Done only in part, it's still found, and never called fixed.
                    match partly {
                        Some(why) => last = Some(why),
                        None => library_jobs::settle(app, &[item.id().to_owned()], &folders),
                    }
                }
            }
        }
        for (n, shown) in self.tags.iter().enumerate() {
            let own = format!("{batch}-{n}");
            match self.put_right(progress, root, shown, &own).await {
                Ok(true) => {
                    batches.push(own);
                    folders.push(shown.finding().folder.clone());
                }
                Ok(false) => {}
                Err(why) => {
                    // A cover that's no use isn't offered again; what else the album needs still is.
                    if why.code != "no-cover" {
                        app.library_health.leave(&shown.finding().id);
                    }
                    if let Some(kept) = &why.batch {
                        let _ = trash::record_need(root, kept, "delete");
                    }
                    last = Some(why);
                    continue;
                }
            }
            tag_fixer::fixed(app, &shown.finding().id);
        }
        (batches, folders, last)
    }

    /// Fix the tags and cover `shown` lists. After a tidy its files aren't the ones that were checked, so it's looked at
    /// again; its folder may be gone, or need nothing now: `false`.
    async fn put_right(&self, progress: &Progress, root: &Path, shown: &Proposal, batch: &str) -> Result<bool, Failed> {
        let app = &progress.app_state();
        if self.tidy.is_none() {
            return tag_fixer::apply_in(progress, app, root, shown, batch).await.map(|_| true);
        }
        let (at, folder) = (root.to_path_buf(), root.join(&shown.finding().folder));
        let now = tokio::task::spawn_blocking(move || tagcheck::look(&at, &folder)).await.ok().flatten();
        let Some(album) = now.filter(tagcheck::Album::needs_anything) else { return Ok(false) };
        match tag_fixer::propose(app, album).await {
            Ok(Some(fresh)) => tag_fixer::apply_in(progress, app, root, &fresh, batch).await.map(|_| true),
            Ok(None) => Ok(false),
            Err(Unreachable) => Err(Failed::new("unreachable", "Couldn't reach Deezer.")),
        }
    }
}

/// What Fix all would do for `user`, one per album: split albums, then what's held twice, each with the tags and cover of
/// the same folders, then the albums that only need those. Nothing that failed since the checks were last run by hand.
fn fixable(app: &AppState, user: &CurrentUser, found: &Found) -> Vec<Fix> {
    // Retagging a whole album is for admins, as on Split albums.
    let split = found.split().iter().filter(|f| user.admin && f.blocked.is_none()).cloned().map(Item::Split);
    let held = found.kept.iter().filter(|f| twice(f)).cloned();
    let tidied = found
        .folders()
        .into_iter()
        .chain(held)
        .filter(|f| found.health.value.is_some() && f.files <= health::MAX_FIX_FILES)
        .map(Item::Health);
    let not_now = &app.library_health.jobs.fixing() | &app.library_health.left();
    let mut fixes: Vec<Fix> = Vec::new();
    // Which fix has a folder. A second that moves or retags its files would find an album that isn't the one it was made
    // for; the next check finds what's left.
    let mut taken: HashMap<String, usize> = HashMap::new();
    for item in split.chain(tidied).filter(|item| !not_now.contains(item.id())) {
        let folders = item.folders();
        if !folders.iter().any(|f| taken.contains_key(f)) {
            taken.extend(folders.into_iter().map(|f| (f, fixes.len())));
            fixes.push(Fix { tidy: Some(item), tags: Vec::new() });
        }
    }
    let proposals = found.tags.value.as_ref().map_or(&[][..], TagsCheck::proposals);
    for proposal in proposals.iter().filter(|p| !not_now.contains(&p.finding().id)).cloned() {
        match taken.get(&proposal.finding().folder) {
            Some(&at) => fixes[at].tags.push(proposal),
            None => fixes.push(Fix { tidy: None, tags: vec![proposal] }),
        }
    }
    fixes
}

/// `POST /api/v1/library/fix-all`: fix the albums named, from the last checks' `fixable` (or Tags and covers' own list),
/// as one job with one trash batch. None named is nothing to fix.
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
    let named: HashSet<&str> = request.ids.iter().map(String::as_str).collect();
    // Exactly the ones named, so no names is nothing: they're what someone was shown when they said yes.
    fixes.retain_mut(|fix| {
        if named.contains(fix.id()) {
            return true;
        }
        // From Tags and covers' own page: that part of an album that needs more.
        fix.tidy = None;
        fix.tags.retain(|p| named.contains(p.finding().id.as_str()));
        !fix.tags.is_empty()
    });
    let label = match fixes.as_slice() {
        [] => return error(StatusCode::CONFLICT, "changed", "That's not in the latest check."),
        [one] => one.label(),
        many => format!("Fixing {} albums", many.len()),
    };
    let items = fixes.iter().flat_map(Fix::ids).map(str::to_owned).collect();
    // Retagging a whole album is for admins: so is undoing it.
    let need = if fixes.iter().any(|f| matches!(f.tidy, Some(Item::Split(_)))) { Need::Admin } else { Need::Delete };
    let plan = Plan { kind: LibraryJobKind::FixAll, need, label, items };
    let by = user.username.clone();
    library_jobs::start(&app, &user, plan, move |progress| async move { make_all(&progress, &root, fixes, &by).await })
}

/// Fix all over one album: `tidy`, then `tags`.
#[cfg(test)]
pub(crate) async fn fix_all_of(progress: &Progress, root: &Path, tidy: Option<Item>, tags: Vec<Proposal>) -> Outcome {
    make_all(progress, root, vec![Fix { tidy, tags }], "test").await
}

async fn make_all(progress: &Progress, root: &Path, fixes: Vec<Fix>, by: &str) -> Outcome {
    let app = progress.app_state();
    let (batch, started) = (trash::batch_name(), Instant::now());
    let (mut done, mut touched, mut kept, mut last) = (Done::default(), Vec::new(), Vec::new(), None);
    let mut changed = 0;
    for (n, fix) in fixes.iter().enumerate() {
        if started.elapsed() > STOP_AFTER {
            done.skipped += count(fixes.len() - n);
            break;
        }
        let (own, folders, why) = fix.make(progress, root, &format!("{batch}-{n}")).await;
        if !own.is_empty() {
            changed += 1;
            let label = if changed == 1 { fix.label() } else { format!("Fixed {changed} albums") };
            let (at, all, alone) = (root.to_path_buf(), batch.clone(), fix.label());
            let _ = tokio::task::spawn_blocking(move || {
                for own in own {
                    if let Err(error) = trash::absorb(&at, &own, &all) {
                        // It stays a change of its own, with an Undo of its own.
                        tracing::warn!(%error, batch = %own, "couldn't add a fix to Fix all's batch");
                        trash::describe(&at, &own, &alone);
                    }
                }
                trash::describe(&at, &all, &label);
            })
            .await;
            kept.extend(fix.tidy.as_ref().and_then(|_| folders.first().cloned()));
            touched.extend(folders);
        }
        match why {
            None => done.fixed += 1,
            Some(why) => {
                tracing::warn!(code = why.code, fix = %fix.label(), "Fix all left one alone: {}", why.message);
                done.skipped += 1;
                last = Some(why);
            }
        }
        progress.set(n + 1, fixes.len());
    }
    if let (0, Some(why)) = (changed, last) {
        return Err(why);
    }
    tracing::info!(%by, fixed = done.fixed, skipped = done.skipped, %batch, "fixed everything the checks found");
    library_health::after_change_in(&app, &touched);
    for folder in &kept {
        crate::finishing::cover_folder(&app, root, folder, &batch).await;
    }
    done.batch = Some(batch);
    Ok(done)
}
