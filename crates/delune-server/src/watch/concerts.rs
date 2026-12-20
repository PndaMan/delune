//! Concert alerts: each person who sets a city gets upcoming concerts near it by the
//! artists they play most (and the ones they follow), as a row in Explore and on artist
//! pages, and a push when a new one is announced. Opt-in per person: no city, no lookups.
//!
//! The concerts come from Ticketmaster's Discovery API, which needs a free key. Off unless
//! the server is given one:
//!
//! - `DELUNE_TICKETMASTER_KEY`: the key, or
//! - `DELUNE_TICKETMASTER_KEY_FILE`: a file holding it (for a secret store).
//!
//! The key goes in the query string, as Ticketmaster wants, so neither the address nor a
//! request error (which repeats it) is ever logged. Lookups are paced well under
//! Ticketmaster's five a second and capped at `DAILY_LOOKUPS` a day, and each artist and
//! city is asked about at most once a day, whoever wants it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use delune_core::api::{ApiError, Concert, ConcertCity, Concerts, NotificationKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{lock, now, still_here, tell};
use crate::AppState;
use crate::accounts::CurrentUser;

pub(super) const KEY: &str = "watch-concerts";
const TICKETMASTER: &str = "https://app.ticketmaster.com";
/// Lookups a day, all told: Ticketmaster allows 5,000.
const DAILY_LOOKUPS: u32 = 2_000;
/// Between two lookups: Ticketmaster allows five a second.
const GAP: Duration = Duration::from_millis(400);
/// How often each person's concerts are looked at.
const CHECK_EVERY: u64 = 24 * 60 * 60;
/// One artist's concerts in one city are kept this long, for everyone.
const KEEP: u64 = 24 * 60 * 60;
/// Artists looked at per person.
const ARTISTS: usize = 25;
/// Concerts kept per person.
const SHOWN: usize = 30;
/// The longest city name taken.
const CITY_CHARS: usize = 60;

/// Ticketmaster's Discovery API, with the server's key. The key is never printed.
pub(crate) struct Ticketmaster {
    base: String,
    key: String,
    http: reqwest::Client,
    next: tokio::sync::Mutex<Instant>,
    /// Lookups today, and which day.
    used: Mutex<(u64, u32)>,
    /// Each artist's concerts in each city, and when they were asked for.
    found: Mutex<Found>,
}

impl std::fmt::Debug for Ticketmaster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ticketmaster").field("base", &self.base).finish_non_exhaustive()
    }
}

