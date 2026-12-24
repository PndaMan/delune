//! Saved playlists: pasted playlists someone kept, and what of them is missing.
//!
//! When someone pastes a playlist and taps Get, it's kept in their Playlists. A saved
//! playlist is a [`Mirror`] with `saved` set: its songs in the original's order, each
//! on the album it was found on, and whether the library has it. Which songs the
//! library has is looked up in the background (after saving, after an import of one
//! of its albums, and when it's opened and was last looked at a while ago). What's
//! being done about each missing album comes from album hunts as they are now.
//!
//! Only the owner sees a saved playlist; admins can read anyone's but not change it.
//! Nothing downloads unless someone asks, and "Get all" only ever starts hunts or
//! fetches free FLAC: never a lossy copy, never Bandcamp.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{
    ApiError, DownloadJob, FreeSource, Hunt, HuntRequest, HuntStatus, MinQuality, MissingState, SavePlaylistRequest,
    SavedAlbum, SavedPlaylist, SavedPlaylistGet, SavedPlaylistSummary, SavedSong,
};
use serde::Deserialize;

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::artwork::{names_match, normalize};
use crate::events::{Topic, changed};
use crate::mirrors::{Mirror, MirrorAlbum};

/// Albums one saved playlist may name.
const MAX_ALBUMS: usize = 1000;
/// The longest artist, album or title kept.
const MAX_NAME: usize = 500;
/// How long what the library has is trusted before an open looks again.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "no-such-playlist", "That playlist isn't saved.")
}

/// Saved playlist `id`, when `user` may see it: their own, or anyone's for an admin.
fn visible(app: &AppState, user: &CurrentUser, id: &str) -> Result<Mirror, Box<Response>> {
    app.mirrors.by_id(id).filter(|m| m.owner == user.username || user.admin).ok_or_else(|| Box::new(not_found()))
}

/// Saved playlist `id`, when it's `user`'s own: only they change it. 404 for one
/// they can't see, 403 for someone else's an admin can.
fn own(app: &AppState, user: &CurrentUser, id: &str) -> Result<Mirror, Box<Response>> {
    let mirror = visible(app, user, id)?;
    if mirror.owner == user.username {
        Ok(mirror)
    } else {
        Err(Box::new(error(StatusCode::FORBIDDEN, "not-allowed", "Only its owner can change a playlist.")))
    }
}

fn same_album(hunt: &Hunt, album: &MirrorAlbum) -> bool {
    names_match(&normalize(&hunt.artist), &normalize(&album.artist))
        && names_match(&normalize(&hunt.album), &normalize(&album.album))
}

/// Where a missing album is, from the latest hunt for it (if any), its download, and
/// whether the library is about to be looked at again.
fn missing_state(hunt: Option<&Hunt>, job: Option<&DownloadJob>, checking: bool) -> (MissingState, Option<u8>) {
    let Some(hunt) = hunt else { return (MissingState::NotStarted, None) };
    let state = match hunt.status {
        HuntStatus::Cancelled => MissingState::NotStarted,
        HuntStatus::Searching => MissingState::Looking,
        HuntStatus::Downloading | HuntStatus::Checking => MissingState::Downloading,
        HuntStatus::Review => MissingState::Review,
        // Imported: the songs show once the library is looked at again.
        HuntStatus::Done if checking => MissingState::Downloading,
        HuntStatus::Done => MissingState::NotFound,
        HuntStatus::NeedsPick | HuntStatus::Watching => match hunt.free_offer.as_ref().map(|o| o.source) {
            Some(FreeSource::InternetArchive) => MissingState::FreeFlac,
            Some(FreeSource::Bandcamp) => MissingState::Bandcamp,
            None if hunt.options.is_empty() => MissingState::NotFound,
            None if hunt.no_flac => MissingState::NoFlac,
            None if hunt.status == HuntStatus::NeedsPick => MissingState::NoFullCopy,
            None => MissingState::NotFound,
        },
    };
    let progress = (state == MissingState::Downloading)
        .then(|| job.filter(|j| j.total_bytes > 0))
        .flatten()
        .map(|j| u8::try_from((j.bytes.min(j.total_bytes) * 100) / j.total_bytes).unwrap_or(100));
    (state, progress)
}

