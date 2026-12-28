//! # delune-server
//!
//! The HTTP API every client talks to. The web UI is served from the same origin,
//! and the TUI connects over the same routes, so there is exactly one way to drive
//! delune.
//!
//! Routes are versioned under `/api/v1`. Long-running work (searches, downloads,
//! scans) streams progress over Server-Sent Events rather than being polled.

pub mod accounts;
pub mod alerts;
pub mod apns;
pub mod artwork;
mod audit;
pub mod automation;
pub mod background;
pub mod bandcamp;
mod build;
pub mod chat;
#[cfg(test)]
mod delete_rules;
pub mod diagnostics;
pub mod diary;
pub mod digest;
pub mod downloads;
pub mod events;
pub mod explore;
pub mod external;
pub mod favourites;
pub mod finishing;
#[cfg(test)]
mod follow_tests;
pub mod free_flac;
pub mod gaps;
#[cfg(test)]
mod gaps_tests;
pub mod hunts;
pub mod integrations;
#[cfg(test)]
mod integrations_tests;
pub mod lastfm;
pub mod library;
pub mod library_checks;
#[cfg(test)]
mod library_fixes_sweep_tests;
pub mod library_health;
#[cfg(test)]
mod library_health_tests;
pub mod library_jobs;
pub mod listenbrainz;
pub mod mirrors;
pub mod music;
pub mod naming;
pub mod nat;
pub mod navidrome_keys;
pub mod notifications;
pub mod openapi;
pub mod passwords;
#[cfg(test)]
mod people_rules;
pub mod playlists;
pub mod quotas;
pub mod redact;
pub mod relay;
pub mod reports;
#[cfg(test)]
mod reports_tests;
pub mod requests;
pub mod review;
pub mod saved;
pub mod search;
pub mod self_heal;
#[cfg(test)]
mod self_heal_tests;
pub mod server_log;
pub mod server_settings;
pub mod services;
#[cfg(test)]
mod settings_rules;
pub mod setup;
pub mod sharing;
pub mod soundcloud;
pub mod speed;
pub mod split_albums;
pub mod spotify_links;
pub mod stats;
pub mod storage;
pub mod store;
pub mod tag_fixer;
pub mod unplayed;
#[cfg(test)]
mod unplayed_tests;
pub mod uploads;
pub mod users;
pub mod watch;
pub mod watchdog;
mod web;
pub mod webpush;
pub mod wishlist;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Query, State},
    middleware,
    routing::{delete, get, patch, post, put},
};
use delune_core::{
    Provider, ProviderRole,
    api::{Health, HealthStatus, SoulseekState, SoulseekStatus},
};
use delune_resolve::{EntityKind, Parsed, classify};
use delune_soulseek::{SessionState, StopReason};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;

/// Everything needed to start the server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Soulseek account. Without one, search is unavailable but the server still runs.
    pub soulseek: Option<delune_soulseek::Config>,
    /// Where delune keeps its own files: staged downloads and, later, its database.
    pub data_dir: PathBuf,
    pub library: review::LibrarySettings,
    /// Navidrome to rescan after imports.
    pub navidrome: Option<(String, delune_navidrome::Credentials)>,
    /// Connections set by flags or environment variables rather than the config file.
    pub locked: setup::Locked,
    /// Where people reach delune from anywhere, like `https://delune.tail1234.ts.net`:
    /// the address phones pair with.
    pub public_url: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            soulseek: None,
            data_dir: PathBuf::from("delune-data"),
            library: review::LibrarySettings::default(),
            navidrome: None,
            locked: setup::Locked::default(),
            public_url: None,
        }
    }
}

