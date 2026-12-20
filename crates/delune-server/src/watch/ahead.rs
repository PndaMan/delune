//! Upgrades found ahead: before anyone taps Upgrade, delune quietly searches Soulseek for
//! a better copy of the albums [`super::upgrades`] listed, and marks the ones it found
//! ("FLAC 24/96") so Get starts a hunt that already knows there's something to get.
//! Nothing is downloaded until someone taps it.
//!
//! The searches are the hunts' own, so they find what a hunt would. They're kept few: a
//! small round every half hour, one album at a time, at most [`PER_DAY`] a day, never an
//! album already being hunted, and each album looked at again only after a week (three
//! days when a copy was found, since sharers come and go).

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use delune_core::api::{Hunt, HuntStatus, HuntTrack, NotificationKind, UpgradeAlbum};
use delune_library::album_check::ExpectedTrack;
use serde::{Deserialize, Serialize};

use super::{lock, now};
use crate::AppState;

/// Albums looked for in one round.
pub(crate) const ROUND: usize = 3;
/// Albums looked for in a day, all told.
pub(crate) const PER_DAY: u32 = 30;
/// How often a round starts.
const EVERY: Duration = Duration::from_secs(30 * 60);
/// An album nothing better was found for is looked for again after this.
pub(crate) const AGAIN_AFTER: u64 = 7 * 24 * 60 * 60;
/// An album a better copy was found for is looked for again after this.
pub(crate) const FOUND_AGAIN_AFTER: u64 = 3 * 24 * 60 * 60;

/// What's been looked for, and today's allowance.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Ahead {
    /// When each album was last looked for, by Navidrome album id.
    #[serde(default)]
    looked: BTreeMap<String, u64>,
    /// Days since 1970, and albums looked for that day.
    #[serde(default)]
    day: u64,
    #[serde(default)]
    spent: u32,
}

/// The next albums to look for at `at`, booked so they count against today's
/// allowance: never looked for first, then lossy ones, then the longest ago. Albums
/// `hunting` says are being hunted already are left alone.
pub(crate) fn due(
    albums: &BTreeMap<String, UpgradeAlbum>,
    ahead: &mut Ahead,
    at: u64,
    hunting: impl Fn(&UpgradeAlbum) -> bool,
) -> Vec<UpgradeAlbum> {
    let today = at / 86_400;
    if ahead.day != today {
        ahead.day = today;
        ahead.spent = 0;
    }
    ahead.looked.retain(|id, _| albums.contains_key(id));
    let left = PER_DAY.saturating_sub(ahead.spent) as usize;
    let mut waiting: Vec<(&UpgradeAlbum, Option<u64>)> = albums
        .values()
        .map(|a| (a, ahead.looked.get(&a.id).copied()))
        .filter(|(a, looked)| {
            let again = if a.better.is_some() { FOUND_AGAIN_AFTER } else { AGAIN_AFTER };
            looked.is_none_or(|t| at.saturating_sub(t) >= again)
        })
        .filter(|(a, _)| !hunting(a))
        .collect();
    waiting.sort_by_key(|(a, looked)| (looked.is_some(), !a.lossy, looked.unwrap_or(0)));
    let picked: Vec<UpgradeAlbum> = waiting.into_iter().take(ROUND.min(left)).map(|(a, _)| a.clone()).collect();
    for album in &picked {
        ahead.looked.insert(album.id.clone(), at);
    }
    ahead.spent += u32::try_from(picked.len()).unwrap_or(u32::MAX);
    picked
}

/// Whether someone's hunt for this album is still going.
fn hunted(hunts: &[Hunt], album: &UpgradeAlbum) -> bool {
    hunts.iter().any(|h| {
        !matches!(h.status, HuntStatus::Done | HuntStatus::Cancelled)
            && h.artist.eq_ignore_ascii_case(&album.artist)
            && h.album.eq_ignore_ascii_case(&album.title)
    })
}

