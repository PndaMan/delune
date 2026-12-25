//! Quality upgrades: a slow walk through the Navidrome library, a hundred albums an hour
//! and one whole pass a day at most, listing albums with lossy tracks (and, when the
//! server wants hi-res, CD-quality ones) for admins. Upgrade starts the usual FLAC-only
//! album hunt for a better copy, even though the library has the album. Nothing is
//! replaced until someone imports the new copy from review ("Ready to check"); the import
//! then moves the old tracks to the library's trash. [`super::ahead`] searches for better
//! copies in the background and marks the ones it found, so Upgrade knows before it's
//! tapped.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, CheckProgress, HuntBatch, HuntRequest, MinQuality, Permissions, UpgradeAlbum, Upgrades,
};
use delune_core::{Codec, Quality};
use serde::{Deserialize, Serialize};

use super::{lock, now};
use crate::AppState;
use crate::accounts::CurrentUser;

pub(super) const KEY: &str = "watch-upgrades";
/// Library albums looked at each hour.
const BATCH: u32 = 100;
/// Albums listed at a time when only counting them: Navidrome's most.
const COUNT_PAGE: u32 = 500;
/// A whole pass starts at most this often.
const PASS_EVERY: u64 = 24 * 60 * 60;
/// Upgrades one Upgrade all starts, so one tap can't flood Soulseek.
const BULK: usize = 20;
/// Where upgrades are listed, for notifications: the web UI's Library settings.
pub(crate) const LINK: &str = "/settings/library";

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Stored {
    /// What a better copy could replace, by Navidrome album id.
    #[serde(default)]
    pub(super) albums: BTreeMap<String, UpgradeAlbum>,
    /// Where the walk continues.
    #[serde(default)]
    offset: u32,
    /// When this pass started.
    #[serde(default)]
    pass_started: u64,
    /// Albums this pass has looked at, so ones gone from the library drop off at its end.
    #[serde(default)]
    pass_seen: BTreeSet<String>,
    /// When the last whole pass finished.
    #[serde(default)]
    checked_at: Option<u64>,
    /// How many albums the library had when the first pass counted them.
    #[serde(default)]
    total: Option<u32>,
    /// Better copies looked for ahead.
    #[serde(default)]
    pub(super) ahead: super::ahead::Ahead,
}

/// One track's quality, from what Navidrome says about its file.
pub(crate) fn song_quality(
    suffix: Option<&str>,
    bit_rate: Option<u32>,
    bit_depth: Option<u8>,
    sample_rate: Option<u32>,
) -> Option<Quality> {
    let codec = Codec::from_extension(suffix?)?;
    Some(if codec.is_lossless() {
        Quality { codec, bit_depth, sample_rate, bitrate_kbps: None, vbr: false }
    } else {
        Quality { codec, bit_depth: None, sample_rate: None, bitrate_kbps: bit_rate, vbr: false }
    })
}

/// What an album's tracks say about it: the worst track's label, whether any is lossy,
/// and what an upgrade would hunt for. `None` when it's as good as wanted (or unknown).
pub(crate) fn assess(tracks: &[Quality], hires_wanted: bool) -> Option<(String, bool, MinQuality)> {
    let worst = tracks.iter().min_by(|a, b| {
        if a.beats(b) {
            std::cmp::Ordering::Greater
        } else if b.beats(a) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    })?;
    if !worst.codec.is_lossless() {
        let target = if hires_wanted { MinQuality::HiRes } else { MinQuality::Lossless };
        return Some((worst.to_string(), true, target));
    }
    let cd = |q: &Quality| q.bit_depth.unwrap_or(16) <= 16 && q.sample_rate.unwrap_or(44_100) <= 48_000;
    (hires_wanted && tracks.iter().all(cd)).then(|| (worst.to_string(), false, MinQuality::HiRes))
}

impl Stored {
    /// How far the first pass has got. Later ones go over a list that's already whole.
    fn progress(&self) -> Option<CheckProgress> {
        let total = self.total.filter(|_| self.checked_at.is_none())?;
        // The stretch being looked at counts too: what it finds is listed as it goes.
        let done = u64::from(self.offset).max(self.pass_seen.len() as u64).min(u64::from(total));
        Some(CheckProgress { done, total: u64::from(total) })
    }
}