/// A saved playlist as clients see it, with each missing album's state now.
fn view(app: &AppState, mirror: &Mirror) -> SavedPlaylist {
    let hunts = app.hunts.snapshot();
    let checking = crate::mirrors::being_checked(app, &mirror.id);
    let albums = mirror
        .albums
        .iter()
        .enumerate()
        .map(|(i, album)| {
            let missing = count(mirror.songs.iter().filter(|s| !s.have && s.on == Some(count(i))).count());
            // Newest first, so the latest hunt for the album speaks for it.
            let hunt = hunts.iter().find(|h| h.requested_by == mirror.owner && same_album(h, album));
            let (state, progress) = if missing == 0 {
                (None, None)
            } else {
                let job = hunt.and_then(|h| h.download_id.as_deref()).and_then(|id| app.downloads.get(id));
                let (state, progress) = missing_state(hunt, job.as_ref(), checking);
                (Some(state), progress)
            };
            SavedAlbum {
                artist: album.artist.clone(),
                album: album.album.clone(),
                year: album.year,
                cover: album.cover.clone(),
                deezer_id: album.deezer_id,
                missing,
                state,
                hunt_id: hunt.filter(|h| h.status != HuntStatus::Cancelled).map(|h| h.id.clone()),
                progress,
                free_url: hunt.and_then(|h| h.free_offer.as_ref()).map(|o| o.url.clone()),
            }
        })
        .collect();
    let songs: Vec<SavedSong> = mirror
        .songs
        .iter()
        .map(|s| SavedSong {
            title: s.title.clone(),
            artist: s.artist.clone(),
            duration_secs: s.duration_secs,
            album: s.on,
            in_library: s.have,
        })
        .collect();
    let navidrome_link = mirror.navidrome_id.as_ref().and_then(|id| {
        crate::server_settings::navidrome_url(app)
            .map(|base| format!("{}/app/#/playlist/{id}/show", base.trim_end_matches('/')))
    });
    SavedPlaylist {
        id: mirror.id.clone(),
        owner: mirror.owner.clone(),
        title: mirror.title.clone(),
        provider: mirror.provider,
        url: mirror.url.clone(),
        created_at: mirror.created_at,
        missing: count(songs.iter().filter(|s| !s.in_library).count()),
        songs,
        albums,
        navidrome_id: mirror.navidrome_id.clone(),
        navidrome_link,
    }
}

fn summary(mirror: &Mirror) -> SavedPlaylistSummary {
    let mut covers: Vec<String> = Vec::new();
    for cover in mirror.albums.iter().filter_map(|a| a.cover.clone()) {
        if covers.len() == 4 {
            break;
        }
        if !covers.contains(&cover) {
            covers.push(cover);
        }
    }
    SavedPlaylistSummary {
        id: mirror.id.clone(),
        title: mirror.title.clone(),
        provider: mirror.provider,
        songs: count(mirror.songs.len()),
        missing: count(mirror.songs.iter().filter(|s| !s.have).count()),
        covers,
        created_at: mirror.created_at,
    }
}

/// `GET /api/v1/playlists/saved`: your saved playlists, newest first.
#[utoipa::path(
    get,
    operation_id = "saved_playlists_list",
    path = "/api/v1/playlists/saved",
    tag = "hunts",
    responses(
        (status = 200, description = "OK", body = Vec<delune_core::api::SavedPlaylistSummary>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser) -> Json<Vec<SavedPlaylistSummary>> {
    Json(app.mirrors.saved_by(&user.username).iter().map(summary).collect())
}

/// A name from a client, trimmed; `None` when it's empty or far too long.
fn name(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= MAX_NAME).then(|| value.to_owned())
}