/// A hunt that's never saved or started, for searching the way a real one would.
fn probe_hunt(album: &UpgradeAlbum, tracks: Vec<HuntTrack>, deezer_id: Option<u64>) -> Option<Hunt> {
    // Built from JSON so fields a hunt gains later take their defaults here too.
    serde_json::from_value(serde_json::json!({
        "id": format!("ahead-{}", album.id),
        "artist": album.artist,
        "album": album.title,
        "year": album.year,
        "cover": album.cover,
        "tracks": tracks,
        "requested_by": "",
        "created_at": now(),
        "status": HuntStatus::Searching,
        "min_quality": album.target.at_least_lossless(),
        "attempts": [],
        "options": [],
        "download_id": null,
        "playlist": null,
        "message": null,
        "last_searched": null,
        "deezer_id": deezer_id,
    }))
    .ok()
}

/// Search for a better copy of `album` the way its hunt would: the copy's quality, like
/// `FLAC 24/96`, or `None` when no complete one at the wanted quality turned up.
async fn look(app: &AppState, client: &delune_soulseek::Client, album: &UpgradeAlbum) -> Option<String> {
    let listed = crate::music::find_album(app, Some(&album.artist), &album.title).await;
    let deezer_id = listed.as_ref().and_then(|(best, _, _)| best.get("id")).and_then(serde_json::Value::as_u64);
    let tracks = match deezer_id {
        Some(id) => crate::hunts::deezer_tracks(app, id).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let hunt = probe_hunt(album, tracks, deezer_id)?;
    let found = crate::hunts::search(app, client, &hunt, false).await;
    let expected: Vec<ExpectedTrack> = hunt
        .tracks
        .iter()
        .map(|t| ExpectedTrack {
            disc: t.disc.max(1),
            position: t.position,
            title: t.title.clone(),
            duration_secs: t.duration_secs,
        })
        .collect();
    let choice = crate::hunts::choose(&hunt, &expected, &found, &HashSet::new(), app.automation.preferred_quality());
    choice.best.and_then(|best| best.quality).map(|q| q.to_string())
}

/// One round: look for a better copy of the next few albums, mark what was found, and
/// tell the people who may upgrade about each new find.
pub(crate) async fn round(app: &AppState) {
    let Some(client) = app.soulseek.clone() else { return };
    if !matches!(*client.state().borrow(), delune_soulseek::SessionState::Online { .. }) {
        return;
    }
    let hunts = app.hunts.snapshot();
    let albums = {
        let mut stored = lock(&app.watch.upgrades);
        let stored = &mut *stored;
        let picked = due(&stored.albums, &mut stored.ahead, now(), |a| hunted(&hunts, a));
        app.watch.save(super::upgrades::KEY, &*stored);
        picked
    };
    for album in albums {
        let better = look(app, &client, &album).await;
        let news = {
            let mut stored = lock(&app.watch.upgrades);
            let Some(entry) = stored.albums.get_mut(&album.id) else { continue };
            let news = better.is_some() && entry.better.is_none();
            entry.better.clone_from(&better);
            app.watch.save(super::upgrades::KEY, &*stored);
            news
        };
        crate::events::changed(app, crate::events::Topic::Automation);
        if let (true, Some(better)) = (news, better) {
            tracing::info!(artist = %album.artist, album = %album.title, %better, "found a better copy ahead");
            tell(app, &album, &better);
        }
    }
}

/// Tell everyone who may upgrade that a better copy of `album` is there to get.
fn tell(app: &AppState, album: &UpgradeAlbum, better: &str) {
    for username in app.accounts.admins() {
        let may = app.accounts.person(&username).is_some_and(|p| super::upgrades::may_upgrade(&p.permissions));
        if !may {
            continue;
        }
        let about = crate::notifications::About::album(Some(&album.artist), &album.title).cover(album.cover.as_deref());
        super::tell(
            app,
            &username,
            NotificationKind::UpgradeFound,
            format!("{} in {better}", album.title),
            Some(album.artist.clone()),
            super::upgrades::LINK,
            about,
        );
    }
}

/// Look ahead for upgrades every half hour, for as long as the server runs. Call once
/// at startup.
pub fn start(app: &AppState) {
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10 * 60)).await;
        loop {
            round(&app).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}