/// Shared state handed to every request handler.
#[derive(Debug, Clone)]
pub struct AppState {
    pub soulseek: Option<delune_soulseek::Client>,
    pub soulseek_username: Option<String>,
    pub search_timeout: Duration,
    pub artwork: Arc<artwork::ArtworkService>,
    pub downloads: Arc<downloads::Downloads>,
    pub data_dir: PathBuf,
    pub library: Arc<review::LibrarySettings>,
    pub navidrome: Option<delune_navidrome::Client>,
    pub library_cache: Arc<library::LibraryCache>,
    pub resolver: Arc<delune_resolve::Resolver>,
    pub accounts: Arc<accounts::Accounts>,
    pub browse: Arc<users::BrowseCache>,
    /// Soulseek users people starred, whose shares are kept.
    pub favourites: Arc<favourites::Favourites>,
    /// Bandcamp: albums to buy, and each person's linked account.
    pub bandcamp: Arc<bandcamp::Bandcamp>,
    /// SoundCloud artists, and the ones people follow.
    pub soundcloud: Arc<soundcloud::SoundCloud>,
    pub chat: Arc<chat::Chat>,
    pub sharing: Arc<sharing::Sharing>,
    pub wishlist: Arc<wishlist::Wishlist>,
    /// Albums delune is getting the best complete copy of.
    pub hunts: Arc<hunts::Hunts>,
    /// Library albums whose missing songs were asked for.
    pub gaps: Arc<gaps::Gaps>,
    /// Pasted playlists made into Navidrome playlists.
    pub mirrors: Arc<mirrors::Mirrors>,
    pub totals: Arc<sharing::Totals>,
    pub automation: Arc<automation::Automation>,
    pub finishing: Arc<finishing::Finishing>,
    /// The naming template and options imports use now.
    pub naming: Arc<naming::Naming>,
    /// Navidrome's address and account, for showing in settings.
    pub navidrome_account: Option<(String, String)>,
    pub soulseek_port: Option<u16>,
    pub locked: setup::Locked,
    pub notifications: Arc<notifications::Notifier>,
    /// Where notifications go besides delune: push, ntfy, Discord.
    pub alerts: Arc<alerts::Alerts>,
    /// Who wants the quieter notifications once a week instead.
    pub digests: Arc<digest::Digests>,
    /// How fast each download is going.
    pub speeds: Arc<speed::Speeds>,
    pub requests: Arc<requests::Requests>,
    /// Where everything above is saved.
    pub db: Arc<store::Database>,
    /// A program people who manage delune may point it at for other sources.
    pub external: Arc<external::External>,
    /// Deezer, Qobuz, Tidal and YouTube Music through the downloader program, with sealed logins.
    pub integrations: Arc<integrations::Integrations>,
    /// For looking things up about artists, albums and songs.
    pub music_http: reqwest::Client,
    /// What changed, for clients watching `/api/v1/events`.
    pub changes: Arc<events::Changes>,
    pub nat: Arc<nat::Nat>,
    /// Nudged when the port-mapping setting changes.
    pub nat_wake: Arc<tokio::sync::watch::Sender<u64>>,
    /// Uploads arriving in pieces.
    pub upload_sessions: Arc<uploads::Sessions>,
    /// The last library check, which fixes act on.
    pub library_health: Arc<library_health::LastScan>,
    /// Where people reach delune from anywhere, from `DELUNE_PUBLIC_URL`. It wins over
    /// the saved setting; use [`server_settings::public_url`] for the one in effect.
    pub public_url: Option<String>,
    /// The file saying which commit this server was deployed from, read when asked.
    pub commit_file: Option<PathBuf>,
    /// Each person's album suggestions.
    pub explore: Arc<explore::Explore>,
    /// Addresses and the trash, changed from the apps.
    pub server_settings: Arc<server_settings::Settings>,
    /// Navidrome API keys delune made people, for reading their plays.
    pub navidrome_keys: Arc<navidrome_keys::NavidromeKeys>,
    /// Free, legal lossless copies outside Soulseek, for hunts.
    pub free: Arc<free_flac::FreeSources>,
    /// New releases, concerts and quality upgrades being watched for.
    pub watch: Arc<watch::Watch>,
    /// Each person's album diary, and the file rating sync.
    pub diaries: Arc<diary::Diaries>,
    /// Each person's Last.fm link, and scrobbling to it.
    pub lastfm: Arc<lastfm::Lastfm>,
    /// What the last check of each outside service found.
    pub service_status: Arc<services::ServiceStatuses>,
    /// Split albums, blank tags and failed downloads that fix themselves.
    pub self_heal: Arc<self_heal::SelfHeal>,
    /// Who sent problem reports lately.
    pub reports: Arc<reports::Reports>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            soulseek: None,
            soulseek_username: None,
            search_timeout: Duration::from_secs(20),
            artwork: artwork::service(),
            downloads: Arc::default(),
            data_dir: PathBuf::from("delune-data"),
            library: Arc::default(),
            navidrome: None,
            library_cache: Arc::default(),
            resolver: Arc::default(),
            accounts: Arc::new(accounts::Accounts::in_memory(None)),
            browse: Arc::default(),
            favourites: Arc::default(),
            bandcamp: Arc::default(),
            soundcloud: Arc::default(),
            chat: Arc::default(),
            sharing: Arc::default(),
            wishlist: Arc::default(),
            hunts: Arc::default(),
            gaps: Arc::default(),
            mirrors: Arc::default(),
            totals: Arc::default(),
            automation: Arc::default(),
            finishing: Arc::default(),
            naming: Arc::default(),
            navidrome_account: None,
            soulseek_port: None,
            locked: setup::Locked::default(),
            notifications: Arc::default(),
            alerts: Arc::default(),
            digests: Arc::default(),
            speeds: Arc::default(),
            requests: Arc::default(),
            db: Arc::default(),
            external: Arc::default(),
            integrations: Arc::default(),
            changes: Arc::default(),
            music_http: music::http_client(),
            nat: Arc::default(),
            nat_wake: Arc::new(tokio::sync::watch::channel(0).0),
            upload_sessions: Arc::default(),
            library_health: Arc::default(),
            public_url: None,
            commit_file: None,
            explore: Arc::default(),
            server_settings: Arc::default(),
            navidrome_keys: Arc::default(),
            free: Arc::default(),
            watch: Arc::default(),
            diaries: Arc::default(),
            lastfm: Arc::default(),
            service_status: Arc::default(),
            self_heal: Arc::default(),
            reports: Arc::default(),
        }
    }
}

impl AppState {
    /// Start background services described by `config`. Needs a Tokio runtime.
    ///
    /// # Errors
    ///
    /// When delune's database can't be opened.
    #[allow(clippy::too_many_lines, reason = "opens each part of the server in turn")]
    pub fn start(config: ServerConfig) -> std::io::Result<Self> {
        diagnostics::mark_start();
        let db = Arc::new(store::Database::open(&config.data_dir).map_err(|e| {
            std::io::Error::other(format!("couldn't open the database in {}: {e}", config.data_dir.display()))
        })?);
        let navidrome_url = config.navidrome.as_ref().map(|(url, _)| url.clone());
        let navidrome_account = config.navidrome.as_ref().map(|(url, c)| (url.clone(), c.username.clone()));
        let accounts = Arc::new(accounts::Accounts::open(&db, &config.data_dir, navidrome_url));
        let chat = Arc::new(chat::Chat::open(&db));
        let sharing = Arc::new(sharing::Sharing::open(&db, &config.data_dir));
        let wishlist = Arc::new(wishlist::Wishlist::open(&db));
        let hunts = Arc::new(hunts::Hunts::open(&db));
        let gaps = Arc::new(gaps::Gaps::open(&db));
        let totals = Arc::new(sharing::Totals::open(&db));
        let automation = Arc::new(automation::Automation::open(&db));
        let finishing = Arc::new(finishing::Finishing::open(&db));
        let naming = Arc::new(naming::Naming::open(&db, &config.library));
        let notifications = Arc::new(notifications::Notifier::open(&db));
        let alerts = Arc::new(alerts::Alerts::open(&db));
        let digests = Arc::new(digest::Digests::open(&db));
        let requests = Arc::new(requests::Requests::open(&db));
        let external = Arc::new(external::External::open(&db, &config.data_dir));
        let integrations = Arc::new(integrations::Integrations::open(&db, &config.data_dir));
        let favourites = Arc::new(favourites::Favourites::open(&db));
        let bandcamp = Arc::new(bandcamp::Bandcamp::open(&db));
        let soundcloud = Arc::new(soundcloud::SoundCloud::open(&db));
        let navidrome_keys = Arc::new(navidrome_keys::NavidromeKeys::open(&db, &config.data_dir));
        let lastfm = Arc::new(lastfm::Lastfm::open(&db, &config.data_dir));
        let plays = config.navidrome.as_ref().map(|(url, credentials)| {
            let account = delune_navidrome::Client::new(url, credentials.clone())
                .ok()
                .map(|client| explore::NavidromeAccount { client, username: credentials.username.clone() });
            let source: Arc<dyn explore::PlaySource> =
                Arc::new(explore::NavidromePlays { url: url.clone(), keys: navidrome_keys.clone(), account });
            source
        });
        let explore = Arc::new(explore::Explore::open(&db, plays));
        let navidrome =
            config.navidrome.and_then(|(url, credentials)| match delune_navidrome::Client::new(&url, credentials) {
                Ok(client) => Some(client),
                Err(error) => {
                    tracing::warn!(%error, "ignoring Navidrome settings");
                    None
                }
            });
        // Upload sessions live in memory; pieces an earlier run was sent are unusable.
        uploads::clear_sessions(&config.data_dir);
        let downloads = Arc::new(downloads::Downloads::open(&db));
        downloads.set_slots(sharing.settings().downloads_at_once);
        let mut state = Self {
            downloads: downloads.clone(),
            data_dir: config.data_dir,
            library: Arc::new(config.library),
            navidrome,
            accounts,
            chat,
            sharing,
            wishlist,
            hunts,
            gaps,
            mirrors: Arc::new(mirrors::Mirrors::open(&db)),
            totals,
            automation,
            finishing,
            naming,
            navidrome_account,
            locked: config.locked,
            public_url: config.public_url,
            commit_file: build::commit_file(),
            notifications,
            alerts,
            digests,
            speeds: Arc::default(),
            requests,
            external,
            integrations,
            favourites,
            bandcamp,
            soundcloud,
            explore,
            server_settings: Arc::new(server_settings::Settings::open(&db)),
            navidrome_keys,
            free: Arc::default(),
            watch: Arc::new(watch::Watch::open(&db)),
            diaries: Arc::new(diary::Diaries::open(&db)),
            lastfm,
            db,
            ..Self::default()
        };
        purge_trash(&state);
        if let Some(slsk) = config.soulseek {
            state.soulseek_username = Some(slsk.username.clone());
            state.soulseek_port = slsk.listen_port;
            state.search_timeout = slsk.search_timeout;
            state.soulseek = Some(delune_soulseek::Client::start(slsk));
        }
        {
            // Saving is also the moment clients hear that something about a download
            // moved (progress, a review finishing), whatever changed it.
            let app = state.clone();
            tokio::spawn(async move {
                let mut every = tokio::time::interval(Duration::from_secs(2));
                loop {
                    every.tick().await;
                    if downloads.save_if_changed() {
                        events::changed(&app, events::Topic::Progress);
                    }
                }
            });
        }
        events::start(&state);
        alerts::start(&state);
        notifications::start(&state);
        self_heal::start(&state);
        digest::start(&state);
        speed::start(&state);
        accounts::start(&state);
        downloads::resume(&state);
        chat::start(&state);
        sharing::start(&state);
        nat::start(&state);
        wishlist::start(&state);
        wishlist::name_old_items(&state);
        hunts::start(&state);
        sharing::Totals::start(&state);
        automation::start(&state);
        favourites::start(&state);
        bandcamp::start(&state);
        soundcloud::start(&state);
        watchdog::start(&state);
        explore::start(&state);
        navidrome_keys::start(&state);
        watch::start(&state);
        diary::start(&state);
        lastfm::start(&state);
        services::start(&state);
        Ok(state)
    }
}

