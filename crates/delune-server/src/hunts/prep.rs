//! Hunts start the moment someone asks. Each goes in straight away, `looking_up`,
//! and its tracklist (Deezer) and whether the library already has it (Navidrome)
//! are looked up here in the background, a few albums at a time, before its search
//! starts. Clients follow along through the `hunts` topic.
//!
//! The person is captured before anything is spawned, and a lookup only ever moves
//! on their own hunts. Their rights are checked again before the search starts: someone
//! who lost the right to download meanwhile gets nothing started.

use std::time::Duration;

use axum::response::Response;
use delune_core::api::{Hunt, HuntRequest, HuntStatus, HuntVia};
use futures_util::StreamExt as _;

use super::{changed, create_hunt, in_library, launch, with_deezer};
use crate::AppState;

/// Albums looked up at once, per batch.
const AT_ONCE: usize = 4;
/// The longest each lookup waits. One that runs out counts as finding nothing, and
/// the search fills in the tracklist instead.
const LOOKUP_FOR: Duration = Duration::from_secs(45);

/// How long one album asked for by hand waits on the library before it starts anyway
/// (and the library is asked again in the background).
pub(crate) const ASK_LIBRARY_FOR: Duration = Duration::from_secs(2);

/// Why a hunt stopped before it was searched for.
pub(crate) const NOT_ALLOWED: &str = "You can't download any more. Ask an admin.";
/// What a hunt says when the library turned out to have the album already.
pub(crate) const IN_LIBRARY: &str = "Already in your library.";

/// Make `username`'s hunt for `request`, looking up, or find the one already going.
/// Nothing is looked up yet: pass the new ones to [`look_up`].
pub(crate) fn insert(app: &AppState, username: &str, request: &HuntRequest) -> Result<(bool, Hunt), Box<Response>> {
    let (fresh, hunt) = create_hunt(app, username, request.clone())?;
    if !fresh {
        return Ok((false, hunt));
    }
    let marked = app.hunts.update(&hunt.id, |h| h.looking_up = true).unwrap_or(hunt);
    Ok((true, marked))
}

/// Look up `username`'s new hunts in the background, then search for each. When
/// some turn out to be in the library already and they came from `username`'s saved
/// playlist `saved`, that playlist is looked at again.
pub(crate) fn look_up(app: &AppState, username: &str, hunts: Vec<(String, HuntRequest)>, saved: Option<String>) {
    if hunts.is_empty() {
        return;
    }
    let (app, username) = (app.clone(), username.to_owned());
    tokio::spawn(async move {
        let found = futures_util::stream::iter(hunts)
            .map(|(id, request)| {
                let (app, username) = (&app, username.as_str());
                async move { prepare(app, username, &id, request).await }
            })
            .buffer_unordered(AT_ONCE)
            .collect::<Vec<Prepared>>()
            .await;
        if found.contains(&Prepared::InLibrary)
            && let Some(id) = saved
            && app.mirrors.by_id(&id).is_some_and(|m| m.owner == username)
        {
            crate::mirrors::check(&app, &id);
            crate::events::changed(&app, crate::events::Topic::Playlists);
        }
    });
}

/// Carry on with a hunt that was still being looked up when delune stopped. An
/// approved request's hunt goes on under that approval, which was saved before its
/// lookup began.
pub(crate) fn resume(app: &AppState, hunt: &Hunt) {
    let request = request_of(hunt);
    if crate::requests::approves(app, hunt) {
        crate::requests::follow(app, &hunt.requested_by, &hunt.id, request);
        return;
    }
    look_up(app, &hunt.requested_by, vec![(hunt.id.clone(), request)], None);
}

/// Look hunt `hunt` up again when it was cancelled for want of the right to download
/// although a request someone approved covers it, and no other hunt for the album has
/// taken its place.
pub(crate) fn reopen(app: &AppState, hunt: &Hunt) {
    if !crate::requests::approves(app, hunt) {
        return;
    }
    let same = |h: &Hunt| {
        h.id != hunt.id
            && h.requested_by == hunt.requested_by
            && h.artist.eq_ignore_ascii_case(&hunt.artist)
            && h.album.eq_ignore_ascii_case(&hunt.album)
            && super::active(h.status)
    };
    if app.hunts.snapshot().iter().any(same) {
        return;
    }
    let Some(reopened) = app.hunts.update(&hunt.id, |h| {
        if h.status == HuntStatus::Cancelled && h.message.as_deref() == Some(NOT_ALLOWED) {
            h.status = HuntStatus::Searching;
            h.message = None;
            h.looking_up = true;
        }
    }) else {
        return;
    };
    if reopened.looking_up {
        changed(app);
        resume(app, &reopened);
    }
}

