//! The library heals itself: what someone used to fix by hand, delune now does on its own.
//!
//! - **Split albums join by themselves, going forward.** After an import, and each
//!   night, the split albums check runs; a split it would fix with no blocker is fixed
//!   when it was made by tracks delune imported since this started (the origin
//!   marker, see [`SelfHeal`]).
//!   One that was split before stays for an admin to fix in Settings > Library.
//! - **Blank tags fill in by themselves.** Each night, albums with no cover at all, no
//!   year, or tracks called "Track 3" get them from Deezer, as Tags and covers would
//!   show; only blanks are filled, nothing that has a value is changed.
//! - **Failed downloads resume by themselves.** A plain Soulseek download that failed
//!   because its sharer went offline starts again when they're back: at most three
//!   times in two days. What it downloads still goes to Review, or imports itself only
//!   as it would have anyway (ADR 0005).
//!
//! The first two change files, so they wait for an admin to turn on **Fix on its own**
//! in Settings > Library ([`LibraryOptions::auto_fix`], off by default). While it's
//! off, splits and blanks are only flagged in Library health, as before. Resuming a
//! download doesn't touch the library, so it always runs.
//!
//! Each runs as delune itself, through the same library jobs and guards as the fix by
//! hand: one job at a time, the exact dry run or nothing, every changed tag kept in a
//! trash batch first, so Undo in Recent changes puts it back (and doing it twice
//! changes nothing more). A fix that was undone is never made again by itself. Nothing
//! outside the music folder is touched, every pass ends done or failed within
//! [`crate::background::CHECK_LIMIT`], and one that panics ends as failed.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use delune_core::api::{JobStatus, LibraryJobKind, LibraryOptions, NotificationKind, Permissions};
use delune_library::album_tags::{self, Field};
use delune_library::merge::title_key;
use delune_library::{splits, tagcheck, trash};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::downloads::Arrived;
use crate::library_jobs::{self, Item, Need, Outcome, Plan};

/// Who the automatic fixes run as. Usernames can't hold a control character, so no
/// person is ever this, and nobody reads its jobs.
pub const SYSTEM: &str = "\u{0}delune";
/// Where what this remembers is kept.
const SAVED: &str = "self-heal";
/// Where [`LibraryOptions`] are kept.
const OPTIONS: &str = "library-options";
/// Where the origin marker is kept: the tracks delune imported since this started.
const MARKER: &str = "self-heal-imported";
/// Imported tracks remembered at most; the oldest go first.
const MAX_IMPORTED: usize = 20_000;
/// How long after an import its split is looked for: the import's artwork and lyrics
/// are written by then, so the fix doesn't find its tracks changed under it.
const SETTLE: Duration = if cfg!(test) { Duration::from_millis(10) } else { Duration::from_secs(90) };
/// Between nightly passes.
const NIGHTLY: Duration = Duration::from_secs(24 * 60 * 60);
/// Albums looked up on Deezer per night, so one pass doesn't keep it busy for long.
const LOOKUPS_PER_NIGHT: usize = 40;
/// An album Deezer couldn't fill isn't asked about again for this long, in seconds.
const ASK_AGAIN_AFTER: u64 = 30 * 24 * 60 * 60;
/// Times a failed download is started again by itself.
pub const RESUME_TRIES: u32 = 3;
/// Within this long of first failing, in seconds.
pub const RESUME_WINDOW: u64 = 48 * 60 * 60;
/// A sharer is watched this long at a time, so a Soulseek reconnect can't lose the watch.
const WATCH_FOR: Duration = Duration::from_secs(30 * 60);
/// How long to wait before asking again when Soulseek can't be asked.
const ASK_SOULSEEK_AGAIN: Duration = if cfg!(test) { Duration::from_millis(10) } else { Duration::from_secs(5 * 60) };
/// Failed downloads watched at once, at most.
const MAX_WATCHED: usize = 100;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// delune itself, with an admin's rights, for the library jobs it runs.
#[must_use]
pub fn system() -> CurrentUser {
    CurrentUser {
        username: SYSTEM.to_owned(),
        admin: true,
        permissions: Permissions::ALL,
        can_import: false,
        session: None,
    }
}

