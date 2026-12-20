//! New releases: once a day, each person's watched artists (the ones they follow, and the
//! ones they play most) are looked up on MusicBrainz and Deezer, and the two answers are
//! merged release by release ([`super::merge`]): MusicBrainz finds indie and
//! Bandcamp-only records, Deezer adds covers and catches what MusicBrainz is late on.
//! Albums and EPs out in the last month that the library doesn't have lead their Explore
//! as "Out now"; one out in the last few days is pushed too ("New from Burial",
//! "Antidawn") with Get best copy, which runs the usual hunt through the pick routes.
//! Each album is told about once.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex};

use delune_core::api::{LibraryState, NotificationKind, Pick};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{lock, now, still_here, tell};
use crate::AppState;

pub(super) const KEY: &str = "watch-releases";
/// Albums shown that came out at most this long ago.
const OUT_DAYS: u64 = 30;
/// Albums pushed that came out at most this long ago, so a first look, or one after the
/// server was off a while, doesn't push old news.
const PUSH_DAYS: u64 = 3;
/// How often each person's artists are looked at.
const CHECK_EVERY: u64 = 24 * 60 * 60;
/// Most-played artists watched per person, besides the ones they follow.
const PLAYED_ARTISTS: usize = 15;
/// Artists looked at per person per day, all told.
const MAX_ARTISTS: usize = 60;
/// Releases shown per person.
const SHOWN: usize = 12;
/// An artist's albums are asked for again after this, whoever's asking.
const ALBUMS_KEEP: u64 = 12 * 60 * 60;
/// Pick ids for releases start with this, then the Deezer album id, or `mb:` and the
/// MusicBrainz release group id for one Deezer doesn't have.
pub(crate) const PICK_PREFIX: &str = "release:";
const MB_PICK: &str = "mb:";

/// One release someone was told about or shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Release {
    /// The album on Deezer, when Deezer has it.
    #[serde(default)]
    pub deezer_id: Option<u64>,
    /// The release group on MusicBrainz, when MusicBrainz has it.
    #[serde(default)]
    pub mbid: Option<String>,
    pub artist: String,
    pub title: String,
    /// `2026-12-12`.
    pub date: String,
    /// Deezer's cover address (proxied when shown).
    pub cover: Option<String>,
}

impl Release {
    /// Its pick id: by Deezer's album id when there is one, so ids stay as they were.
    pub(crate) fn pick_id(&self) -> String {
        match (&self.deezer_id, &self.mbid) {
            (Some(id), _) => format!("{PICK_PREFIX}{id}"),
            (None, Some(mbid)) => format!("{PICK_PREFIX}{MB_PICK}{mbid}"),
            (None, None) => String::new(),
        }
    }

    /// Whether `id` is this release's pick id, either one: a release first found on
    /// MusicBrainz keeps answering to that id once Deezer has it too.
    fn answers_to(&self, id: &str) -> bool {
        let Some(rest) = id.strip_prefix(PICK_PREFIX) else { return false };
        match rest.strip_prefix(MB_PICK) {
            Some(mbid) => self.mbid.as_deref() == Some(mbid),
            None => rest.parse::<u64>().ok().is_some_and(|d| self.deezer_id == Some(d)),
        }
    }

    /// Whether `other` shares an id with this one.
    pub(crate) fn same_ids(&self, other: &Self) -> bool {
        (self.deezer_id.is_some() && self.deezer_id == other.deezer_id)
            || (self.mbid.is_some() && self.mbid == other.mbid)
    }

    /// Its cover, through delune: Deezer's, or looked up by name when it's only on
    /// MusicBrainz.
    fn served_cover(&self) -> String {
        match &self.cover {
            Some(cover) => crate::artwork::proxy(cover),
            None => crate::artwork::album_address(Some(&self.artist), &self.title),
        }
    }

