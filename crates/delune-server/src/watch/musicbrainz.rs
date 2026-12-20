//! New releases on MusicBrainz, which lists what Deezer never will: indie and
//! Bandcamp-only albums, and things put in by fans the day they come out.
//!
//! Requests go through Explore's MusicBrainz client, so they share its User-Agent
//! (`delune/<version>` and the project's address, nothing about anyone) and its pace of
//! one a second. On top of that, Out now keeps its own gap and a daily allowance, so a
//! server with many people can't spend MusicBrainz's goodwill on one feature. Answers are
//! kept for half a day in the database, shared by everyone watching the same artist.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::releases::{Release, in_window};
use super::{lock, now};
use crate::AppState;

/// Out now's own gap between MusicBrainz requests.
const GAP: Duration = Duration::from_secs(1);
/// MusicBrainz requests Out now makes a day, at most.
const PER_DAY: u32 = 3_000;
/// An artist's releases are asked for again after this.
const KEEP: u64 = 12 * 60 * 60;
/// Release groups asked for per artist.
const LIMIT: &str = "25";
/// Secondary types that aren't a new record by the artist.
const NOT_NEW: &[&str] =
    &["compilation", "spokenword", "interview", "audiobook", "audio drama", "dj-mix", "field recording"];

/// The day's allowance is spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spent;

#[derive(Debug)]
struct Turns {
    /// Days since 1970, and requests made that day.
    day: u64,
    spent: u32,
    /// When the next request may go.
    next: Option<Instant>,
}

/// Keeps requests at least `gap` apart, and at most `per_day` a day.
#[derive(Debug)]
pub(crate) struct Limiter {
    gap: Duration,
    per_day: u32,
    turns: Mutex<Turns>,
}

impl Limiter {
    pub(crate) const fn new(gap: Duration, per_day: u32) -> Self {
        Self { gap, per_day, turns: Mutex::new(Turns { day: 0, spent: 0, next: None }) }
    }

    /// Book the next turn at `at` (Unix seconds `unix`): how long to wait for it, or
    /// [`Spent`] when today's allowance is gone. Booking counts, so callers that wait
    /// keep their place in line.
    pub(crate) fn book(&self, unix: u64, at: Instant) -> Result<Duration, Spent> {
        let mut turns = lock(&self.turns);
        let today = unix / 86_400;
        if turns.day != today {
            turns.day = today;
            turns.spent = 0;
        }
        if turns.spent >= self.per_day {
            return Err(Spent);
        }
        turns.spent += 1;
        let start = turns.next.filter(|n| *n > at).unwrap_or(at);
        turns.next = Some(start + self.gap);
        Ok(start - at)
    }

    /// Wait for a turn, or [`Spent`].
    pub(crate) async fn turn(&self) -> Result<(), Spent> {
        let wait = self.book(now(), Instant::now())?;
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
        Ok(())
    }
}

static LIMITER: LazyLock<Limiter> =
    LazyLock::new(|| Limiter::new(if cfg!(test) { Duration::ZERO } else { GAP }, PER_DAY));

/// Whether `id` is shaped like a MusicBrainz id, so it's safe in a search.
pub(crate) fn is_mbid(id: &str) -> bool {
    id.len() == 36
        && id
            .chars()
            .enumerate()
            .all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// The search for an artist's albums and EPs first out on or after `since` (`2026-11-20`).
pub(crate) fn query(mbid: &str, since: &str) -> String {
    format!("arid:{mbid} AND firstreleasedate:[{since} TO *] AND (primarytype:album OR primarytype:ep)")
}

/// The release groups in a search answer that are new records by `mbid`: albums and EPs
/// without a secondary type like compilation, credited to that artist. Newest first.
pub(crate) fn read(found: &Value, artist: &str, mbid: &str) -> Vec<Release> {
    let Some(groups) = found.get("release-groups").and_then(Value::as_array) else { return Vec::new() };
    let mut out: Vec<Release> = groups
        .iter()
        .filter_map(|g| {
            let id = g.get("id").and_then(Value::as_str).filter(|id| is_mbid(id))?;
            let kind = g.get("primary-type").and_then(Value::as_str)?.to_lowercase();
            if !matches!(kind.as_str(), "album" | "ep") {
                return None;
            }
            let extra = g.get("secondary-types").and_then(Value::as_array);
            if extra.is_some_and(|types| {
                types.iter().filter_map(Value::as_str).any(|t| NOT_NEW.contains(&t.to_lowercase().as_str()))
            }) {
                return None;
            }
            let credits = g.get("artist-credit").and_then(Value::as_array)?;
            if !credits.iter().any(|c| c.pointer("/artist/id").and_then(Value::as_str) == Some(mbid)) {
                return None;
            }
            let credited: String = credits
                .iter()
                .map(|c| {
                    let name = c.get("name").and_then(Value::as_str).unwrap_or_default();
                    let join = c.get("joinphrase").and_then(Value::as_str).unwrap_or_default();
                    format!("{name}{join}")
                })
                .collect();
            let date = g.get("first-release-date").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
            let title = g.get("title").and_then(Value::as_str)?.trim().to_owned();
            if title.is_empty() || date.len() < 4 {
                return None;
            }
            Some(Release {
                deezer_id: None,
                mbid: Some(id.to_owned()),
                artist: if credited.trim().is_empty() { artist.to_owned() } else { credited.trim().to_owned() },
                title,
                date,
                cover: None,
            })
        })
        .collect();
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

/// `artist`'s albums and EPs out lately on MusicBrainz, newest first. `None` when
/// MusicBrainz couldn't be asked (or today's allowance is spent); empty when it doesn't
/// know the artist.
pub(crate) async fn recent(app: &AppState, artist: &str, today: u64) -> Option<Vec<Release>> {
    let name_key = format!("mb-artist:{}", crate::artwork::normalize(artist));
    if app.db.looked_up::<Option<String>>(&name_key, crate::explore::sources::KEEP_FOR).is_none() {
        LIMITER.turn().await.ok()?;
    }
    let mbid = crate::explore::sources::musicbrainz_artist(app, artist).await.ok()?;
    let Some(mbid) = mbid.filter(|id| is_mbid(id)) else { return Some(Vec::new()) };

    let key = format!("mb-new:{mbid}");
    let found = if let Some(found) = app.db.looked_up::<Vec<Release>>(&key, KEEP) {
        found
    } else {
        LIMITER.turn().await.ok()?;
        let since = super::releases::window_start(today);
        let answer = app
            .explore
            .services
            .musicbrainz_json(
                "/ws/2/release-group",
                &[("query", &query(&mbid, &since)), ("fmt", "json"), ("limit", LIMIT)],
            )
            .await
            .ok()?;
        let found = read(&answer, artist, &mbid);
        app.db.remember_lookup(&key, &found);
        found
    };
    Some(found.into_iter().filter(|r| in_window(&r.date, today)).collect())
}