/// Build the application router. Separate from [`serve`] so tests can call routes
/// in-process without opening a socket.
#[allow(clippy::too_many_lines, reason = "the route table, one line per route")]
pub fn router(state: AppState) -> Router {
    // Everything except health, signing in and the web UI itself needs a session.
    let signed_in = Router::new()
        .route("/api/v1/users", get(accounts::people).post(accounts::invite))
        .route("/api/v1/users/defaults", get(accounts::member_defaults).put(accounts::set_member_defaults))
        .route("/api/v1/users/{username}", delete(accounts::remove_person))
        .route("/api/v1/users/{username}/role", put(accounts::set_role))
        .route("/api/v1/users/{username}/quota", put(accounts::set_quota))
        .route("/api/v1/users/{username}/navidrome-admin", put(accounts::set_navidrome_admin))
        .route("/api/v1/users/{username}/password", post(accounts::reset_password))
        .route("/api/v1/users/{username}/preferences", put(accounts::set_person_preferences))
        .route("/api/v1/settings/server", get(server_settings::get).put(server_settings::update))
        .route("/api/v1/session/appearance", put(accounts::set_appearance))
        .route("/api/v1/session/preferences", put(accounts::set_preferences))
        .route(
            "/api/v1/session/listenbrainz",
            get(listenbrainz::account).put(listenbrainz::link).delete(listenbrainz::unlink),
        )
        .route("/api/v1/session/lastfm", get(lastfm::account).delete(lastfm::unlink))
        .route("/api/v1/session/lastfm/connect", post(lastfm::connect))
        .route("/api/v1/session/lastfm/finish", post(lastfm::finish))
        .route("/api/v1/session/avatar", put(accounts::set_avatar).delete(accounts::remove_avatar))
        .route("/api/v1/avatars/{username}", get(accounts::avatar))
        .route("/api/v1/users/approval", put(accounts::set_approval))
        .route("/api/v1/users/{username}/permissions", put(accounts::set_permissions))
        .route("/api/v1/users/{username}/sessions", delete(accounts::revoke_person))
        .route("/api/v1/session/devices", get(accounts::devices))
        .route("/api/v1/session/pair-codes", post(accounts::create_pair_code))
        .route("/api/v1/session/devices/sign-out-others", post(accounts::revoke_other_devices))
        .route("/api/v1/session/devices/{id}", delete(accounts::revoke_device))
        .route("/api/v1/classify", get(classify_input))
        .route("/api/v1/sources", get(sources))
        .route("/api/v1/soulseek", get(soulseek_status))
        .route("/api/v1/soulseek/users/{username}", get(users::user))
        .route("/api/v1/soulseek/users/{username}/picture", get(users::picture))
        .route("/api/v1/soulseek/users/{username}/shares", get(users::share_tree))
        .route("/api/v1/soulseek/users/{username}/folder", get(users::folder))
        .route("/api/v1/bandcamp/release", get(bandcamp::release))
        .route("/api/v1/bandcamp/account", get(bandcamp::account).put(bandcamp::link).delete(bandcamp::unlink))
        .route("/api/v1/bandcamp/purchases", get(bandcamp::purchases))
        .route("/api/v1/bandcamp/purchases/sync", post(bandcamp::sync))
        .route("/api/v1/bandcamp/purchases/{id}/download", post(bandcamp::download))
        .route("/api/v1/soundcloud/artist", get(soundcloud::artist))
        .route("/api/v1/soundcloud/track", get(soundcloud::track_detail))
        .route("/api/v1/soundcloud/follows", get(soundcloud::follows))
        .route("/api/v1/soundcloud/follows/{artist}", put(soundcloud::follow).delete(soundcloud::unfollow))
        .route("/api/v1/soulseek/favourites", get(favourites::list))
        .route("/api/v1/soulseek/favourites/{username}", put(favourites::add).delete(favourites::remove))
        .route("/api/v1/soulseek/stats", get(sharing::stats))
        .route("/api/v1/soulseek/uploads", get(sharing::uploads))
        .route("/api/v1/soulseek/uploads/clear", post(sharing::clear_uploads))
        .route("/api/v1/soulseek/uploads/history", get(sharing::history))
        .route("/api/v1/soulseek/uploads/{id}", delete(sharing::cancel_upload))
        .route("/api/v1/sharing", get(sharing::status).put(sharing::update))
        .route("/api/v1/wishlist", get(wishlist::list).post(wishlist::add))
        .route("/api/v1/wishlist/batch", post(wishlist::add_many))
        .route("/api/v1/hunts", get(hunts::list).post(hunts::create))
        .route("/api/v1/hunts/batch", post(hunts::create_many))
        .route("/api/v1/hunts/{id}", delete(hunts::remove))
        .route("/api/v1/hunts/{id}/pick", post(hunts::pick))
        .route("/api/v1/hunts/{id}/retry", post(hunts::retry))
        .route("/api/v1/hunts/{id}/external", post(hunts::external))
        .route("/api/v1/hunts/{id}/integrations/{provider}", post(hunts::integration))
        .route("/api/v1/hunts/{id}/free", post(hunts::get_free).delete(hunts::decline_free))
        .route("/api/v1/explore", get(explore::explore))
        .route("/api/v1/explore/refresh", post(explore::refresh))
        .route("/api/v1/explore/picks/{id}", get(explore::pick))
        .route("/api/v1/explore/picks/{id}/dismiss", post(explore::dismiss))
        .route("/api/v1/explore/picks/{id}/undismiss", post(explore::undismiss))
        .route("/api/v1/explore/picks/{id}/get", post(explore::get))
        .route("/api/v1/explore/seeds/{key}", put(explore::set_seed))
        .route("/api/v1/explore/shelf/{id}", get(explore::shelves::shelf))
        .route("/api/v1/concerts", get(watch::concerts::list))
        .route("/api/v1/concerts/city", put(watch::concerts::set_city))
        .route("/api/v1/library/upgrades", get(watch::upgrades::list))
        .route("/api/v1/library/upgrades/all", post(watch::upgrades::upgrade_all))
        .route("/api/v1/library/upgrades/{id}", post(watch::upgrades::upgrade))
        .route("/api/v1/diary", get(diary::list).post(diary::add))
        .route("/api/v1/diary/{id}", patch(diary::note).delete(diary::remove))
        .route("/api/v1/diary/album", get(diary::album_by_name))
        .route("/api/v1/diary/albums/{id}", get(diary::album))
        .route("/api/v1/diary/albums/{id}/rating", put(diary::rate_album))
        .route("/api/v1/diary/songs/{id}/rating", put(diary::rate_song))
        .route("/api/v1/playlists/albums", get(playlists::albums))
        .route("/api/v1/playlists/navidrome", post(mirrors::create))
        .route("/api/v1/playlists/saved", get(saved::list).post(saved::save))
        .route("/api/v1/playlists/saved/{id}", get(saved::one).delete(saved::remove))
        .route("/api/v1/playlists/saved/{id}/get", post(saved::get_missing))
        .route("/api/v1/automation", get(automation::settings).put(automation::update))
        .route("/api/v1/import-options", get(finishing::get_options).put(finishing::set_options))
        .route("/api/v1/follows", get(automation::follows).post(automation::follow))
        .route("/api/v1/radar", get(automation::radar))
        .route("/api/v1/follows/albums", get(automation::album_follows).post(automation::follow_album))
        .route("/api/v1/follows/albums/{id}", delete(automation::unfollow_album))
        .route("/api/v1/follows/{id}", delete(automation::unfollow))
        .route("/api/v1/wishlist/{id}", patch(wishlist::update).delete(wishlist::remove))
        .route("/api/v1/sharing/rescan", post(sharing::rescan))
        .route("/api/v1/sharing/port", put(sharing::set_port))
        .route("/api/v1/soulseek/chat", get(chat::overview))
        .route("/api/v1/soulseek/chat/events", get(chat::events))
        .route("/api/v1/soulseek/chat/users/{username}", get(chat::conversation).post(chat::send).delete(chat::forget))
        .route("/api/v1/soulseek/chat/rooms", post(chat::refresh_rooms))
        .route("/api/v1/soulseek/chat/rooms/{room}", get(chat::room).put(chat::join).delete(chat::leave))
        .route("/api/v1/soulseek/chat/rooms/{room}/messages", post(chat::say))
        .route("/api/v1/search", get(search::stream))
        .route("/api/v1/downloads", get(downloads::list).post(downloads::create))
        .route(
            "/api/v1/uploads",
            post(uploads::create).layer(axum::extract::DefaultBodyLimit::max(
                usize::try_from(uploads::MAX_UPLOAD).unwrap_or(usize::MAX),
            )),
        )
        .route("/api/v1/uploads/sessions", post(uploads::start))
        .route("/api/v1/uploads/sessions/{id}", delete(uploads::abandon))
        .route("/api/v1/uploads/sessions/{id}/finish", post(uploads::finish))
        .route(
            "/api/v1/uploads/sessions/{id}/files/{index}",
            put(uploads::piece)
                .layer(axum::extract::DefaultBodyLimit::max(usize::try_from(uploads::MAX_CHUNK).unwrap_or(usize::MAX))),
        )
        .route("/api/v1/downloads/clear", post(downloads::clear))
        .route("/api/v1/downloads/pause-all", post(downloads::pause_all))
        .route("/api/v1/downloads/{id}", delete(downloads::remove))
        .route("/api/v1/downloads/{id}/stop", post(downloads::stop))
        .route("/api/v1/downloads/{id}/resume", post(downloads::resume_one))
        .route("/api/v1/downloads/{id}/another-source", post(downloads::another_source))
        .route("/api/v1/downloads/{id}/prioritise", post(downloads::prioritise))
        .route("/api/v1/downloads/{id}/review", get(review::report))
        .route("/api/v1/downloads/{id}/import", post(review::import))
        .route("/api/v1/downloads/{id}/accept-faults", post(review::accept_faults))
        .route("/api/v1/downloads/{id}/join", post(review::join))
        .route("/api/v1/downloads/{id}/put-after", post(review::put_after_album))
        .route("/api/v1/downloads/{id}/files/{name}", get(review::play))
        .route("/api/v1/downloads/{id}/files/{name}/spectrogram", get(review::spectrogram))
        .route("/api/v1/library/album", get(library::album))
        .route("/api/v1/library/album/songs", get(gaps::songs))
        .route("/api/v1/library/album/missing", post(gaps::get_missing))
        .route("/api/v1/library/recent", get(stats::recent))
        .route("/api/v1/library/health", get(library_health::check))
        .route("/api/v1/library/health/check", post(library_health::recheck))
        .route("/api/v1/library/splits", get(split_albums::check))
        .route("/api/v1/library/splits/check", post(split_albums::recheck))
        .route("/api/v1/library/splits/fix", post(split_albums::fix))
        .route("/api/v1/library/health/fix", post(library_health::fix))
        .route("/api/v1/library/health/fix-all", post(library_health::fix_all))
        .route("/api/v1/library/tidy", post(library_health::tidy))
        .route("/api/v1/library/checks", get(library_checks::glance))
        .route("/api/v1/library/checks/run", post(library_checks::run))
        .route("/api/v1/library/fix-all", post(library_checks::fix_all))
        .route("/api/v1/library/splits/fix-all", post(split_albums::fix_all))
        .route("/api/v1/library/jobs", get(library_jobs::list))
        .route("/api/v1/library/jobs/{id}", get(library_jobs::read))
        .route("/api/v1/library/health/ignore", post(library_health::ignore).delete(library_health::unignore))
        .route("/api/v1/library/trash/{id}/restore", post(library_health::restore))
        .route("/api/v1/library/options", get(self_heal::get_options).put(self_heal::set_options))
        .route("/api/v1/library/tags", get(tag_fixer::check))
        .route("/api/v1/library/tags/check", post(tag_fixer::recheck))
        .route("/api/v1/library/tags/fix", post(tag_fixer::fix))
        .route("/api/v1/library/storage", get(storage::storage))
        .route("/api/v1/library/unplayed", get(unplayed::list))
        .route("/api/v1/library/unplayed/{id}", delete(unplayed::remove))
        .route("/api/v1/library/unplayed/undo/{batch}", post(unplayed::undo))
        .route("/api/v1/library/cover/{id}", get(stats::cover))
        .route("/api/v1/stats", get(stats::stats))
        .route("/api/v1/events", get(events::stream))
        .route("/api/v1/music/search", get(music::search))
        .route("/api/v1/music/artist", get(music::artist))
        .route("/api/v1/music/album", get(music::album))
        .route("/api/v1/music/lyrics", get(music::lyrics))
        .route("/api/v1/artwork", get(artwork::lookup))
        .route("/api/v1/artwork/image", get(artwork::image))
        .route("/api/v1/requests", get(requests::list).post(requests::create))
        .route("/api/v1/requests/{id}", delete(requests::remove))
        .route("/api/v1/requests/{id}/decision", post(requests::decide))
        .route("/api/v1/notifications", get(notifications::list).delete(notifications::clear))
        .route("/api/v1/notifications/read", post(notifications::read))
        .route("/api/v1/notifications/{id}", delete(notifications::remove))
        .route("/api/v1/notifications/settings", get(alerts::settings).put(alerts::update))
        .route("/api/v1/notifications/devices", post(alerts::add_device))
        .route("/api/v1/notifications/devices/{id}", delete(alerts::remove_device))
        .route("/api/v1/notifications/test", post(alerts::test))
        .route("/api/v1/notifications/apns", get(apns::status).post(apns::register))
        .route("/api/v1/notifications/apns/{token}", delete(apns::unregister))
        .route("/api/v1/notifications/digest", get(digest::settings).put(digest::update))
        .route("/api/v1/downloads/speeds", get(speed::speeds))
        .route("/api/v1/external", get(external::settings).put(external::update))
        .route("/api/v1/external/fetch", post(external::fetch))
        .route("/api/v1/external/test", post(external::test))
        .route("/api/v1/integrations", get(integrations::list))
        .route("/api/v1/integrations/order", put(integrations::order))
        .route("/api/v1/integrations/{provider}", put(integrations::update))
        .route("/api/v1/integrations/{provider}/credential", delete(integrations::disconnect))
        .route("/api/v1/integrations/{provider}/check", post(integrations::check_route))
        .route("/api/v1/integrations/{provider}/login", get(integrations::login_poll).post(integrations::login))
        .route("/api/v1/diagnostics", get(diagnostics::diagnostics))
        .route(
            "/api/v1/reports",
            get(reports::list).post(reports::send).layer(axum::extract::DefaultBodyLimit::max(reports::MAX_BYTES)),
        )
        .route("/api/v1/reports/{id}", get(reports::one))
        .route("/api/v1/services", get(services::services))
        .route("/api/v1/services/{id}/test", post(services::test))
        .route("/api/v1/setup", get(setup::status).put(setup::update))
        .route("/api/v1/setup/check", post(setup::check))
        .route("/api/v1/naming", get(naming::get).put(naming::update))
        .route("/api/v1/naming/detect", post(naming::detect))
        .route("/api/v1/naming/tokens", get(naming::tokens))
        .route("/api/v1/naming/preview", post(naming::preview))
        .route_layer(middleware::from_fn_with_state(state.clone(), accounts::require_session));

    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/openapi.json", get(openapi::document))
        .route("/api/v1/session", get(accounts::session).post(accounts::sign_in).delete(accounts::sign_out))
        .route("/api/v1/session/pair", post(accounts::pair))
        // The downloader isn't signed in: its token and signature are checked instead.
        .route(
            "/api/v1/external/callback/{id}/{token}",
            post(external::callback).layer(axum::extract::DefaultBodyLimit::max(external::CALLBACK_LIMIT)),
        )
        .merge(signed_in)
        .fallback(web::serve_asset)
        .with_state(state)
        .layer(middleware::from_fn(server_log::requests))
        .layer(TraceLayer::new_for_http())
}