    fn pick(&self) -> Pick {
        Pick {
            id: self.pick_id(),
            artist: self.artist.clone(),
            album: self.title.clone(),
            year: self.date.get(..4).and_then(|y| y.parse().ok()),
            cover: Some(self.served_cover()),
            deezer_album: self.deezer_id,
            because: Vec::new(),
            tracks: None,
            duration_secs: None,
            state: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Person {
    #[serde(default)]
    checked_at: u64,
    /// Deezer album ids already told about or shown, so nothing is told twice.
    #[serde(default)]
    seen: BTreeSet<u64>,
    /// MusicBrainz release group ids, likewise.
    #[serde(default)]
    seen_mb: BTreeSet<String>,
    /// What's out lately and not in the library, newest first.
    #[serde(default)]
    out: Vec<Release>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Stored {
    #[serde(default)]
    people: BTreeMap<String, Person>,
}

/// Each artist's albums as Deezer listed them, and when, shared by everyone's checks.
type Albums = HashMap<u64, (u64, Vec<Value>)>;
static ALBUMS: LazyLock<Mutex<Albums>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Unix seconds of a `2026-12-12` date, midnight UTC.
fn day_of(date: &str) -> Option<u64> {
    crate::automation::release_timestamp(date.get(..10)?)
}

/// Whether a release out on `date` counts on `today`: out within [`OUT_DAYS`], and not
/// ahead of it.
pub(crate) fn in_window(date: &str, today: u64) -> bool {
    let full = match date.len() {
        4 => format!("{date}-01-01"),
        7 => format!("{date}-01"),
        _ => date.to_owned(),
    };
    day_of(&full).is_some_and(|day| day <= today && today.saturating_sub(day) <= OUT_DAYS * 86_400)
}

/// The first day [`in_window`] counts on `today`, as `2026-11-20`.
pub(crate) fn window_start(today: u64) -> String {
    let start = today.saturating_sub(OUT_DAYS * 86_400);
    i64::try_from(start)
        .ok()
        .and_then(|s| jiff::Timestamp::from_second(s).ok())
        .map(|t| t.strftime("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_owned())
}

/// Which of an artist's Deezer albums count: albums and EPs [`in_window`]. Newest first.
pub(crate) fn recent(artist: &str, albums: &[Value], today: u64) -> Vec<Release> {
    let mut found: Vec<Release> = albums
        .iter()
        .filter_map(|a| {
            let kind = a.get("record_type").and_then(Value::as_str).unwrap_or("album");
            if !matches!(kind, "album" | "ep") {
                return None;
            }
            let date = a.get("release_date").and_then(Value::as_str)?.get(..10)?.to_owned();
            if !in_window(&date, today) {
                return None;
            }
            Some(Release {
                deezer_id: Some(a.get("id").and_then(Value::as_u64)?),
                mbid: None,
                artist: a.pointer("/artist/name").and_then(Value::as_str).unwrap_or(artist).to_owned(),
                title: a.get("title").and_then(Value::as_str)?.trim().to_owned(),
                date,
                cover: a.get("cover_xl").or_else(|| a.get("cover_big")).and_then(Value::as_str).map(str::to_owned),
            })
        })
        .filter(|r| !r.title.is_empty())
        .collect();
    found.sort_by(|a, b| b.date.cmp(&a.date));
    found
}

/// Whether a release is new enough to push on `today`. Only whole dates: a release
/// MusicBrainz knows only by its month could be weeks old.
pub(crate) fn pushable(release: &Release, today: u64) -> bool {
    release.date.len() >= 10 && day_of(&release.date).is_some_and(|day| today.saturating_sub(day) <= PUSH_DAYS * 86_400)
}

/// The artists `username` watches: everyone they follow (with their Deezer ids), then
/// their most played. At most [`MAX_ARTISTS`].
fn watched(app: &AppState, username: &str) -> Vec<(String, Option<u64>)> {
    let mut artists: Vec<(String, Option<u64>)> =
        app.automation.follows_of(username).into_iter().map(|f| (f.artist, Some(f.deezer_id))).collect();
    for artist in app.explore.played_artists(username).into_iter().take(PLAYED_ARTISTS) {
        let key = crate::artwork::normalize(&artist);
        if !artists.iter().any(|(a, _)| crate::artwork::normalize(a) == key) {
            artists.push((artist, None));
        }
    }
    artists.truncate(MAX_ARTISTS);
    artists
}

/// An artist's albums on Deezer: kept for a while, so people watching the same artist
/// share one question.
async fn albums(app: &AppState, id: u64) -> Option<Vec<Value>> {
    if let Some((at, albums)) = lock(&ALBUMS).get(&id)
        && now().saturating_sub(*at) < ALBUMS_KEEP
    {
        return Some(albums.clone());
    }
    let base = app.explore.services.endpoints.deezer.clone();
    let found = crate::music::deezer_at(app, &base, &format!("/artist/{id}/albums"), &[("limit", "50")]).await.ok()?;
    let albums = found.and_then(|f| f.get("data").and_then(Value::as_array).cloned()).unwrap_or_default();
    lock(&ALBUMS).insert(id, (now(), albums.clone()));
    Some(albums)
}

/// Everyone with something to watch whose last look was a day ago.
pub(super) async fn check_everyone(app: &AppState) {
    let mut people: BTreeSet<String> = app.explore.people().into_iter().collect();
    people.extend(app.automation.followers_all());
    for username in people {
        let due = lock(&app.watch.releases)
            .people
            .get(&username)
            .is_none_or(|p| now().saturating_sub(p.checked_at) >= CHECK_EVERY);
        if due && still_here(app, &username) {
            check(app, &username).await;
        }
    }
}

/// An artist's recent albums on Deezer, by its id or, failing that, its name.
async fn on_deezer(app: &AppState, artist: &str, id: Option<u64>, today: u64) -> Vec<Release> {
    let id = match id {
        Some(id) => id,
        None => match crate::explore::sources::deezer_artist(app, artist).await {
            Ok(Some((id, _))) => id,
            _ => return Vec::new(),
        },
    };
    albums(app, id).await.map(|albums| recent(artist, &albums, today)).unwrap_or_default()
}

/// Whether `person` was told about or shown `release` before, by either id.
fn seen_before(person: &Person, release: &Release) -> bool {
    release.deezer_id.is_some_and(|id| person.seen.contains(&id))
        || release.mbid.as_ref().is_some_and(|id| person.seen_mb.contains(id))
}

/// Look at `username`'s artists now: show what's out, push what's new.
pub(crate) async fn check(app: &AppState, username: &str) {
    let today = now();
    let mut found: Vec<Release> = Vec::new();
    for (artist, id) in watched(app, username) {
        // MusicBrainz and Deezer have their own paces, so they're asked side by side.
        let (musicbrainz, deezer) =
            tokio::join!(super::musicbrainz::recent(app, &artist, today), on_deezer(app, &artist, id, today));
        for release in super::merge::merge(musicbrainz.unwrap_or_default(), deezer) {
            if !found.iter().any(|f| f.same_ids(&release)) {
                found.push(release);
            }
        }
    }
    found.sort_by(|a, b| b.date.cmp(&a.date));

    let before = lock(&app.watch.releases).people.get(username).cloned().unwrap_or_default();
    let mut out = Vec::new();
    let mut fresh = Vec::new();
    for release in found {
        // Only albums the library doesn't have; one it can't tell about is shown anyway.
        let held = crate::library::lookup(app, Some(&release.artist), &release.title, None).await;
        if held.state == LibraryState::InLibrary {
            continue;
        }
        if !seen_before(&before, &release) && pushable(&release, today) {
            fresh.push(release.clone());
        }
        if out.len() < SHOWN {
            out.push(release);
        }
    }
    {
        let mut stored = lock(&app.watch.releases);
        let person = stored.people.entry(username.to_owned()).or_default();
        person.checked_at = today;
        for release in out.iter().chain(fresh.iter()) {
            person.seen.extend(release.deezer_id);
            person.seen_mb.extend(release.mbid.clone());
        }
        person.out = out;
        app.watch.save(KEY, &*stored);
    }
    for release in fresh {
        tracing::info!(artist = %release.artist, album = %release.title, "new release for someone");
        let about = crate::notifications::About::album(Some(&release.artist), &release.title)
            .cover(Some(&release.served_cover()))
            .pick(&release.pick_id());
        tell(
            app,
            username,
            NotificationKind::NewRelease,
            format!("New from {}", release.artist),
            Some(release.title.clone()),
            "/explore",
            about,
        );
    }
    crate::explore::changed(app);
}

/// `username`'s new releases as picks, newest first.
pub(crate) fn picks(app: &AppState, username: &str) -> Vec<Pick> {
    lock(&app.watch.releases)
        .people
        .get(username)
        .map(|p| p.out.iter().map(Release::pick).collect())
        .unwrap_or_default()
}

/// One of `username`'s new releases as a pick, by pick id. Nobody else's.
pub(crate) fn pick(app: &AppState, username: &str, id: &str) -> Option<Pick> {
    lock(&app.watch.releases).people.get(username)?.out.iter().find(|r| r.answers_to(id)).map(Release::pick)
}

/// Remember `release` for `username`, for tests.
#[cfg(test)]
pub(crate) fn add_for_tests(app: &AppState, username: &str, release: Release) {
    let mut stored = lock(&app.watch.releases);
    stored.people.entry(username.to_owned()).or_default().out.push(release);
}