/// How many albums the library has: Navidrome only says so by listing them.
async fn count(navidrome: &delune_navidrome::Client) -> Option<u32> {
    let mut total = 0;
    loop {
        let page = u32::try_from(navidrome.albums(total, COUNT_PAGE).await.ok()?.len()).ok()?;
        total += page;
        if page < COUNT_PAGE {
            return Some(total);
        }
    }
}

/// Look at the next stretch of the library. Returns albums newly found worth upgrading.
pub(crate) async fn walk(app: &AppState) -> Vec<UpgradeAlbum> {
    let Some(navidrome) = &app.navidrome else { return Vec::new() };
    let offset = {
        let mut stored = lock(&app.watch.upgrades);
        if stored.offset == 0 {
            if stored.checked_at.is_some() && now().saturating_sub(stored.pass_started) < PASS_EVERY {
                return Vec::new();
            }
            stored.pass_started = now();
            stored.pass_seen.clear();
        }
        stored.offset
    };
    let uncounted = {
        let stored = lock(&app.watch.upgrades);
        stored.checked_at.is_none() && stored.total.is_none()
    };
    if uncounted && let Some(total) = count(navidrome).await {
        lock(&app.watch.upgrades).total = Some(total);
    }
    let hires_wanted = app.automation.upgrade_to() == MinQuality::HiRes;
    let albums = match navidrome.albums(offset, BATCH).await {
        Ok(albums) => albums,
        Err(error) => {
            tracing::debug!(%error, "couldn't list the library for upgrades");
            return Vec::new();
        }
    };
    let finished = albums.len() < BATCH as usize;
    let mut found = Vec::new();
    for album in albums {
        let Ok(full) = navidrome.album(&album.id).await else { continue };
        let qualities: Vec<Quality> = full
            .song
            .iter()
            .filter_map(|s| song_quality(s.suffix.as_deref(), s.bit_rate, s.bit_depth, s.sampling_rate))
            .collect();
        let verdict = assess(&qualities, hires_wanted);
        {
            let mut stored = lock(&app.watch.upgrades);
            stored.pass_seen.insert(album.id.clone());
            match verdict {
                Some((quality, lossy, target)) => {
                    // What was found ahead stays until it's looked for again.
                    let better = stored.albums.get(&album.id).and_then(|a| a.better.clone());
                    let entry = UpgradeAlbum {
                        id: album.id.clone(),
                        artist: full.artist.clone().unwrap_or_default(),
                        title: full.name.clone(),
                        year: album.year,
                        cover: album.cover_art.as_ref().map(|c| format!("/api/v1/library/cover/{}", encode(c))),
                        quality,
                        lossy,
                        target,
                        better,
                    };
                    if !stored.albums.contains_key(&album.id) {
                        found.push(entry.clone());
                    }
                    stored.albums.insert(album.id.clone(), entry);
                }
                None => {
                    stored.albums.remove(&album.id);
                }
            }
        }
        // Navidrome is local, but it's also playing music.
        tokio::time::sleep(Duration::from_millis(if cfg!(test) { 0 } else { 100 })).await;
    }
    {
        let mut stored = lock(&app.watch.upgrades);
        if finished {
            let seen = std::mem::take(&mut stored.pass_seen);
            stored.albums.retain(|id, _| seen.contains(id));
            stored.offset = 0;
            stored.checked_at = Some(now());
        } else {
            stored.offset = offset + BATCH;
        }
        app.watch.save(KEY, &*stored);
    }
    if !found.is_empty() || finished {
        crate::events::changed(app, crate::events::Topic::Automation);
    }
    found
}

fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Only people who may approve see the library's upgrades.
fn may_see(p: &Permissions) -> bool {
    p.approve
}

/// Starting one needs that, and hunting.
pub(super) fn may_upgrade(p: &Permissions) -> bool {
    p.approve && p.search && p.download
}

fn hunt_for(album: &UpgradeAlbum) -> HuntRequest {
    HuntRequest {
        artist: album.artist.clone(),
        album: album.title.clone(),
        year: album.year,
        cover: album.cover.clone(),
        deezer_id: None,
        tracks: Vec::new(),
        // FLAC only, whatever happens; hi-res when that's what's missing.
        min_quality: album.target.at_least_lossless(),
        playlist: None,
        // The library has it: that's the point.
        again: true,
        via: delune_core::api::HuntVia::Soulseek,
        // The better copy takes the library album's place, not a second one beside it.
        target_album: Some(delune_core::api::TargetAlbum { artist: album.artist.clone(), album: album.title.clone() }),
    }
}

