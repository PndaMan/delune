//! The API described as OpenAPI 3.1, served at `/api/v1/openapi.json`.
//!
//! Every route carries a `#[utoipa::path]` saying what it takes and returns, and a
//! test checks that no route registered in the router is missing from here.

use axum::Json;
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "delune",
        description = "Find music on Soulseek, review it, and add it to your Navidrome library. Most routes need a session: sign in with `POST /api/v1/session` and send the `delune_session` cookie, or `Authorization: Bearer <token>` (ask for a token with `\"token\": true`).",
        license(name = "AGPL-3.0-only", identifier = "AGPL-3.0-only")
    ),
    servers((url = "/", description = "This delune")),
    modifiers(&Security),
    security(("session" = []), ("bearer" = [])),
    paths(
        crate::health,
        crate::classify_input,
        crate::sources,
        crate::soulseek_status,
        crate::accounts::session,
        crate::accounts::sign_in,
        crate::accounts::sign_out,
        crate::accounts::set_appearance,
        crate::accounts::set_preferences,
        crate::accounts::set_avatar,
        crate::accounts::remove_avatar,
        crate::accounts::avatar,
        crate::accounts::devices,
        crate::accounts::create_pair_code,
        crate::accounts::pair,
        crate::accounts::revoke_device,
        crate::accounts::revoke_other_devices,
        crate::accounts::people,
        crate::accounts::set_permissions,
        crate::accounts::set_approval,
        crate::accounts::revoke_person,
        crate::accounts::set_role,
        crate::accounts::set_quota,
        crate::accounts::member_defaults,
        crate::accounts::set_member_defaults,
        crate::accounts::invite,
        crate::accounts::set_navidrome_admin,
        crate::accounts::reset_password,
        crate::accounts::set_person_preferences,
        crate::server_settings::get,
        crate::server_settings::update,
        crate::accounts::remove_person,
        crate::users::user,
        crate::users::picture,
        crate::users::share_tree,
        crate::users::folder,
        crate::bandcamp::release,
        crate::bandcamp::account,
        crate::bandcamp::link,
        crate::bandcamp::unlink,
        crate::bandcamp::purchases,
        crate::bandcamp::sync,
        crate::bandcamp::download,
        crate::soundcloud::artist,
        crate::soundcloud::track_detail,
        crate::soundcloud::follows,
        crate::soundcloud::follow,
        crate::soundcloud::unfollow,
        crate::favourites::list,
        crate::favourites::add,
        crate::favourites::remove,
        crate::sharing::stats,
        crate::sharing::uploads,
        crate::sharing::history,
        crate::diagnostics::diagnostics,
        crate::reports::list,
        crate::reports::send,
        crate::reports::one,
        crate::services::services,
        crate::services::test,
        crate::alerts::settings,
        crate::uploads::create,
        crate::uploads::start,
        crate::uploads::piece,
        crate::uploads::abandon,
        crate::uploads::finish,
        crate::library_health::check,
        crate::library_health::recheck,
        crate::library_health::fix,
        crate::library_health::fix_all,
        crate::library_health::tidy,
        crate::library_checks::glance,
        crate::library_checks::run,
        crate::library_checks::fix_all,
        crate::library_jobs::list,
        crate::library_jobs::read,
        crate::library_health::ignore,
        crate::library_health::unignore,
        crate::library_health::restore,
        crate::tag_fixer::check,
        crate::tag_fixer::fix,
        crate::tag_fixer::recheck,
        crate::split_albums::check,
        crate::split_albums::recheck,
        crate::split_albums::fix,
        crate::split_albums::fix_all,
        crate::storage::storage,
        crate::unplayed::list,
        crate::unplayed::remove,
        crate::unplayed::undo,
        crate::listenbrainz::account,
        crate::listenbrainz::link,
        crate::listenbrainz::unlink,
        crate::lastfm::account,
        crate::lastfm::connect,
        crate::lastfm::finish,
        crate::lastfm::unlink,
        crate::alerts::update,
        crate::alerts::add_device,
        crate::alerts::remove_device,
        crate::alerts::test,
        crate::apns::status,
        crate::apns::register,
        crate::apns::unregister,
        crate::digest::settings,
        crate::digest::update,
        crate::speed::speeds,
        crate::stats::stats,
        crate::stats::recent,
        crate::stats::cover,
        crate::sharing::clear_uploads,
        crate::sharing::cancel_upload,
        crate::sharing::status,
        crate::sharing::update,
        crate::sharing::rescan,
        crate::sharing::set_port,
        crate::wishlist::list,
        crate::wishlist::add,
        crate::wishlist::add_many,
        crate::wishlist::update,
        crate::wishlist::remove,
        crate::hunts::list,
        crate::hunts::create,
        crate::hunts::create_many,
        crate::hunts::pick,
        crate::hunts::retry,
        crate::hunts::external,
        crate::hunts::get_free,
        crate::hunts::decline_free,
        crate::hunts::remove,
        crate::playlists::albums,
        crate::mirrors::create,
        crate::saved::list,
        crate::saved::save,
        crate::saved::one,
        crate::saved::remove,
        crate::saved::get_missing,
        crate::review::accept_faults,
        crate::review::join,
        crate::review::put_after_album,
        crate::automation::settings,
        crate::automation::update,
        crate::automation::follows,
        crate::automation::follow,
        crate::automation::unfollow,
        crate::automation::album_follows,
        crate::automation::radar,
        crate::automation::follow_album,
        crate::automation::unfollow_album,
        crate::finishing::get_options,
        crate::finishing::set_options,
        crate::self_heal::get_options,
        crate::self_heal::set_options,
        crate::chat::overview,
        crate::chat::events,
        crate::chat::conversation,
        crate::chat::send,
        crate::chat::forget,
        crate::chat::refresh_rooms,
        crate::chat::room,
        crate::chat::join,
        crate::chat::leave,
        crate::chat::say,
        crate::search::stream,
        crate::downloads::list,
        crate::downloads::create,
        crate::downloads::remove,
        crate::downloads::clear,
        crate::downloads::pause_all,
        crate::downloads::stop,
        crate::downloads::resume_one,
        crate::downloads::another_source,
        crate::downloads::prioritise,
        crate::review::report,
        crate::review::import,
        crate::review::play,
        crate::review::spectrogram,
        crate::library::album,
        crate::gaps::songs,
        crate::gaps::get_missing,
        crate::events::stream,
        crate::music::search,
        crate::music::artist,
        crate::music::album,
        crate::music::lyrics,
        crate::artwork::lookup,
        crate::artwork::image,
        crate::requests::list,
        crate::requests::create,
        crate::requests::remove,
        crate::requests::decide,
        crate::notifications::list,
        crate::notifications::read,
        crate::notifications::clear,
        crate::notifications::remove,
        crate::external::settings,
        crate::external::update,
        crate::external::fetch,
        crate::external::test,
        crate::external::callback,
        crate::integrations::list,
        crate::integrations::update,
        crate::integrations::disconnect,
        crate::integrations::check_route,
        crate::integrations::login,
        crate::integrations::login_poll,
        crate::integrations::order,
        crate::hunts::integration,
        crate::setup::status,
        crate::setup::check,
        crate::setup::update,
        crate::naming::get,
        crate::naming::update,
        crate::naming::detect,
        crate::naming::tokens,
        crate::naming::preview,
        crate::explore::explore,
        crate::explore::refresh,
        crate::explore::pick,
        crate::explore::dismiss,
        crate::explore::undismiss,
        crate::explore::get,
        crate::explore::set_seed,
        crate::explore::shelves::shelf,
        crate::watch::concerts::list,
        crate::watch::concerts::set_city,
        crate::watch::upgrades::list,
        crate::watch::upgrades::upgrade,
        crate::watch::upgrades::upgrade_all,
        crate::diary::list,
        crate::diary::add,
        crate::diary::note,
        crate::diary::remove,
        crate::diary::album,
        crate::diary::album_by_name,
        crate::diary::rate_album,
        crate::diary::rate_song,
    ),
    tags(
        (name = "session", description = "Signing in, your devices and how delune looks for you"),
        (name = "people", description = "Everyone who signs in, and what they may do"),
        (name = "search", description = "Searching Soulseek, and understanding pasted links"),
        (name = "downloads", description = "Download jobs"),
        (name = "review", description = "Checking downloads and importing them"),
        (name = "requests", description = "Asking for albums, and approving requests"),
        (name = "notifications", description = "What people should know about"),
        (name = "wishlist", description = "Searches repeated until something good turns up"),
        (name = "hunts", description = "The best complete copy of an album, tried from one person after another"),
        (name = "explore", description = "New albums picked for you from what you play"),
        (name = "diary", description = "Your album diary, and your album and song ratings in Navidrome"),
        (name = "automation", description = "Followed artists and quality upgrades"),
        (name = "library", description = "What's in Navidrome, and artwork"),
        (name = "soulseek", description = "The Soulseek connection and its users"),
        (name = "chat", description = "Private messages and rooms"),
        (name = "bandcamp", description = "Albums on Bandcamp, and your purchases there"),
        (name = "soundcloud", description = "Artists on SoundCloud, and following them"),
        (name = "sharing", description = "Sharing the library"),
        (name = "uploads", description = "Other people downloading from delune"),
        (name = "settings", description = "Connections, naming and import settings"),
        (name = "system", description = "Health and sources"),
    )
)]
#[derive(Debug)]
pub struct ApiDoc;