/// `POST /api/v1/playlists/saved`: keep a pasted playlist in your Playlists. The
/// same link again updates the one there is.
#[utoipa::path(
    post,
    operation_id = "saved_playlists_save",
    path = "/api/v1/playlists/saved",
    tag = "hunts",
    request_body = delune_core::api::SavePlaylistRequest,
    responses(
        (status = 201, description = "Saved", body = delune_core::api::SavedPlaylist),
        (status = 200, description = "Updated", body = delune_core::api::SavedPlaylist),
        (status = 400, description = "Not a playlist", body = delune_core::api::ApiError),
        (status = 404, description = "Couldn't be read", body = delune_core::api::ApiError),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 409, description = "Too many playlists", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn save(
    State(app): State<AppState>,
    user: CurrentUser,
    Json(request): Json<SavePlaylistRequest>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search, "search") {
        return denied;
    }
    if request.albums.len() > MAX_ALBUMS {
        return error(StatusCode::BAD_REQUEST, "too-many-albums", "That playlist has too many albums.");
    }
    let mut albums = Vec::new();
    for album in request.albums {
        let (Some(artist), Some(title)) = (name(&album.artist), name(&album.album)) else {
            return error(StatusCode::BAD_REQUEST, "bad-album", "An album needs a name and an artist.");
        };
        let songs = album.songs.into_iter().filter_map(|s| name(&s)).take(crate::mirrors::MAX_SONGS).collect();
        let kept = MirrorAlbum {
            artist,
            album: title,
            year: album.year,
            cover: crate::artwork::safe_cover(album.cover.as_deref()),
            deezer_id: album.deezer_id,
            track_count: album.track_count,
        };
        albums.push((kept, songs, album.in_library));
    }
    let (key, link) = match crate::playlists::read(&app, &request.url).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let Some((mirror, fresh)) = app.mirrors.keep(&user.username, &key, request.url.trim(), &link, albums) else {
        return error(StatusCode::CONFLICT, "too-many-playlists", "You have too many saved playlists.");
    };
    crate::mirrors::check(&app, &mirror.id);
    changed(&app, Topic::Playlists);
    let status = if fresh { StatusCode::CREATED } else { StatusCode::OK };
    (status, Json(view(&app, &mirror))).into_response()
}