/// Add an album worth upgrading, for tests.
#[cfg(test)]
pub(crate) fn add_for_tests(app: &AppState, album: UpgradeAlbum) {
    lock(&app.watch.upgrades).albums.insert(album.id.clone(), album);
}

/// How many albums `list` shows `user`; nothing until the walk has looked at some.
pub(crate) fn listed(app: &AppState, user: &CurrentUser) -> Option<usize> {
    let stored = lock(&app.watch.upgrades);
    let looked = stored.checked_at.is_some() || !stored.albums.is_empty();
    (may_see(&user.permissions) && looked).then(|| stored.albums.len())
}

/// `GET /api/v1/library/upgrades`
#[utoipa::path(
    get,
    operation_id = "library_upgrades",
    path = "/api/v1/library/upgrades",
    tag = "library",
    responses(
        (status = 200, description = "Worst first", body = delune_core::api::Upgrades),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(may_see, "see upgrades") {
        return denied;
    }
    let stored = lock(&app.watch.upgrades);
    let mut albums: Vec<UpgradeAlbum> = stored.albums.values().cloned().collect();
    // Ones with a better copy found first, then lossy ones, then by artist and title.
    albums.sort_by(|a, b| {
        b.better
            .is_some()
            .cmp(&a.better.is_some())
            .then_with(|| b.lossy.cmp(&a.lossy))
            .then_with(|| a.artist.to_lowercase().cmp(&b.artist.to_lowercase()))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    Json(Upgrades { albums, checked_at: stored.checked_at, progress: stored.progress() }).into_response()
}

/// `POST /api/v1/library/upgrades/{id}`: hunt a better copy of one album.
#[utoipa::path(
    post,
    operation_id = "library_upgrade",
    path = "/api/v1/library/upgrades/{id}",
    tag = "library",
    params(("id" = String, Path, description = "The album's id in Navidrome")),
    responses(
        (status = 201, description = "Hunting", body = delune_core::api::Hunt),
        (status = 200, description = "Already hunting", body = delune_core::api::Hunt),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 404, description = "Not an album worth upgrading", body = delune_core::api::ApiError),
        (status = 409, description = "Too many going", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn upgrade(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(denied) = user.refuse_unless(may_upgrade, "upgrade albums") {
        return denied;
    }
    let Some(album) = lock(&app.watch.upgrades).albums.get(&id).cloned() else {
        return error(StatusCode::NOT_FOUND, "no-such-upgrade", "That album doesn't need an upgrade.");
    };
    match crate::hunts::create_hunt(&app, &user.username, hunt_for(&album)) {
        Ok((fresh, hunt)) => {
            if fresh {
                crate::hunts::launch(&app, &hunt.id);
                crate::hunts::changed(&app);
            }
            (if fresh { StatusCode::CREATED } else { StatusCode::OK }, Json(hunt)).into_response()
        }
        Err(response) => *response,
    }
}

/// `POST /api/v1/library/upgrades/all`: hunt better copies of the next few albums.
#[utoipa::path(
    post,
    operation_id = "library_upgrade_all",
    path = "/api/v1/library/upgrades/all",
    tag = "library",
    responses(
        (status = 200, description = "How many started; at most 20 at a time", body = delune_core::api::HuntBatch),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 409, description = "Too many going", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn upgrade_all(State(app): State<AppState>, user: CurrentUser) -> Response {
    if let Some(denied) = user.refuse_unless(may_upgrade, "upgrade albums") {
        return denied;
    }
    let mut albums: Vec<UpgradeAlbum> = lock(&app.watch.upgrades).albums.values().cloned().collect();
    albums.sort_by_key(|a| !a.lossy);
    let mut batch = HuntBatch { started: 0, already: 0, in_library: 0 };
    for album in albums.iter().take(BULK) {
        match crate::hunts::create_hunt(&app, &user.username, hunt_for(album)) {
            Ok((true, hunt)) => {
                crate::hunts::launch(&app, &hunt.id);
                batch.started += 1;
            }
            Ok((false, _)) => batch.already += 1,
            // Over a limit: keep what started, or say why nothing did.
            Err(response) if batch.started == 0 && batch.already == 0 => return *response,
            Err(_) => break,
        }
    }
    if batch.started > 0 {
        crate::hunts::changed(&app);
    }
    Json(batch).into_response()
}