impl Ticketmaster {
    pub(crate) fn new(base: &str, key: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
            key: key.to_owned(),
            http: crate::music::http_client(),
            next: tokio::sync::Mutex::new(Instant::now()),
            used: Mutex::new((0, 0)),
            found: Mutex::default(),
        }
    }

    /// From `DELUNE_TICKETMASTER_KEY` or the file `DELUNE_TICKETMASTER_KEY_FILE` names.
    pub(crate) fn from_env() -> Option<Self> {
        let key = std::env::var("DELUNE_TICKETMASTER_KEY").ok().or_else(|| {
            let path = std::env::var("DELUNE_TICKETMASTER_KEY_FILE").ok()?;
            if let Ok(key) = std::fs::read_to_string(&path) {
                Some(key)
            } else {
                tracing::warn!(%path, "couldn't read the Ticketmaster key file; concerts are off");
                None
            }
        })?;
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            tracing::warn!("the Ticketmaster key doesn't look like one; concerts are off");
            return None;
        }
        Some(Self::new(TICKETMASTER, key))
    }

    /// Whether Ticketmaster takes the key, for the services page. Counts against the
    /// day's allowance like any lookup.
    pub(crate) async fn check(&self) -> Result<(), String> {
        if !self.take() {
            return Err("Today's Ticketmaster lookups are used up".into());
        }
        let response = self
            .http
            .get(format!("{}/discovery/v2/classifications.json", self.base))
            .query(&[("apikey", self.key.as_str()), ("size", "1")])
            .timeout(Duration::from_secs(10))
            .send()
            .await
            // The error would repeat the address, key and all.
            .map_err(|e| crate::services::http_reason(&e.without_url()))?;
        match response.status().as_u16() {
            200..=299 => Ok(()),
            401 | 403 => Err("Ticketmaster refused the key".into()),
            429 => Err("Ticketmaster says too many lookups".into()),
            code => Err(format!("Ticketmaster answered {code}")),
        }
    }

    /// Count a lookup against today's allowance; false once it's spent.
    fn take(&self) -> bool {
        let today = now() / 86_400;
        let mut used = lock(&self.used);
        if used.0 != today {
            *used = (today, 0);
        }
        if used.1 >= DAILY_LOOKUPS {
            return false;
        }
        used.1 += 1;
        true
    }

    /// Upcoming music events for `artist` in `city`. `None` when Ticketmaster couldn't be
    /// asked (or today's allowance is spent).
    async fn events(&self, artist: &str, city: &str) -> Option<Value> {
        if !self.take() {
            return None;
        }
        {
            let mut next = self.next.lock().await;
            let now = Instant::now();
            if *next > now {
                tokio::time::sleep(*next - now).await;
            }
            *next = Instant::now() + if cfg!(test) { Duration::ZERO } else { GAP };
        }
        let response = self
            .http
            .get(format!("{}/discovery/v2/events.json", self.base))
            .query(&[
                ("apikey", self.key.as_str()),
                ("keyword", artist),
                ("city", city),
                ("classificationName", "music"),
                ("sort", "date,asc"),
                ("size", "20"),
            ])
            .timeout(Duration::from_secs(15))
            .send()
            .await
            // The error would repeat the address, key and all: say nothing of it.
            .ok()?;
        if !response.status().is_success() {
            tracing::debug!(status = %response.status(), "Ticketmaster said no");
            return None;
        }
        response.json().await.ok()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Person {
    city: String,
    #[serde(default)]
    checked_at: u64,
    /// Whether the first look since setting the city is done: what it found is shown,
    /// not pushed.
    #[serde(default)]
    settled: bool,
    #[serde(default)]
    seen: BTreeSet<String>,
    #[serde(default)]
    upcoming: Vec<Concert>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Stored {
    #[serde(default)]
    people: BTreeMap<String, Person>,
}

/// Each artist's concerts in each city, and when they were asked for.
type Found = HashMap<(String, String), (u64, Vec<Concert>)>;

/// A city name as typed, tidied, or `None` when it can't be one.
pub(crate) fn clean_city(city: &str) -> Option<String> {
    let city = city.split_whitespace().collect::<Vec<_>>().join(" ");
    let ok = !city.is_empty()
        && city.chars().count() <= CITY_CHARS
        && city.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '.' | ','));
    ok.then_some(city)
}

/// A ticket address worth passing on: https, on the ticket seller's own sites.
fn ticket_link(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let sellers = ["ticketmaster.", "livenation.", "universe.com", "ticketweb."];
    let own = host.split('.').count() >= 2 && sellers.iter().any(|s| host.contains(s));
    (parsed.scheme() == "https" && own && url.len() <= 2_048).then(|| url.to_owned())
}

/// The concerts in a Ticketmaster answer that are `artist`'s own (not a tribute act or
/// a festival that merely mentions them), not called off, and not before `today`.
pub(crate) fn read_events(found: &Value, artist: &str, today: &str) -> Vec<Concert> {
    let wanted = crate::artwork::normalize(artist);
    let events = found.pointer("/_embedded/events").and_then(Value::as_array).cloned().unwrap_or_default();
    events
        .iter()
        .filter_map(|e| {
            let performers = e.pointer("/_embedded/attractions").and_then(Value::as_array)?;
            let theirs = performers
                .iter()
                .any(|a| a.get("name").and_then(Value::as_str).is_some_and(|n| crate::artwork::normalize(n) == wanted));
            let status = e.pointer("/dates/status/code").and_then(Value::as_str).unwrap_or("onsale");
            if !theirs || matches!(status, "cancelled" | "canceled" | "postponed") {
                return None;
            }
            let date = e.pointer("/dates/start/localDate").and_then(Value::as_str)?.to_owned();
            if date.len() != 10 || date.as_str() < today {
                return None;
            }
            let venue = e.pointer("/_embedded/venues/0");
            let id = e.get("id").and_then(Value::as_str)?;
            if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return None;
            }
            Some(Concert {
                id: format!("tm:{id}"),
                artist: artist.to_owned(),
                date,
                time: e
                    .pointer("/dates/start/localTime")
                    .and_then(Value::as_str)
                    .and_then(|t| t.get(..5))
                    .map(str::to_owned),
                venue: venue.and_then(|v| v.get("name")).and_then(Value::as_str).map(str::to_owned),
                city: venue.and_then(|v| v.pointer("/city/name")).and_then(Value::as_str).map(str::to_owned),
                tickets: e.get("url").and_then(Value::as_str).and_then(ticket_link),
            })
        })
        .collect()
}