/// Sessions travel in a cookie (the web UI) or a bearer header (the TUI, scripts).
struct Security;

impl utoipa::Modify for Security {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
        let components = openapi.components.get_or_insert_with(Default::default);
        components
            .add_security_scheme("session", SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("delune_session"))));
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
        );
    }
}

/// `GET /api/v1/openapi.json`
pub async fn document() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `.route("/api/v1/…", method(…))` in the router is described.
    #[test]
    fn every_route_is_described() {
        let doc = ApiDoc::openapi();
        let router = include_str!("lib.rs");
        let mut missing = Vec::new();
        for line in router.lines().map(str::trim).filter(|l| l.starts_with(".route(\"/api/v1/")) {
            let path = line.split('"').nth(1).unwrap_or_default();
            if path == "/api/v1/openapi.json" {
                continue;
            }
            let described = doc.paths.paths.get(path);
            for method in ["get", "post", "put", "patch", "delete"] {
                let registered = line.contains(&format!("{method}("));
                if !registered {
                    continue;
                }
                let has = described.is_some_and(|item| match method {
                    "get" => item.get.is_some(),
                    "post" => item.post.is_some(),
                    "put" => item.put.is_some(),
                    "patch" => item.patch.is_some(),
                    _ => item.delete.is_some(),
                });
                if !has {
                    missing.push(format!("{method} {path}"));
                }
            }
        }
        assert!(missing.is_empty(), "routes without an OpenAPI description: {missing:?}");
        assert!(doc.paths.paths.len() > 50);
    }
}