/// A failed download being resumed by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    /// When it first failed, in seconds since 1970.
    pub since: u64,
    /// Times it was started again.
    pub tries: u32,
    /// Why it won't be any more, once it won't.
    #[serde(default)]
    pub ended: Option<String>,
}

/// What this remembers, across restarts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// Splits joined by themselves: finding key to trash batch. Never joined again by
    /// itself, so an Undo sticks.
    #[serde(default)]
    joined: BTreeMap<String, String>,
    /// Album folders whose blanks were filled by themselves, to the trash batch. Never
    /// filled again by itself, so an Undo sticks.
    #[serde(default)]
    filled: BTreeMap<String, String>,
    /// Failed downloads being resumed by themselves, by job id.
    #[serde(default)]
    resumes: BTreeMap<String, Resume>,
}

/// How a pass ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ran {
    /// What it fixed: each fix's trash batch, which undoes it. `left`: why each fix it
    /// tried didn't go in.
    Done {
        batches: Vec<String>,
        left: Vec<String>,
    },
    Failed(String),
}

#[derive(Debug, Default)]
pub struct SelfHeal {
    saved: Mutex<Option<Saved>>,
    /// The origin marker: tracks delune imported since this started, library-relative,
    /// with when. Only splits these made join by themselves. Kept apart, being big.
    marker: Mutex<Option<BTreeMap<String, u64>>>,
    /// Wakes the pass loop after an import.
    imported: Notify,
    /// Held while a pass runs, so passes run one at a time.
    passes: tokio::sync::Mutex<()>,
    /// Failed downloads with a watcher now.
    watching: Mutex<HashSet<String>>,
    /// How the last pass ended.
    last: Mutex<Option<Ran>>,
    /// The saved [`LibraryOptions`], once read.
    options: Mutex<Option<LibraryOptions>>,
}

impl SelfHeal {
    fn with<T>(&self, app: &AppState, change: impl FnOnce(&mut Saved) -> T) -> T {
        let mut slot = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let saved = slot.get_or_insert_with(|| app.db.load(SAVED).unwrap_or_default());
        let out = change(saved);
        app.db.save(SAVED, &*saved);
        out
    }

    fn read<T>(&self, app: &AppState, look: impl FnOnce(&Saved) -> T) -> T {
        let mut slot = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        look(slot.get_or_insert_with(|| app.db.load(SAVED).unwrap_or_default()))
    }

    fn marker<T>(&self, app: &AppState, change: impl FnOnce(&mut BTreeMap<String, u64>) -> (T, bool)) -> T {
        let mut slot = self.marker.lock().unwrap_or_else(PoisonError::into_inner);
        let marker = slot.get_or_insert_with(|| app.db.load(MARKER).unwrap_or_default());
        let (out, changed) = change(marker);
        if changed {
            app.db.save(MARKER, &*marker);
        }
        out
    }

    /// The library options in force.
    #[must_use]
    pub fn options(&self, app: &AppState) -> LibraryOptions {
        *self
            .options
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(|| app.db.load(OPTIONS).unwrap_or_default())
    }

    /// Whether fixes that change files may run by themselves.
    fn may_fix(&self, app: &AppState) -> bool {
        self.options(app).auto_fix
    }

    /// How the last pass ended.
    #[must_use]
    pub fn last(&self) -> Option<Ran> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn ended(&self, ran: Ran) -> Ran {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(ran.clone());
        ran
    }

    /// Where resuming failed download `id` by itself stands.
    #[must_use]
    pub fn resume_of(&self, app: &AppState, id: &str) -> Option<Resume> {
        self.read(app, |s| s.resumes.get(id).cloned())
    }

    /// Whether failed download `id` was already started again by itself: its next
    /// failure isn't news to its owner.
    #[must_use]
    pub fn resumed_before(&self, app: &AppState, id: &str) -> bool {
        self.read(app, |s| s.resumes.get(id).is_some_and(|r| r.tries > 0))
    }
}

