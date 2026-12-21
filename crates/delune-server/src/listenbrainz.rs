//! Linking someone's ListenBrainz account, so listens from players that scrobble
//! there (and not through Navidrome) feed their Explore too.
//!
//! The user token proves the account is theirs: delune asks ListenBrainz whose it is,
//! once, and keeps only the account name. Listens on ListenBrainz are public, so
//! reading them needs nothing more, and there is no token to keep safe. The token
//! never reaches a log, an error message or a response.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, LinkListenBrainz, ListenBrainzAccount};

use crate::AppState;
use crate::accounts::CurrentUser;
use crate::library_health::error;

const STORE_KEY: &str = "listenbrainz";

fn all(app: &AppState) -> BTreeMap<String, String> {
    app.db.load(STORE_KEY).unwrap_or_default()
}

/// Whether anyone has linked a ListenBrainz account.
pub(crate) fn anyone_linked(app: &AppState) -> bool {
    !all(app).is_empty()
}

/// The ListenBrainz account `username` linked, if any.
#[must_use]
pub fn linked(app: &AppState, username: &str) -> Option<String> {
    all(app).remove(username)
}

/// Forget `username`'s link, when they're removed.
pub fn forget(app: &AppState, username: &str) {
    let mut links = all(app);
    if links.remove(username).is_some() {
        app.db.save(STORE_KEY, &links);
    }
}

/// A ListenBrainz user token: a UUID. Anything else isn't sent anywhere.
fn plausible(token: &str) -> bool {
    (32..=64).contains(&token.len()) && token.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// `GET /api/v1/session/listenbrainz`: your linked ListenBrainz account.
#[utoipa::path(
    get,
    operation_id = "listenbrainz_account",
    path = "/api/v1/session/listenbrainz",
    tag = "session",
    responses((status = 200, description = "Your link", body = ListenBrainzAccount)),
)]
pub async fn account(State(app): State<AppState>, user: CurrentUser) -> Json<ListenBrainzAccount> {
    Json(ListenBrainzAccount { username: linked(&app, &user.username) })
}

/// `PUT /api/v1/session/listenbrainz`: link your ListenBrainz account by its user token.
#[utoipa::path(
    put,
    operation_id = "listenbrainz_link",
    path = "/api/v1/session/listenbrainz",
    tag = "session",
    request_body = LinkListenBrainz,
    responses(
        (status = 200, description = "Linked", body = ListenBrainzAccount),
        (status = 400, description = "Not a valid token", body = ApiError),
        (status = 502, description = "ListenBrainz couldn't be asked", body = ApiError),
    ),
)]
pub async fn link(State(app): State<AppState>, user: CurrentUser, Json(body): Json<LinkListenBrainz>) -> Response {
    let token = body.token.trim();
    if !plausible(token) {
        return error(StatusCode::BAD_REQUEST, "bad-token", "That isn't a ListenBrainz user token.");
    }
    match app.explore.services.listenbrainz_owner(token).await {
        Ok(Some(name)) => {
            let mut links = all(&app);
            links.insert(user.username.clone(), name.clone());
            app.db.save(STORE_KEY, &links);
            tracing::info!(username = %user.username, "linked a ListenBrainz account");
            crate::explore::rebuild(&app, &user.username);
            Json(ListenBrainzAccount { username: Some(name) }).into_response()
        }
        Ok(None) => error(StatusCode::BAD_REQUEST, "bad-token", "ListenBrainz doesn't know that token."),
        Err(_) => error(StatusCode::BAD_GATEWAY, "unreachable", "Couldn't reach ListenBrainz. Try again in a bit."),
    }
}

/// `DELETE /api/v1/session/listenbrainz`: unlink it.
#[utoipa::path(
    delete,
    operation_id = "listenbrainz_unlink",
    path = "/api/v1/session/listenbrainz",
    tag = "session",
    responses((status = 200, description = "Unlinked", body = ListenBrainzAccount)),
)]
pub async fn unlink(State(app): State<AppState>, user: CurrentUser) -> Json<ListenBrainzAccount> {
    forget(&app, &user.username);
    crate::explore::rebuild(&app, &user.username);
    Json(ListenBrainzAccount { username: None })
}