/// `2027-03-14` as `Sun 14 Mar`.
pub(crate) fn short_date(date: &str) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some(at) = crate::automation::release_timestamp(date) else { return date.to_owned() };
    let weekday = DAYS[usize::try_from((at / 86_400) % 7).unwrap_or(0)];
    let month: usize = date.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    let day: u32 = date.get(8..10).and_then(|d| d.parse().ok()).unwrap_or(1);
    format!("{weekday} {day} {}", MONTHS[month.clamp(1, 12) - 1])
}

/// Today's date, `2026-12-17`, in UTC.
fn today() -> String {
    let days = now() / 86_400;
    // Civil from days, Howard Hinnant's algorithm.
    let z = i64::try_from(days).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// One artist's concerts in one city: kept a day, for everyone.
async fn concerts_of(ticketmaster: &Ticketmaster, artist: &str, city: &str) -> Option<Vec<Concert>> {
    let key = (crate::artwork::normalize(artist), city.to_lowercase());
    if let Some((at, found)) = lock(&ticketmaster.found).get(&key)
        && now().saturating_sub(*at) < KEEP
    {
        return Some(found.clone());
    }
    let found = read_events(&ticketmaster.events(artist, city).await?, artist, &today());
    lock(&ticketmaster.found).insert(key, (now(), found.clone()));
    Some(found)
}

/// Everyone with a city whose last look was a day ago.
pub(super) async fn check_everyone(app: &AppState) {
    if app.watch.ticketmaster.is_none() {
        return;
    }
    let due: Vec<String> = lock(&app.watch.concerts)
        .people
        .iter()
        .filter(|(_, p)| now().saturating_sub(p.checked_at) >= CHECK_EVERY)
        .map(|(u, _)| u.clone())
        .collect();
    for username in due {
        if still_here(app, &username) {
            check(app, &username).await;
        }
    }
}

/// The artists `username` plays most, then follows.
fn artists(app: &AppState, username: &str) -> Vec<String> {
    let mut artists = app.explore.played_artists(username);
    for follow in app.automation.follows_of(username) {
        let key = crate::artwork::normalize(&follow.artist);
        if !artists.iter().any(|a| crate::artwork::normalize(a) == key) {
            artists.push(follow.artist);
        }
    }
    artists.truncate(ARTISTS);
    artists
}

/// Look up `username`'s concerts now, and tell them about new ones.
pub(crate) async fn check(app: &AppState, username: &str) {
    let Some(ticketmaster) = &app.watch.ticketmaster else { return };
    let Some(city) = lock(&app.watch.concerts).people.get(username).map(|p| p.city.clone()) else { return };
    let mut found: Vec<Concert> = Vec::new();
    for artist in artists(app, username) {
        let Some(concerts) = concerts_of(ticketmaster, &artist, &city).await else { continue };
        for concert in concerts {
            if !found.iter().any(|c| c.id == concert.id) {
                found.push(concert);
            }
        }
    }
    found.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.time.cmp(&b.time)));
    found.truncate(SHOWN);
    let fresh: Vec<Concert> = {
        let mut stored = lock(&app.watch.concerts);
        // The city may have changed or been cleared while this looked.
        let Some(person) = stored.people.get_mut(username).filter(|p| p.city == city) else { return };
        let fresh = if person.settled {
            found.iter().filter(|c| !person.seen.contains(&c.id)).cloned().collect()
        } else {
            Vec::new()
        };
        person.seen.extend(found.iter().map(|c| c.id.clone()));
        person.upcoming = found;
        person.checked_at = now();
        person.settled = true;
        app.watch.save(KEY, &*stored);
        fresh
    };
    for concert in fresh {
        let detail = match &concert.venue {
            Some(venue) => format!("{}, {venue}", short_date(&concert.date)),
            None => short_date(&concert.date),
        };
        // Percent-encoded, not form-encoded: a path decodes "+" as itself, not a space.
        let name = url::form_urlencoded::byte_serialize(concert.artist.as_bytes()).collect::<String>();
        let link = format!("/artist/{}", name.replace('+', "%20"));
        let about = crate::notifications::About { artist: Some(concert.artist.clone()), ..Default::default() };
        tell(app, username, NotificationKind::Concert, format!("{} live", concert.artist), Some(detail), &link, about);
    }
    crate::explore::changed(app);
}