/// Start healing for as long as the server runs. Call once at startup.
pub fn start(app: &AppState) {
    let mut arrivals = app.downloads.arrivals();
    {
        let app = app.clone();
        tokio::spawn(async move {
            loop {
                match arrivals.recv().await {
                    Ok(arrived) => arrival(&app, &arrived),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                        tracing::warn!(missed, "missed some imports: their splits wait for an admin");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }
    {
        let app = app.clone();
        tokio::spawn(async move {
            let mut next_night = tokio::time::Instant::now() + until_night();
            loop {
                let night = tokio::select! {
                    () = app.self_heal.imported.notified() => false,
                    () = tokio::time::sleep_until(next_night) => true,
                };
                if night {
                    next_night = tokio::time::Instant::now() + NIGHTLY;
                    join_new_splits(&app).await;
                    fill_blanks(&app).await;
                } else {
                    // Imports close together are looked at once.
                    tokio::time::sleep(SETTLE).await;
                    join_new_splits(&app).await;
                }
            }
        });
    }
    if let Some(client) = app.soulseek.clone() {
        let sharers: Arc<dyn Sharers> = Arc::new(Soulseek(client));
        let resume: Resumer = Arc::new(crate::downloads::resume_by_itself);
        watch_failures(app, &sharers, &resume);
    }
}

/// Until the next night pass: 03:00 UTC.
fn until_night() -> Duration {
    const DAY: u64 = 24 * 60 * 60;
    let at = now() % DAY;
    let three = 3 * 60 * 60;
    Duration::from_secs(if at < three { three - at } else { DAY - at + three })
}

/// Remember what an import wrote as delune's own (the origin marker), and look for the
/// split it made soon.
pub(crate) fn arrival(app: &AppState, arrived: &Arrived) {
    let at = arrived.job.imported_at.unwrap_or_else(now);
    let files: Vec<&String> = arrived.files.iter().filter(|f| trash::is_safe(f)).collect();
    if files.is_empty() {
        return;
    }
    app.self_heal.marker(app, |marker| {
        for file in files {
            marker.insert(file.clone(), at);
        }
        while marker.len() > MAX_IMPORTED {
            let Some(oldest) = marker.iter().min_by_key(|(_, at)| **at).map(|(f, _)| f.clone()) else { break };
            marker.remove(&oldest);
        }
        ((), true)
    });
    app.self_heal.imported.notify_one();
}

/// Run `pass` within the check limit: it ends done or failed, and a panic fails it.
async fn bounded<F>(pass: F) -> Ran
where
    F: Future<Output = Ran> + Send + 'static,
{
    let running = tokio::spawn(pass);
    let stop = running.abort_handle();
    match tokio::time::timeout(crate::background::CHECK_LIMIT, running).await {
        Ok(Ok(ran)) => ran,
        Ok(Err(_)) => Ran::Failed("It stopped unexpectedly.".to_owned()),
        Err(_) => {
            stop.abort();
            Ran::Failed("It took too long.".to_owned())
        }
    }
}

/// Run one fix as delune itself, as a library job, and wait for how it ends.
async fn run_job<F, Fut>(app: &AppState, plan: Plan, work: F) -> Outcome
where
    F: FnOnce(library_jobs::Progress) -> Fut + Send + 'static,
    Fut: Future<Output = Outcome> + Send + 'static,
{
    let (_, ending) = library_jobs::begin_watched(app, &system(), plan, work);
    ending.await.unwrap_or_else(|_| Err(library_jobs::Failed::new("fix-failed", "The fix stopped unexpectedly.")))
}

// MARK: Split albums

/// A split album that joins by itself, and what Recent changes calls joining it.
#[derive(Debug, Clone)]
struct Join {
    finding: splits::Finding,
    label: String,
}

/// Whether `finding` was made by tracks delune imported (in `imported`) since this
/// started, and so joins by itself: none of it is blocked, some of its tracks are new,
/// and the rest, from before, were one album by themselves, and no song is held twice. A split that was already
/// there before stays for an admin, whatever was added to it since.
fn joins_by_itself(root: &Path, finding: &splits::Finding, imported: &HashSet<&str>) -> Option<Join> {
    // One that would put a copy of a song in the trash, or may be two albums, waits for an admin.
    if finding.blocked.is_some()
        || finding.asks
        || !finding.spellings.is_empty()
        || !finding.extra.is_empty()
        || !finding.files.iter().all(|f| trash::is_safe(f))
    {
        return None;
    }
    let (new, old): (Vec<&String>, Vec<&String>) = finding.files.iter().partition(|f| imported.contains(f.as_str()));
    if new.is_empty() {
        return None;
    }
    let mut before = BTreeSet::new();
    for file in &old {
        // A track that can't be read: whether it was split already can't be told.
        let read = album_tags::read(&root.join(file)).ok()?;
        before.insert(album_tags::navidrome_key(&read));
    }
    if before.len() > 1 {
        return None;
    }
    let into = finding.album.clone();
    let named = new
        .iter()
        .filter_map(|f| album_tags::read(&root.join(f)).ok())
        .find_map(|r| r.values.get(&Field::Album).and_then(|v| v.first()).cloned())
        .filter(|name| title_key(name) != title_key(&into));
    let label = match named {
        Some(name) => format!("Joined {name} into {into}"),
        None if new.len() == 1 => format!("Joined a song into {into}"),
        None => format!("Joined {} songs into {into}", new.len()),
    };
    Some(Join { finding: finding.clone(), label })
}

/// Join every split album made by delune's own imports since this started, each as one
/// job with one trash batch, and tell admins once for each.
pub async fn join_new_splits(app: &AppState) -> Ran {
    let app = app.clone();
    let ran = bounded({
        let app = app.clone();
        async move {
            let _one_at_a_time = app.self_heal.passes.lock().await;
            join_pass(&app).await
        }
    })
    .await;
    if let Ran::Failed(why) = &ran {
        tracing::warn!("joining split albums by themselves failed: {why}");
    }
    app.self_heal.ended(ran)
}

async fn join_pass(app: &AppState) -> Ran {
    // Off: the split stays for Library health to show.
    if !app.self_heal.may_fix(app) {
        return Ran::Done { batches: Vec::new(), left: Vec::new() };
    }
    let Some(root) = app.library.library_dir.clone() else {
        return Ran::Done { batches: Vec::new(), left: Vec::new() };
    };
    let imported: Vec<String> = app.self_heal.marker(app, |m| (m.keys().cloned().collect(), false));
    let joined = app.self_heal.read(app, |s| s.joined.clone());
    if imported.is_empty() {
        return Ran::Done { batches: Vec::new(), left: Vec::new() };
    }
    let ignored = crate::library_health::ignored(app);
    let imports = crate::split_albums::imports(app);
    let looked = tokio::task::spawn_blocking({
        let root = root.clone();
        move || -> Result<Vec<Join>, String> {
            crate::background::readable(&root)?;
            let imported: HashSet<&str> = imported.iter().map(String::as_str).collect();
            let scan = splits::scan_known(&root, &imports, &|_, _| {});
            Ok(scan
                .findings
                .iter()
                .filter(|f| !joined.contains_key(&f.key) && !ignored.contains(&f.key))
                .filter_map(|f| joins_by_itself(&root, f, &imported))
                .collect())
        }
    })
    .await;
    let joins = match looked {
        Ok(Ok(joins)) => joins,
        Ok(Err(why)) => return Ran::Failed(why),
        Err(_) => return Ran::Failed("The check stopped unexpectedly.".to_owned()),
    };
    let (mut batches, mut left) = (Vec::new(), Vec::new());
    for join in joins {
        let key = join.finding.key.clone();
        let plan = Plan {
            kind: LibraryJobKind::SplitFix,
            need: Need::Admin,
            label: join.label.clone(),
            items: vec![join.finding.id.clone()],
        };
        let (root, label) = (root.clone(), join.label.clone());
        let items = vec![Item::Split(join.finding.clone())];
        let outcome = run_job(app, plan, move |progress| async move {
            library_jobs::fix_now(&progress, root, items, Some(label), "delune").await
        })
        .await;
        match outcome {
            Ok(done) if done.fixed > 0 => {
                let Some(batch) = done.batch else { continue };
                app.self_heal.with(app, |s| s.joined.insert(key, batch.clone()));
                tell_admins(app, &join);
                batches.push(batch);
            }
            // It changed since the check: the next pass looks again.
            Ok(_) => {}
            Err(failed) => {
                tracing::info!(code = failed.code, "a split album didn't join by itself: {}", failed.message);
                left.push(format!("{}: {}", failed.code, failed.message));
            }
        }
    }
    Ran::Done { batches, left }
}

/// One notice to each admin: what joined what. Undo is in Recent changes.
fn tell_admins(app: &AppState, join: &Join) {
    let about = crate::notifications::About::album(Some(&join.finding.artist), &join.finding.album);
    for admin in app.accounts.admins() {
        app.notifications.notify_about(
            &admin,
            NotificationKind::Imported,
            crate::notifications::fit(join.finding.album.clone(), crate::notifications::TITLE_CHARS),
            Some(crate::notifications::fit(join.label.clone(), crate::notifications::DETAIL_CHARS)),
            "/settings/library",
            about.clone(),
        );
    }
}

// MARK: Blank tags

/// Whether `album` has a blank this fills: no year on any track, a placeholder title,
/// or no cover at all.
fn has_blank(album: &tagcheck::Album) -> bool {
    album.year.is_none()
        || album.tracks.iter().any(|t| t.generic_title)
        || (album.cover == Some(tagcheck::CoverProblem::Missing) && album.cover_file.is_none())
}

fn asked_key(album: &tagcheck::Album) -> String {
    format!("self-heal-blanks:{}", album.id)
}

/// Fill the blanks of albums that have them, from Deezer, each album as one job with
/// one trash batch. Only blanks: nothing that has a value is changed.
pub async fn fill_blanks(app: &AppState) -> Ran {
    let app = app.clone();
    let ran = bounded({
        let app = app.clone();
        async move {
            let _one_at_a_time = app.self_heal.passes.lock().await;
            fill_pass(&app).await
        }
    })
    .await;
    if let Ran::Failed(why) = &ran {
        tracing::warn!("filling in blank tags by themselves failed: {why}");
    }
    app.self_heal.ended(ran)
}

async fn fill_pass(app: &AppState) -> Ran {
    // Off: blanks stay for Tags and covers to show.
    if !app.self_heal.may_fix(app) {
        return Ran::Done { batches: Vec::new(), left: Vec::new() };
    }
    let Some(root) = app.library.library_dir.clone() else {
        return Ran::Done { batches: Vec::new(), left: Vec::new() };
    };
    let surveyed = tokio::task::spawn_blocking({
        let root = root.clone();
        move || -> Result<Vec<tagcheck::Album>, String> {
            crate::background::readable(&root)?;
            Ok(tagcheck::survey(&root).1)
        }
    })
    .await;
    let albums = match surveyed {
        Ok(Ok(albums)) => albums,
        Ok(Err(why)) => return Ran::Failed(why),
        Err(_) => return Ran::Failed("The check stopped unexpectedly.".to_owned()),
    };
    let filled = app.self_heal.read(app, |s| s.filled.clone());
    let wanted = albums
        .into_iter()
        .filter(|a| has_blank(a) && trash::is_safe(&a.folder) && !filled.contains_key(&a.folder))
        .filter(|a| app.db.looked_up::<bool>(&asked_key(a), ASK_AGAIN_AFTER).is_none())
        .take(LOOKUPS_PER_NIGHT);
    let (mut batches, mut left) = (Vec::new(), Vec::new());
    let mut missed = 0;
    for album in wanted.collect::<Vec<_>>() {
        let asked = asked_key(&album);
        let Ok(proposal) = crate::tag_fixer::propose(app, album).await else {
            // Not an answer about the album, so nothing to remember: it's asked about next time.
            missed += 1;
            if missed >= crate::tag_fixer::GIVE_UP_AFTER {
                left.push("unreachable: Couldn't reach Deezer.".to_owned());
                break;
            }
            continue;
        };
        missed = 0;
        let Some(proposal) = proposal.and_then(crate::tag_fixer::blanks_only) else {
            app.db.remember_lookup(&asked, &true);
            continue;
        };
        let folder = proposal.album().folder.clone();
        let finding = proposal.finding().clone();
        let label = format!("Filled in {} by {}", finding.album, finding.artist);
        let plan =
            Plan { kind: LibraryJobKind::TagFix, need: Need::Admin, label: label.clone(), items: vec![finding.id] };
        let root = root.clone();
        let outcome = run_job(app, plan, move |progress| async move {
            let app = progress.app_state();
            crate::tag_fixer::apply(&progress, &app, root, proposal, label, "delune").await
        })
        .await;
        match outcome {
            Ok(done) => {
                if let Some(batch) = done.batch {
                    app.self_heal.with(app, |s| s.filled.insert(folder, batch.clone()));
                    batches.push(batch);
                }
            }
            Err(failed) => {
                // A cover Deezer wouldn't give isn't asked for again for a while.
                if failed.code == "no-cover" {
                    app.db.remember_lookup(&asked, &true);
                }
                tracing::info!(code = failed.code, "an album's blanks didn't fill in: {}", failed.message);
                left.push(format!("{}: {}", failed.code, failed.message));
            }
        }
    }
    Ran::Done { batches, left }
}

// MARK: Settings

/// `GET /api/v1/library/options`
#[utoipa::path(
    get,
    operation_id = "self_heal_get_options",
    path = "/api/v1/library/options",
    tag = "settings",
    responses(
        (status = 200, description = "OK", body = LibraryOptions),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn get_options(State(app): State<AppState>, _user: CurrentUser) -> Json<LibraryOptions> {
    Json(app.self_heal.options(&app))
}

/// `PUT /api/v1/library/options`
#[utoipa::path(
    put,
    operation_id = "self_heal_set_options",
    path = "/api/v1/library/options",
    tag = "settings",
    request_body = LibraryOptions,
    responses(
        (status = 200, description = "OK", body = LibraryOptions),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_options(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(options): Json<LibraryOptions>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.settings, "change library settings") {
        return denied;
    }
    let before = app.self_heal.options(&app);
    *app.self_heal.options.lock().unwrap_or_else(PoisonError::into_inner) = Some(options);
    crate::audit::settings_changed(&user.username, "library", &before, &options);
    app.db.save(OPTIONS, &options);
    crate::events::changed(&app, crate::events::Topic::Settings);
    Json(options).into_response()
}

// MARK: Failed downloads

/// Whether Soulseek users are online, for resuming downloads from them.
pub trait Sharers: Send + Sync {
    /// Whether `user` is online now: `None` when it can't be told.
    fn online(&self, user: &str) -> BoxFuture<'static, Option<bool>>;
    /// Wait up to `within` for `user` to be online: `Some(true)` once they are,
    /// `Some(false)` when the time ran out, `None` when it can't be told.
    fn back(&self, user: &str, within: Duration) -> BoxFuture<'static, Option<bool>>;
}

struct Soulseek(delune_soulseek::Client);

impl Sharers for Soulseek {
    fn online(&self, user: &str) -> BoxFuture<'static, Option<bool>> {
        let (client, user) = (self.0.clone(), user.to_owned());
        Box::pin(async move {
            let presence = client.user_presence(&user).await.ok()?;
            Some(presence.exists && presence.status != delune_soulseek::UserStatus::Offline)
        })
    }

    fn back(&self, user: &str, within: Duration) -> BoxFuture<'static, Option<bool>> {
        let (client, user) = (self.0.clone(), user.to_owned());
        Box::pin(async move { client.until_online(&user, within).await.ok() })
    }
}

/// Starts failed download `id` again as delune itself (normally
/// `downloads::resume_by_itself`), or says why it didn't.
pub type Resumer = Arc<dyn Fn(&AppState, &str) -> Result<(), &'static str> + Send + Sync>;

/// Watch for plain downloads that fail from now on, and pick up the ones already being
/// watched before a restart.
pub fn watch_failures(app: &AppState, sharers: &Arc<dyn Sharers>, resume: &Resumer) {
    let mut changes = app.downloads.status_changes();
    let (app, sharers, resume) = (app.clone(), sharers.clone(), resume.clone());
    let armed: Vec<String> = app.self_heal.with(&app, |s| {
        // Downloads that are gone need nothing remembered.
        s.resumes.retain(|id, _| app.downloads.get(id).is_some());
        s.resumes.iter().filter(|(_, r)| r.ended.is_none()).map(|(id, _)| id.clone()).collect()
    });
    for id in armed {
        // It may have come back while delune was away: no need to see it offline again.
        watch_one(&app, id, &sharers, &resume, false);
    }
    tokio::spawn(async move {
        loop {
            match changes.recv().await {
                Ok((job, before)) => {
                    if job.status == JobStatus::Failed && before != JobStatus::Failed && plain(&job) {
                        watch_one(&app, job.id, &sharers, &resume, true);
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "missed some download status changes");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// A plain Soulseek download: not a fetch, not an album hunt's (a hunt moves on to the
/// next person by itself).
fn plain(job: &delune_core::api::DownloadJob) -> bool {
    job.hunt_id.is_none() && !crate::downloads::is_external(job) && job.requested_by.is_some()
}

fn watch_one(app: &AppState, id: String, sharers: &Arc<dyn Sharers>, resume: &Resumer, fresh: bool) {
    {
        let mut watching = app.self_heal.watching.lock().unwrap_or_else(PoisonError::into_inner);
        if watching.contains(&id) || watching.len() >= MAX_WATCHED {
            return;
        }
        watching.insert(id.clone());
    }
    let (app, sharers, resume) = (app.clone(), sharers.clone(), resume.clone());
    tokio::spawn(async move {
        let watched = tokio::spawn({
            let (app, id) = (app.clone(), id.clone());
            async move { resume_when_back(&app, &id, sharers.as_ref(), &resume, fresh).await }
        });
        let ended = watched.await.unwrap_or("stopped-unexpectedly");
        tracing::info!(%id, ended, "stopped watching a failed download's sharer");
        app.self_heal.watching.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    });
}

/// Mark resuming `id` by itself as over, saying why. Returns why.
fn give_up(app: &AppState, id: &str, why: &'static str) -> &'static str {
    app.self_heal.with(app, |s| {
        if let Some(resume) = s.resumes.get_mut(id) {
            resume.ended = Some(why.to_owned());
        }
    });
    why
}

/// Wait for failed download `id`'s sharer to be back online, then start it again: at
/// most [`RESUME_TRIES`] times within [`RESUME_WINDOW`] of it first failing. When
/// `fresh` (it just failed) and its sharer is online anyway, it failed for some other
/// reason, and is left for someone to look at. Ends with how it ended; stops as soon as
/// the download isn't a failed one any more (removed, resumed by hand, cancelled).
pub async fn resume_when_back(
    app: &AppState,
    id: &str,
    sharers: &dyn Sharers,
    resume: &Resumer,
    fresh: bool,
) -> &'static str {
    let mut first = fresh;
    loop {
        let Some(job) = app.downloads.get(id) else {
            app.self_heal.with(app, |s| s.resumes.remove(id));
            return "gone";
        };
        if job.status != JobStatus::Failed || !plain(&job) {
            if matches!(job.status, JobStatus::Ready | JobStatus::Imported) {
                app.self_heal.with(app, |s| s.resumes.remove(id));
                return "arrived";
            }
            // Not failed now: a later failure watches again, counting the tries so far.
            return "not-failed";
        }
        let state = app.self_heal.with(app, |s| {
            let entry = s.resumes.entry(id.to_owned()).or_insert_with(|| Resume { since: now(), ..Resume::default() });
            if first {
                entry.ended = None;
            }
            entry.clone()
        });
        if state.ended.is_some() {
            return "ended";
        }
        if state.tries >= RESUME_TRIES {
            return give_up(app, id, "tries");
        }
        let left = (state.since + RESUME_WINDOW).saturating_sub(now());
        if left == 0 {
            return give_up(app, id, "window");
        }
        if first {
            first = false;
            if sharers.online(&job.username).await == Some(true) {
                return give_up(app, id, "sharer-online");
            }
        }
        match sharers.back(&job.username, WATCH_FOR.min(Duration::from_secs(left))).await {
            Some(true) => {
                // Still failed, still theirs to resume: the same checks as Resume by hand.
                if app.downloads.get(id).is_none_or(|j| j.status != JobStatus::Failed) {
                    return "not-failed";
                }
                app.self_heal.with(app, |s| {
                    if let Some(r) = s.resumes.get_mut(id) {
                        r.tries += 1;
                    }
                });
                return match resume(app, id) {
                    Ok(()) => "resumed",
                    Err(why) => give_up(app, id, why),
                };
            }
            Some(false) => {}
            None => tokio::time::sleep(ASK_SOULSEEK_AGAIN.min(Duration::from_secs(left))).await,
        }
    }
}

#[cfg(test)]
pub(crate) fn imported_marker(app: &AppState) -> Vec<String> {
    app.self_heal.marker(app, |m| (m.keys().cloned().collect(), false))
}

#[cfg(test)]
pub(crate) fn set_resume(app: &AppState, id: &str, resume: Resume) {
    app.self_heal.with(app, |s| s.resumes.insert(id.to_owned(), resume));
}