/// `GET /api/v1/playlists/saved/{id}`: a saved playlist, and what of it is missing.
#[utoipa::path(
    get,
    operation_id = "saved_playlists_get",
    path = "/api/v1/playlists/saved/{id}",
    tag = "hunts",
    params(("id" = String, Path)),
    responses(
        (status = 200, description = "OK", body = delune_core::api::SavedPlaylist),
        (status = 404, description = "Not yours, or not saved", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn one(State(app): State<AppState>, user: CurrentUser, UrlPath(id): UrlPath<String>) -> Response {
    let mirror = match visible(&app, &user, &id) {
        Ok(mirror) => mirror,
        Err(response) => return *response,
    };
    let stale = mirror.checked_at.is_none_or(|at| now().saturating_sub(at) > LOOK_AGAIN.as_secs());
    if stale && mirror.owner == user.username {
        crate::mirrors::check(&app, &mirror.id);
    }
    Json(view(&app, &mirror)).into_response()
}

#[derive(Debug, Deserialize)]
pub struct RemoveParams {
    /// Delete the Navidrome playlist made from it too.
    #[serde(default)]
    navidrome: bool,
}

/// `DELETE /api/v1/playlists/saved/{id}`: take a saved playlist out of delune, and
/// out of Navidrome too with `?navidrome=true`.
#[utoipa::path(
    delete,
    operation_id = "saved_playlists_remove",
    path = "/api/v1/playlists/saved/{id}",
    tag = "hunts",
    params(("id" = String, Path), ("navidrome" = Option<bool>, Query, description = "Delete its Navidrome playlist too")),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Someone else's", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 502, description = "Navidrome said no", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn remove(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Query(params): Query<RemoveParams>,
) -> Response {
    let mirror = match own(&app, &user, &id) {
        Ok(mirror) => mirror,
        Err(response) => return *response,
    };
    if params.navidrome
        && let (Some(navidrome), Some(playlist)) = (&app.navidrome, &mirror.navidrome_id)
    {
        match navidrome.delete_playlist(playlist).await {
            Ok(()) => {}
            Err(error) if error.is_not_found() => {}
            Err(error) => {
                tracing::warn!(%error, "couldn't delete a playlist in Navidrome");
                return self::error(
                    StatusCode::BAD_GATEWAY,
                    "navidrome-failed",
                    "Navidrome didn't delete the playlist.",
                );
            }
        }
    }
    app.mirrors.forget(&id);
    changed(&app, Topic::Playlists);
    StatusCode::NO_CONTENT.into_response()
}

/// Which albums a Get asks for: the ones named (or all, when none are) that can be
/// got without a lossy copy or a trip to Bandcamp.
fn chosen(playlist: &SavedPlaylist, asked: &[u32]) -> Vec<usize> {
    playlist
        .albums
        .iter()
        .enumerate()
        .filter(|(i, _)| asked.is_empty() || asked.contains(&count(*i)))
        .filter(|(_, a)| a.state.is_some_and(MissingState::in_get_all))
        .map(|(i, _)| i)
        .collect()
}

/// `POST /api/v1/playlists/saved/{id}/get`: get missing albums: start a hunt for
/// those nobody's getting, fetch free FLAC that's on offer. Nothing else.
#[utoipa::path(
    post,
    operation_id = "saved_playlists_get_missing",
    path = "/api/v1/playlists/saved/{id}/get",
    tag = "hunts",
    params(("id" = String, Path)),
    request_body = delune_core::api::SavedPlaylistGet,
    responses(
        (status = 200, description = "Started; the playlist now", body = delune_core::api::SavedPlaylist),
        (status = 403, description = "Not allowed, someone else's, or over quota", body = delune_core::api::ApiError),
        (status = 404, description = "Not found", body = delune_core::api::ApiError),
        (status = 409, description = "Too many going", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn get_missing(
    State(app): State<AppState>,
    user: CurrentUser,
    UrlPath(id): UrlPath<String>,
    Json(request): Json<SavedPlaylistGet>,
) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search && p.download, "download") {
        return denied;
    }
    let mirror = match own(&app, &user, &id) {
        Ok(mirror) => mirror,
        Err(response) => return *response,
    };
    let before = view(&app, &mirror);
    let mut started = 0u32;
    let mut fresh = Vec::new();
    for index in chosen(&before, &request.albums) {
        let album = &before.albums[index];
        let outcome = if let (Some(MissingState::FreeFlac), Some(hunt)) = (album.state, &album.hunt_id) {
            crate::hunts::take_free(&app, &user, hunt).map(|_| ())
        } else {
            let kept = &mirror.albums[index];
            let request = HuntRequest {
                artist: kept.artist.clone(),
                album: kept.album.clone(),
                year: kept.year,
                cover: kept.cover.clone(),
                deezer_id: kept.deezer_id,
                tracks: Vec::new(),
                min_quality: MinQuality::Lossless,
                playlist: Some(mirror.title.clone()),
                again: false,
                via: delune_core::api::HuntVia::Soulseek,
                // Set in the background (see `aim_at_library`): this answers at once.
                target_album: None,
            };
            // Started now, looked up in the background (`crate::hunts::prep`).
            crate::hunts::prep::insert(&app, &user.username, &request).map(|(new, hunt)| {
                if new {
                    fresh.push((hunt.id, request));
                }
            })
        };
        match outcome {
            Ok(()) => started += 1,
            // The first refusal (over quota, too many going) is the answer when
            // nothing started; otherwise what started stands.
            Err(response) if started == 0 => return *response,
            Err(_) => break,
        }
    }
    aim_at_library(&app, &fresh);
    crate::hunts::prep::look_up(&app, &user.username, fresh, Some(mirror.id.clone()));
    tracing::info!(%id, started, by = %user.username, "getting a saved playlist's missing albums");
    crate::hunts::changed(&app);
    changed(&app, Topic::Playlists);
    let mirror = app.mirrors.by_id(&id).unwrap_or(mirror);
    Json(view(&app, &mirror)).into_response()
}

/// Songs missing from an album the library has go into that album: each new hunt
/// whose album the library has is aimed at it, in the background. It's only read
/// once a copy arrives, long after.
fn aim_at_library(app: &AppState, hunts: &[(String, HuntRequest)]) {
    let hunts: Vec<(String, delune_core::api::TargetAlbum)> = hunts
        .iter()
        .map(|(id, r)| (id.clone(), delune_core::api::TargetAlbum { artist: r.artist.clone(), album: r.album.clone() }))
        .collect();
    if hunts.is_empty() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        for (id, asked) in hunts {
            if let Some(target) = crate::library::in_library(&app, &asked).await {
                app.hunts.update(&id, |h| h.target_album = Some(target));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use delune_core::api::{FreeOffer, HuntOption, PlaylistAlbum, ResolvedLink, ResolvedTrack};
    use delune_core::{EntityKind, Provider};
    use std::sync::Arc;
    use tower::ServiceExt as _;

    fn hunt(status: HuntStatus) -> Hunt {
        serde_json::from_value(serde_json::json!({
            "id": "h1", "artist": "Burial", "album": "Untrue", "year": null, "cover": null, "tracks": [],
            "requested_by": "sam", "created_at": 1, "status": status, "min_quality": "lossless",
            "attempts": [], "options": [], "download_id": null, "playlist": null, "message": null,
            "last_searched": null,
        }))
        .unwrap()
    }

    fn option() -> HuntOption {
        let candidate = serde_json::from_value(serde_json::json!({
            "id": "c", "username": "u", "folder": "f", "title": "Untrue", "parent": null, "files": [],
            "audio_files": 10, "total_bytes": 1, "duration_secs": null, "quality": null,
            "quality_label": "MP3 320", "quality_rank": 0, "mixed_quality": false, "has_cover": false,
            "free_slot": true, "avg_speed": 0, "queue_length": 0
        }))
        .unwrap();
        HuntOption { candidate, matched: 10, expected: 10, problems: vec![] }
    }

    #[test]
    fn each_hunt_state_is_a_missing_state() {
        use MissingState as M;
        let state = |h: &Hunt, checking| missing_state(Some(h), None, checking).0;
        assert_eq!(missing_state(None, None, false).0, M::NotStarted);
        assert_eq!(state(&hunt(HuntStatus::Cancelled), false), M::NotStarted);
        assert_eq!(state(&hunt(HuntStatus::Searching), false), M::Looking);
        assert_eq!(state(&hunt(HuntStatus::Checking), false), M::Downloading);
        assert_eq!(state(&hunt(HuntStatus::Review), false), M::Review);
        assert_eq!(state(&hunt(HuntStatus::Done), true), M::Downloading, "on the way until the library is read");
        assert_eq!(state(&hunt(HuntStatus::Done), false), M::NotFound, "imported, but the song isn't on it");
        assert_eq!(state(&hunt(HuntStatus::Watching), false), M::NotFound);

        let mut lossy = hunt(HuntStatus::Watching);
        lossy.no_flac = true;
        lossy.options = vec![option()];
        assert_eq!(state(&lossy, false), M::NoFlac);
        let mut close = hunt(HuntStatus::NeedsPick);
        close.options = vec![option()];
        assert_eq!(state(&close, false), M::NoFullCopy);

        let offer = |source| Some(FreeOffer { source, url: "https://x".into(), found_at: 1 });
        let mut free = lossy.clone();
        free.free_offer = offer(FreeSource::InternetArchive);
        assert_eq!(state(&free, false), M::FreeFlac, "free FLAC beats a lossy copy");
        free.free_offer = offer(FreeSource::Bandcamp);
        assert_eq!(state(&free, false), M::Bandcamp);

        let mut job: DownloadJob = serde_json::from_value(serde_json::json!({
            "id": "j", "username": "u", "folder": "f", "title": "t", "parent": null, "created_at": 0,
            "status": "downloading", "files": [], "bytes": 25, "total_bytes": 100, "review": "waiting"
        }))
        .unwrap();
        assert_eq!(missing_state(Some(&hunt(HuntStatus::Downloading)), Some(&job), false), (M::Downloading, Some(25)));
        job.total_bytes = 0;
        assert_eq!(missing_state(Some(&hunt(HuntStatus::Downloading)), Some(&job), false).1, None);
    }

    fn album(name: &str, state: Option<MissingState>) -> SavedAlbum {
        SavedAlbum {
            artist: "A".into(),
            album: name.into(),
            year: None,
            cover: None,
            deezer_id: None,
            missing: u32::from(state.is_some()),
            state,
            hunt_id: None,
            progress: None,
            free_url: None,
        }
    }

    #[test]
    fn get_all_never_gets_a_lossy_copy_or_bandcamp() {
        use MissingState as M;
        let states = [
            None,
            Some(M::NotStarted),
            Some(M::FreeFlac),
            Some(M::Bandcamp),
            Some(M::Looking),
            Some(M::Downloading),
            Some(M::Review),
            Some(M::NoFlac),
            Some(M::NoFullCopy),
            Some(M::NotFound),
        ];
        let playlist = SavedPlaylist {
            id: "p".into(),
            owner: "sam".into(),
            title: "t".into(),
            provider: None,
            url: String::new(),
            created_at: 0,
            songs: vec![],
            albums: states.iter().enumerate().map(|(i, s)| album(&i.to_string(), *s)).collect(),
            missing: 0,
            navidrome_id: None,
            navidrome_link: None,
        };
        assert_eq!(chosen(&playlist, &[]), [1, 2], "not started, and free FLAC");
        assert_eq!(chosen(&playlist, &[3, 7, 8]), Vec::<usize>::new(), "asking by name doesn't change that");
        assert_eq!(chosen(&playlist, &[2, 99]), [2]);
    }

    fn link() -> ResolvedLink {
        let track = |title: &str| ResolvedTrack {
            title: title.into(),
            artist: Some("Burial".into()),
            album: None,
            duration_secs: Some(200),
        };
        ResolvedLink {
            provider: Provider::Spotify,
            kind: EntityKind::Playlist,
            title: "Night bus".into(),
            artist: None,
            album: None,
            year: None,
            tracks: vec![track("Archangel"), track("Near Dark"), track("Unknown")],
            query: String::new(),
            upc: None,
            isrc: None,
            musicbrainz: None,
        }
    }

    fn kept(name: &str, songs: &[&str], whole: bool) -> (MirrorAlbum, Vec<String>, bool) {
        let album = MirrorAlbum {
            artist: "Burial".into(),
            album: name.into(),
            year: None,
            cover: Some(format!("https://e-cdns-images.dzcdn.net/{name}.jpg")),
            deezer_id: None,
            track_count: None,
        };
        (album, songs.iter().map(|s| (*s).to_owned()).collect(), whole)
    }

    #[test]
    fn songs_land_on_their_albums_and_saving_again_keeps_what_was_known() {
        let mirrors = crate::mirrors::Mirrors::default();
        let (first, fresh) = mirrors
            .keep(
                "sam",
                "Spotify/Playlist/x",
                "https://x",
                &link(),
                vec![kept("Untrue", &["Archangel"], true), kept("Rival Dealer", &["Near Dark"], false)],
            )
            .unwrap();
        assert!(fresh && first.saved);
        let on: Vec<_> = first.songs.iter().map(|s| (s.on, s.have)).collect();
        assert_eq!(on, [(Some(0), true), (Some(1), false), (None, false)]);
        let summary = summary(&first);
        assert_eq!((summary.songs, summary.missing, summary.covers.len()), (3, 2, 2));

        let (again, fresh) = mirrors.keep("sam", "Spotify/Playlist/x", "https://x?si=1", &link(), vec![]).unwrap();
        assert!(!fresh);
        assert_eq!(again.id, first.id, "the same playlist");
        assert!(again.songs[0].have, "what the library had stays known");
        assert_eq!(mirrors.saved_by("sam").len(), 1);
        assert!(mirrors.saved_by("ann").is_empty());
    }

    #[tokio::test]
    async fn only_the_owner_sees_a_playlist_and_admins_only_read_it() {
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        let (admins, _) = accounts.signed_in("root", true);
        let app = AppState { accounts, ..AppState::default() };
        let (mirror, _) = app
            .mirrors
            .keep("sam", "Spotify/Playlist/x", "https://x", &link(), vec![kept("Untrue", &["Archangel"], false)])
            .unwrap();
        let mut listener = app.changes.subscribe();
        let router = crate::router(app.clone());
        let call = |method: &str, uri: String, token: Option<&str>, body: &str| {
            let mut request = Request::builder().method(method).uri(uri).header("content-type", "application/json");
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            let request = request.body(Body::from(body.to_owned())).unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap().status() }
        };
        let one = format!("/api/v1/playlists/saved/{}", mirror.id);
        let get = format!("{one}/get");

        assert_eq!(call("GET", "/api/v1/playlists/saved".into(), None, "").await, StatusCode::UNAUTHORIZED);
        assert_eq!(call("GET", one.clone(), None, "").await, StatusCode::UNAUTHORIZED);
        assert_eq!(call("GET", one.clone(), Some(&sams), "").await, StatusCode::OK);

        // Someone else can't tell it's there.
        assert_eq!(call("GET", one.clone(), Some(&anns), "").await, StatusCode::NOT_FOUND);
        assert_eq!(call("POST", get.clone(), Some(&anns), "{}").await, StatusCode::NOT_FOUND);
        assert_eq!(call("DELETE", one.clone(), Some(&anns), "").await, StatusCode::NOT_FOUND);
        let list = crate::router(app.clone())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/playlists/saved")
                    .header("authorization", format!("Bearer {anns}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(list.into_body(), 1 << 20).await.unwrap();
        assert_eq!(&body[..], b"[]", "nor see it listed");

        // An admin reads it, but doesn't change it.
        assert_eq!(call("GET", one.clone(), Some(&admins), "").await, StatusCode::OK);
        assert_eq!(call("POST", get.clone(), Some(&admins), "{}").await, StatusCode::FORBIDDEN);
        assert_eq!(call("DELETE", one.clone(), Some(&admins), "").await, StatusCode::FORBIDDEN);
        assert!(app.mirrors.by_id(&mirror.id).is_some());

        // Its owner removes it, and clients are told.
        assert_eq!(call("DELETE", one.clone(), Some(&sams), "").await, StatusCode::NO_CONTENT);
        assert_eq!(listener.try_recv().unwrap(), Topic::Playlists);
        assert_eq!(call("GET", one, Some(&sams), "").await, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn playlists_made_only_for_navidrome_join_their_owners_playlists() {
        let dir = std::env::temp_dir().join(format!("delune-legacy-mirrors-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Arc::new(crate::store::Database::open(&dir).unwrap());
        // As kept before saved playlists: no id, not saved, no albums.
        let song = |title: &str, artist: &str, album: Option<&str>| serde_json::json!({ "title": title, "artist": artist, "album": album });
        db.save(
            "playlist-mirrors",
            &serde_json::json!([{
                "owner": "sam",
                "key": "Spotify/Playlist/x",
                "url": "https://open.spotify.com/playlist/x",
                "title": "Night bus",
                "songs": [
                    song("Archangel", "Burial", Some("Untrue")),
                    song("Near Dark", "Burial, Kode9", Some("untrue")),
                    song("Loner", "Burial", None),
                ],
                "navidrome_id": "nd-1",
                "synced_at": 1_700_000_000u64,
            }]),
        );
        let mirrors = crate::mirrors::Mirrors::open(&db);
        let [mine] = &mirrors.saved_by("sam")[..] else { panic!("sam's playlist is in Playlists") };
        assert_eq!((mine.provider, mine.created_at), (Some(Provider::Spotify), 1_700_000_000));
        assert_eq!(mine.navidrome_id.as_deref(), Some("nd-1"), "the same Navidrome playlist");
        assert_eq!(mine.albums.len(), 1, "songs land on the album their service named");
        let on: Vec<_> = mine.songs.iter().map(|s| s.on).collect();
        assert_eq!(on, [Some(0), Some(0), None]);
        assert!(mirrors.saved_by("ann").is_empty());
        // Brought in once, for good.
        let again = crate::mirrors::Mirrors::open(&db);
        assert_eq!(again.saved_by("sam")[0].id, mine.id);

        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (anns, _) = accounts.signed_in("ann", false);
        let (admins, _) = accounts.signed_in("root", true);
        let app = AppState { accounts, mirrors: Arc::new(again), ..AppState::default() };
        let router = crate::router(app.clone());
        let call = |method: &str, uri: String, token: &str| {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(if method == "POST" { "{}" } else { "" }))
                .unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                (status, axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap())
            }
        };
        let one = format!("/api/v1/playlists/saved/{}", mine.id);
        let (status, list) = call("GET", "/api/v1/playlists/saved".into(), &sams).await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&list).contains("Night bus"), "listed for its owner");
        assert_eq!(call("GET", one.clone(), &sams).await.0, StatusCode::OK);

        assert_eq!(&call("GET", "/api/v1/playlists/saved".into(), &anns).await.1[..], b"[]");
        assert_eq!(call("GET", one.clone(), &anns).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call("DELETE", one.clone(), &anns).await.0, StatusCode::NOT_FOUND);

        assert_eq!(call("GET", one.clone(), &admins).await.0, StatusCode::OK);
        assert_eq!(call("POST", format!("{one}/get"), &admins).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call("DELETE", one.clone(), &admins).await.0, StatusCode::FORBIDDEN);
        assert!(app.mirrors.by_id(&mine.id).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn saving_needs_search_and_sane_albums() {
        use delune_core::api::Permissions;
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sams, _) = accounts.signed_in("sam", false);
        let (lees, _) = accounts.signed_in("lee", false);
        accounts.set_person_permissions("lee", Permissions { search: false, ..Permissions::MEMBER });
        let router = crate::router(AppState { accounts, ..AppState::default() });
        let call = |token: &str, body: String| {
            let request = Request::builder()
                .method("POST")
                .uri("/api/v1/playlists/saved")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body))
                .unwrap();
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap().status() }
        };
        let request = |albums: Vec<PlaylistAlbum>| {
            serde_json::to_string(&SavePlaylistRequest { url: "just words".into(), albums }).unwrap()
        };
        let album = |name: &str| PlaylistAlbum {
            artist: "Burial".into(),
            album: name.into(),
            year: None,
            cover: None,
            deezer_id: None,
            track_count: None,
            songs: vec![],
            in_library: false,
            owned_tracks: 0,
        };
        assert_eq!(call(&lees, request(vec![])).await, StatusCode::FORBIDDEN);
        assert_eq!(call(&sams, request(vec![album("")])).await, StatusCode::BAD_REQUEST, "an album needs a name");
        assert_eq!(call(&sams, request(vec![album(&"x".repeat(MAX_NAME + 1))])).await, StatusCode::BAD_REQUEST);
        assert_eq!(call(&sams, request(vec![album("Untrue")])).await, StatusCode::BAD_REQUEST, "links only");
    }
}