/// Whether a new city may be looked up at once, counting this time: once every ten
/// minutes per person. Otherwise the hourly check picks it up.
fn may_look_now(username: &str) -> bool {
    static LOOKED: std::sync::LazyLock<Mutex<HashMap<String, Instant>>> = std::sync::LazyLock::new(Mutex::default);
    let mut looked = lock(&LOOKED);
    if looked.get(username).is_some_and(|at| at.elapsed() < Duration::from_secs(10 * 60)) {
        return false;
    }
    looked.insert(username.to_owned(), Instant::now());
    true
}

/// Forget what Ticketmaster said, as a day passing would, for tests.
#[cfg(test)]
pub(crate) fn forget_for_tests(app: &AppState) {
    if let Some(ticketmaster) = &app.watch.ticketmaster {
        lock(&ticketmaster.found).clear();
    }
}

/// `username`'s concert city and concerts, soonest first, none already past.
pub(crate) fn of(app: &AppState, username: &str) -> (Option<String>, Vec<Concert>) {
    if app.watch.ticketmaster.is_none() {
        return (None, Vec::new());
    }
    let today = today();
    lock(&app.watch.concerts).people.get(username).map_or((None, Vec::new()), |p| {
        (Some(p.city.clone()), p.upcoming.iter().filter(|c| c.date >= today).cloned().collect())
    })
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ConcertsQuery {
    /// Only this artist's.
    artist: Option<String>,
}

/// `GET /api/v1/concerts`: your city and the concerts near it. Only ever your own.
#[utoipa::path(
    get,
    operation_id = "concerts",
    path = "/api/v1/concerts",
    tag = "explore",
    params(ConcertsQuery),
    responses(
        (status = 200, description = "Soonest first", body = delune_core::api::Concerts),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn list(State(app): State<AppState>, user: CurrentUser, Query(query): Query<ConcertsQuery>) -> Response {
    let (city, mut concerts) = of(&app, &user.username);
    if let Some(artist) = query.artist.as_deref().map(crate::artwork::normalize).filter(|a| !a.is_empty()) {
        concerts.retain(|c| crate::artwork::normalize(&c.artist) == artist);
    }
    Json(Concerts { available: app.watch.ticketmaster.is_some(), city, concerts }).into_response()
}

/// `PUT /api/v1/concerts/city`: turn concert alerts on for a city, or off.
#[utoipa::path(
    put,
    operation_id = "concerts_city",
    path = "/api/v1/concerts/city",
    tag = "explore",
    request_body = delune_core::api::ConcertCity,
    responses(
        (status = 200, description = "Saved", body = delune_core::api::Concerts),
        (status = 400, description = "Not a city", body = delune_core::api::ApiError),
        (status = 409, description = "This server can't look concerts up", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn set_city(State(app): State<AppState>, user: CurrentUser, Json(body): Json<ConcertCity>) -> Response {
    if app.watch.ticketmaster.is_none() {
        return error(StatusCode::CONFLICT, "concerts-off", "This server can't look concerts up.");
    }
    let city = match body.city.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        None => None,
        Some(typed) => match clean_city(typed) {
            Some(city) => Some(city),
            None => return error(StatusCode::BAD_REQUEST, "bad-city", "That doesn't look like a city."),
        },
    };
    let changed = {
        let mut stored = lock(&app.watch.concerts);
        let before = stored.people.get(&user.username).map(|p| p.city.clone());
        match &city {
            // Off: forget the city and everything found for it.
            None => {
                stored.people.remove(&user.username);
            }
            Some(city) if before.as_ref() != Some(city) => {
                stored.people.insert(user.username.clone(), Person { city: city.clone(), ..Person::default() });
            }
            Some(_) => {}
        }
        app.watch.save(KEY, &*stored);
        city.is_some() && before != city
    };
    // Tests look for themselves, when they choose.
    if changed && !cfg!(test) && may_look_now(&user.username) {
        let (app, username) = (app.clone(), user.username.clone());
        tokio::spawn(async move { check(&app, &username).await });
    }
    crate::explore::changed(&app);
    let (city, concerts) = of(&app, &user.username);
    Json(Concerts { available: true, city, concerts }).into_response()
}