/// What hunt `hunt` asked for.
fn request_of(hunt: &Hunt) -> HuntRequest {
    HuntRequest {
        artist: hunt.artist.clone(),
        album: hunt.album.clone(),
        year: hunt.year,
        cover: hunt.cover.clone(),
        deezer_id: hunt.deezer_id,
        tracks: hunt.tracks.clone(),
        min_quality: hunt.min_quality,
        playlist: hunt.playlist.clone(),
        again: false,
        via: HuntVia::Soulseek,
        target_album: hunt.target_album.clone(),
    }
}

/// Look up and start the hunt an approved request made for `username`, who asked for
/// it ([`insert`] first). Someone who manages delune said yes, so that stands in for
/// the asker's own right to download. `true` when the library turned out to have it.
pub(crate) async fn approved(app: &AppState, username: &str, id: &str, request: HuntRequest) -> bool {
    prepare_with(app, username, id, request, true).await == Prepared::InLibrary
}

/// Drop hunt `id` while it hasn't got a copy going: a request withdrawn after it was
/// approved takes its search along, the way a wishlist item goes. `true` when it went.
pub(crate) async fn withdraw(app: &AppState, id: &str) -> bool {
    let dropped = {
        let mut items = app.hunts.lock();
        let before = items.len();
        items.retain(|h| !(h.id == id && h.download_id.is_none() && super::active(h.status)));
        let dropped = items.len() != before;
        if dropped {
            app.hunts.save(&items);
        }
        dropped
    };
    if dropped {
        // Nor is anything it left part way.
        crate::downloads::forget_stopped(app, id, None).await;
        changed(app);
    }
    dropped
}

/// How one hunt's lookup ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prepared {
    /// Searching for it now.
    Launched,
    /// The library has it: the hunt is done.
    InLibrary,
    /// Stopped, with the reason on the hunt.
    Refused,
    /// Not `username`'s, gone, or no longer waiting on this.
    Skipped,
}

/// Whether hunt `hunt` is `username`'s and still waiting on its lookup.
fn waiting(hunt: &Hunt, username: &str) -> bool {
    hunt.requested_by == username && hunt.looking_up && hunt.status == HuntStatus::Searching
}

/// Look up hunt `id`'s tracklist and whether the library has it, then start its
/// search: only when it's `username`'s, and they may still download by then.
async fn prepare(app: &AppState, username: &str, id: &str, request: HuntRequest) -> Prepared {
    prepare_with(app, username, id, request, false).await
}

/// [`prepare`]; `approved` when a request someone approved asked for it, which stands
/// in for the right to download.
async fn prepare_with(app: &AppState, username: &str, id: &str, request: HuntRequest, approved: bool) -> Prepared {
    if !app.hunts.get(id).is_some_and(|h| waiting(&h, username)) {
        return Prepared::Skipped;
    }
    let via = request.via;
    let request = tokio::time::timeout(LOOKUP_FOR, with_deezer(app, request.clone())).await.unwrap_or(request);
    let have = tokio::time::timeout(LOOKUP_FOR, in_library(app, &request)).await.unwrap_or(false);
    let allowed =
        approved || app.accounts.person(username).is_some_and(|p| p.permissions.search && p.permissions.download);
    let mut outcome = Prepared::Skipped;
    app.hunts.update(id, |h| {
        if !waiting(h, username) {
            return;
        }
        h.looking_up = false;
        if h.tracks.is_empty() && !request.tracks.is_empty() {
            h.tracks = request.tracks;
        }
        outcome = if !allowed {
            h.status = HuntStatus::Cancelled;
            h.message = Some(NOT_ALLOWED.into());
            Prepared::Refused
        } else if have {
            h.status = HuntStatus::Done;
            h.message = Some(IN_LIBRARY.into());
            Prepared::InLibrary
        } else {
            Prepared::Launched
        };
    });
    if outcome == Prepared::Launched {
        if via == HuntVia::External {
            let (app, id) = (app.clone(), id.to_owned());
            tokio::spawn(async move {
                // Refused after all (the downloader went, or it isn't on Deezer): Soulseek it is.
                if let Err(why) = super::fetch_external(&app, &id).await {
                    tracing::info!(%id, ?why, "fetch with the outside downloader didn't start");
                    launch(&app, &id);
                }
            });
        } else {
            launch(app, id);
        }
    }
    changed(app);
    outcome
}

#[cfg(test)]
mod tests;