/// `GET /api/v1/health`: whether the server is up.
#[utoipa::path(
    get,
    operation_id = "health",
    path = "/api/v1/health",
    tag = "system",
    security(()),
    responses(
        (status = 200, description = "OK", body = delune_core::api::Health),
    ),
)]
async fn health(State(app): State<AppState>) -> Json<Health> {
    Json(Health {
        name: "delune".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        commit: build::commit(app.commit_file.as_deref()),
        status: HealthStatus::Ok,
    })
}

#[derive(Debug, Deserialize)]
struct ClassifyParams {
    q: String,
}

/// What the search bar will do with the current input.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Classification {
    Empty,
    Text { query: String },
    Link { provider: Provider, entity: EntityKind, id: String },
    ShortLink { provider: Provider },
}

/// `GET /api/v1/classify?q=…` — lets clients show "Spotify album" vs "text search"
/// as the user types, using the same parser the server resolves with.
#[utoipa::path(
    get,
    operation_id = "classify_input",
    path = "/api/v1/classify",
    tag = "search",
    params(
        ("q" = String, Query, description = "What was typed or pasted"),
    ),
    responses(
        (status = 200, description = "OK", body = Classification),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
async fn classify_input(Query(params): Query<ClassifyParams>) -> Json<Classification> {
    Json(match classify(&params.q) {
        delune_resolve::Query::Text(q) if q.is_empty() => Classification::Empty,
        delune_resolve::Query::Text(query) => Classification::Text { query },
        delune_resolve::Query::Link(Parsed::Link(l)) => {
            Classification::Link { provider: l.provider, entity: l.kind, id: l.id }
        }
        delune_resolve::Query::Link(Parsed::ShortLink { provider, .. }) => Classification::ShortLink { provider },
    })
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct SourceInfo {
    pub provider: Provider,
    pub name: String,
    pub role: ProviderRole,
    pub enabled: bool,
    /// 1-based search position when enabled.
    pub order: Option<usize>,
}

/// `GET /api/v1/sources` — download sources and whether each is in use.
#[utoipa::path(
    get,
    operation_id = "sources",
    path = "/api/v1/sources",
    tag = "system",
    responses(
        (status = 200, description = "OK", body = Vec<SourceInfo>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
async fn sources(State(app): State<AppState>) -> Json<Vec<SourceInfo>> {
    // The saved policy: Soulseek, then the integrations switched on and connected.
    let order = app.integrations.policy().search_order();
    Json(
        Provider::ALL
            .into_iter()
            .filter(|p| p.role() != ProviderRole::MetadataOnly)
            .map(|provider| {
                let position = order.iter().position(|p| *p == provider);
                SourceInfo {
                    provider,
                    name: provider.name().to_owned(),
                    role: provider.role(),
                    enabled: position.is_some(),
                    order: position.map(|i| i + 1),
                }
            })
            .collect(),
    )
}

/// `GET /api/v1/soulseek` — connection state for status indicators.
#[utoipa::path(
    get,
    operation_id = "soulseek_status",
    path = "/api/v1/soulseek",
    tag = "soulseek",
    responses(
        (status = 200, description = "OK", body = delune_core::api::SoulseekStatus),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
async fn soulseek_status(State(app): State<AppState>) -> Json<SoulseekStatus> {
    Json(soulseek_status_of(&app))
}

/// The Soulseek connection as clients show it.
pub(crate) fn soulseek_status_of(app: &AppState) -> SoulseekStatus {
    let Some(client) = &app.soulseek else {
        return SoulseekStatus {
            state: SoulseekState::NotConfigured,
            username: None,
            message: Some("No Soulseek account is configured.".into()),
            public_ip: None,
            listen_port: None,
            reachable: false,
            port_mapping: app.nat.status(),
        };
    };
    let session = client.state().borrow().clone();
    let (state, message) = match session.clone() {
        SessionState::Connecting { attempt } if attempt > 1 => {
            (SoulseekState::Connecting, Some(format!("Connecting (attempt {attempt})")))
        }
        SessionState::Connecting { .. } => (SoulseekState::Connecting, None),
        SessionState::Online { .. } => (SoulseekState::Online, None),
        SessionState::Reconnecting { reason, retry_in } => {
            (SoulseekState::Reconnecting, Some(format!("{reason}. Retrying in {}s.", retry_in.as_secs())))
        }
        SessionState::Stopped(reason) => (
            SoulseekState::Stopped,
            Some(match reason {
                StopReason::LoginRejected(r) => {
                    format!("Soulseek refused the login ({r:?}). Check the username and password.")
                }
                StopReason::LoggedInElsewhere => "This Soulseek account signed in from another client.".into(),
                StopReason::Shutdown => "Soulseek client has shut down.".into(),
            }),
        ),
    };
    let public_ip = match &session {
        SessionState::Online { public_ip, .. } => Some(public_ip.to_string()),
        _ => None,
    };
    SoulseekStatus {
        state,
        username: app.soulseek_username.clone(),
        message,
        public_ip,
        listen_port: match &session {
            SessionState::Online { listen_port, .. } => *listen_port,
            _ => None,
        },
        reachable: client.incoming_connections() > 0,
        port_mapping: app.nat.status(),
    }
}

/// What imports replaced waits in the library's trash for as long as the server
/// settings say (a month unless changed).
fn purge_trash(state: &AppState) {
    let Some(root) = state.library.library_dir.clone() else { return };
    let settings = state.server_settings.clone();
    tokio::spawn(async move {
        loop {
            let root = root.clone();
            let age = library_health::trash_age(settings.trash_days());
            let _ = tokio::task::spawn_blocking(move || {
                delune_library::trash::purge(&root, age);
            })
            .await;
            // A new keep time takes effect now rather than at the next pass.
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(6 * 60 * 60)) => {}
                () = settings.trash_changed.notified() => {}
            }
        }
    });
}

/// Bind and serve until the process receives Ctrl+C / SIGTERM.
pub async fn serve(addr: SocketAddr, config: ServerConfig) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(address = %listener.local_addr()?, data_dir = %config.data_dir.display(), "delune server listening");
    if config.soulseek.is_none() {
        tracing::warn!("no Soulseek account configured; search is disabled");
    }
    let state = AppState::start(config)?;
    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let server = axum::serve(listener, router(state)).with_graceful_shutdown(async {
        shutdown_signal().await;
        let _ = stopping.send(());
    });
    // Live streams (events, searches) never end by themselves, so waiting for every
    // connection would hang until the service manager kills delune. Requests get a
    // few seconds to finish instead.
    let deadline = async {
        if stopped.await.is_ok() {
            tokio::time::sleep(Duration::from_secs(5)).await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        result = std::future::IntoFuture::into_future(server) => result,
        () = deadline => {
            tracing::info!("stopped with connections still open");
            Ok(())
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use delune_core::api::ApiError;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn get(uri: &str) -> (StatusCode, bytes::Bytes) {
        let response =
            router(AppState::default()).oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        (status, response.into_body().collect().await.unwrap().to_bytes())
    }

    async fn get_json<T: serde::de::DeserializeOwned>(uri: &str) -> T {
        let (status, body) = get(uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn health_reports_ok() {
        let health: Health = get_json("/api/v1/health").await;
        assert_eq!(health.status, HealthStatus::Ok);
        assert_eq!(health.name, "delune");
        assert_eq!(health.commit, None);
    }

    #[tokio::test]
    async fn health_says_the_commit_and_follows_a_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("commit");
        let app = router(AppState { commit_file: Some(file.clone()), ..AppState::default() });
        for commit in ["564744c5af0c37d1258c48e2e49f4a2c22b7ab6d", "e271bbb0123456789abcdef0123456789abcdef0"] {
            std::fs::write(&file, commit).unwrap();
            for uri in ["/api/v1/health", "/api/v1/diagnostics"] {
                let response = app.clone().oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
                let body = response.into_body().collect().await.unwrap().to_bytes();
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["commit"], commit, "{uri}");
            }
        }
    }

    #[tokio::test]
    async fn api_needs_a_session_when_accounts_are_on() {
        let accounts = Arc::new(accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("sam", false);
        let app = router(AppState { accounts, ..AppState::default() });
        let status = |uri: &'static str, token: Option<&str>| {
            let app = app.clone();
            let token = token.map(str::to_owned);
            async move {
                let mut request = Request::get(uri);
                if let Some(token) = token {
                    request = request.header("cookie", format!("delune_session={token}"));
                }
                app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status()
            }
        };

        assert_eq!(status("/api/v1/health", None).await, StatusCode::OK);
        assert_eq!(status("/api/v1/session", None).await, StatusCode::OK, "answers null, not 401");
        assert_eq!(status("/api/v1/downloads", None).await, StatusCode::UNAUTHORIZED);
        assert_eq!(status("/api/v1/classify?q=x", Some("wrong")).await, StatusCode::UNAUTHORIZED);

        assert_eq!(status("/api/v1/session", Some(&token)).await, StatusCode::OK);
        assert_eq!(status("/api/v1/downloads", Some(&token)).await, StatusCode::OK);
        assert_eq!(status("/api/v1/users", Some(&token)).await, StatusCode::FORBIDDEN, "members can't manage people");
    }

    #[tokio::test]
    async fn a_phone_pairs_once_with_a_code_made_while_signed_in() {
        let accounts = Arc::new(accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("sam", false);
        let app = router(AppState { accounts, ..AppState::default() });
        let post = |uri: &'static str, token: Option<String>, body: String| {
            let app = app.clone();
            async move {
                let mut request = Request::post(uri).header("content-type", "application/json");
                if let Some(token) = token {
                    request = request.header("authorization", format!("Bearer {token}"));
                }
                let response = app.oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
                let status = response.status();
                let body = response.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default())
            }
        };
        let server = r#"{"server":"https://music.example.com"}"#.to_owned();

        let (status, _) = post("/api/v1/session/pair-codes", None, server.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "only someone signed in can make a code");
        let (status, _) =
            post("/api/v1/session/pair-codes", Some(token.clone()), r#"{"server":"ftp://x"}"#.into()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, made) = post("/api/v1/session/pair-codes", Some(token), server).await;
        assert_eq!(status, StatusCode::OK);
        let code = made["code"].as_str().unwrap().to_owned();
        assert!(made["link"].as_str().unwrap().ends_with(&format!("&code={code}")));

        let pair = format!(r#"{{"code":"{code}","device":"Sam's iPhone"}}"#);
        let (status, me) = post("/api/v1/session/pair", None, pair.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(me["username"], "sam");
        let phone = me["token"].as_str().unwrap().to_owned();
        let (status, _) = post("/api/v1/session/pair-codes", Some(phone), r#"{"server":"http://a.b"}"#.into()).await;
        assert_eq!(status, StatusCode::OK, "the phone's token is a real session");

        let (status, again) = post("/api/v1/session/pair", None, pair).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "a code works once");
        assert_eq!(again["code"], "pair-code-invalid");
    }

    #[tokio::test]
    async fn pair_codes_default_to_the_public_address_never_localhost() {
        let accounts = Arc::new(accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (token, _) = accounts.signed_in("sam", false);
        let make = |public_url: Option<&str>, origin: Option<&'static str>| {
            let app = router(AppState {
                accounts: accounts.clone(),
                public_url: public_url.map(str::to_owned),
                ..AppState::default()
            });
            let token = token.clone();
            async move {
                let mut request = Request::post("/api/v1/session/pair-codes")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}"));
                if let Some(origin) = origin {
                    request = request.header("origin", origin);
                }
                let response = app.oneshot(request.body(Body::from("{}")).unwrap()).await.unwrap();
                let status = response.status();
                let body = response.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default())
            }
        };

        let (status, public) = make(Some("https://delune.tail1234.ts.net"), Some("http://192.168.1.5:7474")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(public["server"], "https://delune.tail1234.ts.net", "the public address wins");

        let (_, from_page) = make(None, Some("http://192.168.1.5:7474")).await;
        assert_eq!(from_page["server"], "http://192.168.1.5:7474");

        let (status, refused) = make(None, Some("http://localhost:7474")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "a phone can't use localhost");
        assert_eq!(refused["code"], "server-address-needed");
    }

    #[tokio::test]
    async fn naming_settings_are_validated_saved_and_detected() {
        let dir = std::env::temp_dir().join(format!("delune-naming-{}", std::process::id()));
        let library = dir.join("music");
        let album = library.join("Radiohead").join("1997 - OK Computer");
        std::fs::create_dir_all(&album).unwrap();
        let db = Arc::new(store::Database::open(&dir).unwrap());
        let naming = Arc::new(naming::Naming::open(&db, &review::LibrarySettings::default()));
        let app = router(AppState {
            naming: naming.clone(),
            library: Arc::new(review::LibrarySettings { library_dir: Some(library), ..Default::default() }),
            ..AppState::default()
        });
        let send = |method: &str, uri: &str, body: &str| {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap();
            let app = app.clone();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                (status, response.into_body().collect().await.unwrap().to_bytes())
            }
        };
        let options = serde_json::to_string(&delune_library::NamingOptions::default()).unwrap();

        let (status, _) =
            send("PUT", "/api/v1/naming", &format!(r#"{{"template":"{{nope}}","options":{options}}}"#)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, _) =
            send("PUT", "/api/v1/naming", &format!(r#"{{"template":"{{artist}}/{{title}}","options":{options}}}"#))
                .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(naming.current().0.as_str(), "{artist}/{title}");
        let reopened = naming::Naming::open(&db, &review::LibrarySettings::default());
        assert_eq!(reopened.current().0.as_str(), "{artist}/{title}", "saved across restarts");

        // An empty library has nothing to detect.
        let (status, body) = send("POST", "/api/v1/naming/detect", "").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(serde_json::from_slice::<ApiError>(&body).unwrap().code, "empty-library");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn requests_are_approved_followed_and_notified() {
        use delune_core::api::{DownloadJob, JobStatus, MusicRequest, Notifications, RequestStatus, ReviewState};
        let accounts = Arc::new(accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sam, _) = accounts.signed_in("sam", false);
        let (alex, _) = accounts.signed_in("alex", true);
        let state = AppState { accounts, ..AppState::default() };
        let app = router(state.clone());
        let call = |method: &str, uri: &str, token: &str, body: Option<&str>| {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("cookie", format!("delune_session={token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
                .unwrap();
            let app = app.clone();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                (status, response.into_body().collect().await.unwrap().to_bytes())
            }
        };

        let (status, body) = call(
            "POST",
            "/api/v1/requests",
            &sam,
            Some(r#"{"title":"Untrue","artist":"Burial","query":"Burial Untrue","note":"for the drive"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let request: MusicRequest = serde_json::from_slice(&body).unwrap();
        assert_eq!(request.status, RequestStatus::Pending);
        let (status, _) =
            call("POST", "/api/v1/requests", &sam, Some(r#"{"title":"Untrue","query":"burial untrue"}"#)).await;
        assert_eq!(status, StatusCode::OK, "asking again is the same request");

        let inbox = |token: &str| {
            let token = token.to_owned();
            async move {
                let (_, body) = call("GET", "/api/v1/notifications", &token, None).await;
                serde_json::from_slice::<Notifications>(&body).unwrap()
            }
        };
        let asked = &inbox(&alex).await.items[0];
        assert_eq!((asked.title.as_str(), asked.detail.as_deref()), ("Untrue", Some("sam: for the drive")));

        let decide = format!("/api/v1/requests/{}/decision", request.id);
        let (status, _) = call("POST", &decide, &sam, Some(r#"{"approve":true}"#)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "members can't approve");
        let (status, body) = call("POST", &decide, &alex, Some(r#"{"approve":true}"#)).await;
        assert_eq!(status, StatusCode::OK);
        let approved: MusicRequest = serde_json::from_slice(&body).unwrap();
        assert_eq!(approved.status, RequestStatus::Searching);
        assert_eq!(inbox(&sam).await.items[0].detail.as_deref(), Some("Approved"));

        // A hunt finds and downloads it for sam, who then imports it.
        assert_eq!(approved.wishlist_id, None);
        let hunt = state.hunts.snapshot().remove(0);
        assert_eq!(hunt.requested_by, "sam");
        let job = DownloadJob {
            id: "job1".into(),
            username: "peer".into(),
            folder: "x".into(),
            title: "Untrue".into(),
            parent: Some("Burial".into()),
            created_at: 1,
            status: JobStatus::Imported,
            files: vec![],
            bytes: 0,
            total_bytes: 0,
            review: ReviewState::Ready,
            requested_by: Some("sam".into()),
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: Some(hunt.id.clone()),
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        };
        requests::job_changed(&state, &job);
        let (_, body) = call("GET", "/api/v1/requests", &sam, None).await;
        let listed: Vec<MusicRequest> = serde_json::from_slice(&body).unwrap();
        assert_eq!((listed[0].status, listed[0].download_id.as_deref()), (RequestStatus::Available, Some("job1")));
        let sam_inbox = inbox(&sam).await;
        assert!(
            sam_inbox.items[0].kind == delune_core::api::NotificationKind::RequestApproved,
            "Sam imported it, so nothing new to tell Sam"
        );
        assert_eq!(sam_inbox.unread, 1);
    }

    #[tokio::test]
    async fn appearance_is_saved_to_each_account() {
        use delune_core::api::{Accent, Appearance, Me, Theme};
        let accounts = Arc::new(accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (sam, _) = accounts.signed_in("sam", false);
        let (alex, _) = accounts.signed_in("alex", false);
        let state = AppState { accounts, ..AppState::default() };
        let mut changes = state.changes.subscribe();
        let app = router(state);
        let call = |method: &str, token: Option<&str>, body: Option<&str>| {
            let mut request = Request::builder()
                .method(method)
                .uri(if method == "GET" { "/api/v1/session" } else { "/api/v1/session/appearance" })
                .header("content-type", "application/json");
            if let Some(token) = token {
                request = request.header("cookie", format!("delune_session={token}"));
            }
            let request = request.body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned()))).unwrap();
            let app = app.clone();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                (status, response.into_body().collect().await.unwrap().to_bytes())
            }
        };
        let me = |token: &str| {
            let token = token.to_owned();
            async move { serde_json::from_slice::<Me>(&call("GET", Some(&token), None).await.1).unwrap() }
        };

        let (status, _) = call("PUT", None, Some(r#"{"theme":"blue-hour","accent":"moon"}"#)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "only someone signed in can save a look");
        assert_eq!(me(&sam).await.appearance, Appearance::default());
        assert_eq!(Appearance::default().theme, Theme::System, "new accounts follow the device");

        let (status, _) = call("PUT", Some(&sam), Some(r#"{"theme":"blue-hour","accent":"ember"}"#)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(changes.recv().await.unwrap(), events::Topic::Session, "sam's other devices hear about it");
        assert_eq!(me(&sam).await.appearance, Appearance { theme: Theme::BlueHour, accent: Accent::Ember });
        assert_eq!(me(&alex).await.appearance, Appearance::default(), "one person's look is theirs alone");

        let (status, _) = call("PUT", Some(&sam), Some(r#"{"theme":"night"}"#)).await;
        assert_eq!(status, StatusCode::OK, "a missing accent means the default one");
        assert_eq!(me(&sam).await.appearance, Appearance { theme: Theme::Night, accent: Accent::Moon });
        let (status, _) = call("PUT", Some(&sam), Some(r#"{"theme":"sepia","accent":"moon"}"#)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(me(&sam).await.appearance.theme, Theme::Night, "a bad request changes nothing");
    }

    #[tokio::test]
    async fn classify_links_and_text() {
        let link: Classification = get_json("/api/v1/classify?q=https%3A%2F%2Fwww.deezer.com%2Falbum%2F302127").await;
        assert_eq!(
            link,
            Classification::Link { provider: Provider::Deezer, entity: EntityKind::Album, id: "302127".into() }
        );
        let text: Classification = get_json("/api/v1/classify?q=ok%20computer").await;
        assert_eq!(text, Classification::Text { query: "ok computer".into() });
        let empty: Classification = get_json("/api/v1/classify?q=%20").await;
        assert_eq!(empty, Classification::Empty);
    }

    #[tokio::test]
    async fn fresh_install_uses_only_soulseek() {
        let sources: Vec<SourceInfo> = get_json("/api/v1/sources").await;
        let enabled: Vec<_> = sources.iter().filter(|s| s.enabled).map(|s| s.provider).collect();
        assert_eq!(enabled, vec![Provider::Soulseek]);
        assert!(sources.iter().all(|s| s.role != ProviderRole::MetadataOnly));
    }

    #[tokio::test]
    async fn search_without_soulseek_explains_what_to_do() {
        let status: SoulseekStatus = get_json("/api/v1/soulseek").await;
        assert_eq!(status.state, SoulseekState::NotConfigured);

        let (code, body) = get("/api/v1/search?q=ok%20computer").await;
        assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
        let error: ApiError = serde_json::from_slice(&body).unwrap();
        assert_eq!(error.code, "soulseek-not-configured");
    }
}
