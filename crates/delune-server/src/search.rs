//! Live Soulseek search: turning raw peer responses into release candidates, and
//! streaming them to clients as Server-Sent Events.
//!
//! A peer's response is a flat list of file paths. People search for *releases*, so
//! files are grouped by folder, and each folder containing audio becomes one
//! [`Candidate`]. Grouping happens per response as it arrives, so the first results
//! show up within a second or two instead of after the search times out.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use delune_core::EntityKind;
use delune_core::{
    Quality,
    api::{ApiError, Candidate, CandidateFile, SearchEvent},
};
use delune_resolve::{
    ResolveError, classify,
    query::{broader_queries, search_query},
};
use delune_soulseek::peer::{SearchResponse, SharedFile};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::AppState;
use crate::accounts::CurrentUser;

#[derive(Debug, Deserialize)]
pub struct SearchParams {
    q: String,
    /// Search for exactly what was typed, without fixing typos.
    #[serde(default)]
    exact: bool,
}

/// `GET /api/v1/search?q=…` — a stream of [`SearchEvent`]s. Closing the connection
/// cancels the search.
///
/// A pasted link is resolved first (a `resolved` event says what it points at), then
/// Soulseek is searched for its artist and title. If nothing turns up, broader searches
/// follow: without edition noise and filler words, and for links the title alone.
/// Soulseek requires every word, so store titles and typed queries often carry one
/// that shared folders don't.
///
/// Typed words that find nothing or little are then searched again with their
/// typos fixed, unless `exact`; that search's
/// `started` event carries `corrected_from`, what was typed.
#[utoipa::path(
    get,
    operation_id = "search_stream",
    path = "/api/v1/search",
    tag = "search",
    params(
        ("q" = String, Query, description = "Words or a link"),
        ("exact" = Option<bool>, Query, description = "Don't fix typos: search for exactly the words typed"),
    ),
    responses(
        (status = 200, description = "Server-sent events until the search finishes", body = delune_core::api::SearchEvent, content_type = "text/event-stream"),
        (status = 403, description = "Not allowed", body = delune_core::api::ApiError),
        (status = 503, description = "Soulseek isn't set up", body = delune_core::api::ApiError),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn stream(State(app): State<AppState>, user: CurrentUser, Query(params): Query<SearchParams>) -> Response {
    if let Some(denied) = user.refuse_unless(|p| p.search, "search") {
        return denied;
    }
    let Some(client) = app.soulseek.clone() else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "soulseek-not-configured",
            "Soulseek isn't set up. Add a Soulseek username and password to the server configuration.",
        );
    };
    let input = match classify(&params.q) {
        delune_resolve::Query::Text(q) if q.is_empty() => {
            return error(StatusCode::BAD_REQUEST, "empty-query", "Type something to search for.");
        }
        input => input,
    };

    let exact = params.exact;
    let (tx, rx) = mpsc::channel::<SearchEvent>(64);
    tokio::spawn(async move {
        let typed = match &input {
            delune_resolve::Query::Text(query) if !exact => Some(query.clone()),
            _ => None,
        };
        let (query, fallback) = match input {
            delune_resolve::Query::Text(query) => {
                let fallback = broader_queries(&query);
                (query, fallback)
            }
            delune_resolve::Query::Link(parsed) => match app.resolver.resolve(&parsed).await {
                Ok(link) => {
                    let mut fallback = broader_queries(&link.query);
                    let title_alone = (link.artist.is_some() && link.kind != EntityKind::Artist)
                        .then(|| search_query(None, &link.title))
                        .filter(|f| f.len() >= 4 && *f != link.query && !fallback.contains(f));
                    fallback.extend(title_alone);
                    let query = link.query.clone();
                    let playlist = link.kind == EntityKind::Playlist;
                    if !playlist {
                        // MusicBrainz is slow; its detail follows as a second `resolved`.
                        let (app, tx, link) = (app.clone(), tx.clone(), link.clone());
                        tokio::spawn(async move {
                            if let Some(enriched) = app.resolver.match_musicbrainz(&link).await {
                                let _ = tx.send(SearchEvent::Resolved { link: Box::new(enriched) }).await;
                            }
                        });
                    }
                    if tx.send(SearchEvent::Resolved { link: Box::new(link) }).await.is_err() {
                        return;
                    }
                    // Playlists aren't one search: clients offer to import them instead.
                    if playlist {
                        let _ = tx.send(SearchEvent::Finished { peers: 0, candidates: 0 }).await;
                        return;
                    }
                    (query, fallback)
                }
                Err(e) => {
                    let message = match e {
                        ResolveError::Unsupported(message) => message,
                        other => {
                            format!("{}. Try typing the artist and album instead.", capitalise(&other.to_string()))
                        }
                    };
                    let _ = tx.send(SearchEvent::Failed { error: ApiError::new("link-unresolved", message) }).await;
                    return;
                }
            },
        };

        // Soulseek asks every client to ignore searches for some phrases (usually at a
        // rights holder's request), so nobody would answer. Say so instead of "nothing found".
        if let Some(phrase) = client.excluded_phrase(&query) {
            let message = format!(
                "Soulseek doesn't allow searching for “{phrase}”, so nobody will answer. Look for it on Bandcamp, or buy it where the artist sells it."
            );
            let _ = tx.send(SearchEvent::Failed { error: ApiError::new("search-excluded", message) }).await;
            return;
        }
        let plain: Vec<String> = std::iter::once(query).chain(fallback).collect();
        let start = {
            let (app, client, tx) = (app.clone(), client.clone(), tx.clone());
            move |query: String, typed: Option<String>, found: Arc<AtomicU32>| {
                let (app, client, tx) = (app.clone(), client.clone(), tx.clone());
                async move { run(&app, &client, query, typed.as_deref(), &tx, &found).await }
            }
        };
        let fix = {
            let (app, client) = (app.clone(), client.clone());
            move |typed: String| {
                let (app, client) = (app.clone(), client.clone());
                async move { corrected_queries(&app, &client, &typed).await }
            }
        };
        let Some((peers, total)) = chain(plain, typed, QUIET, start, fix).await else { return };
        let _ = tx.send(SearchEvent::Finished { peers, candidates: total }).await;
    });

    let events = futures_util::stream::unfold(rx, |mut rx| async move {
        let event = rx.recv().await?;
        let sse = Event::default().json_data(&event).unwrap_or_else(|_| Event::default().data("{}"));
        Some((Ok::<_, Infallible>(sse), rx))
    });
    Sse::new(events).keep_alive(KeepAlive::default()).into_response()
}

/// A search that has found nothing for this long seldom finds much: the next, broader
/// one starts while it keeps listening. A typo or a store title then costs seconds, not
/// a whole timeout for every try.
const QUIET: Duration = Duration::from_secs(5);

/// The searches for typed words with their typos fixed: the fix, then broader forms of
/// it. `None` when nothing needs fixing or Soulseek won't search for the fix.
async fn corrected_queries(app: &AppState, client: &delune_soulseek::Client, typed: &str) -> Option<Vec<String>> {
    let fixed = crate::music::correction(app, typed).await?;
    if client.excluded_phrase(&fixed).is_some() {
        return None;
    }
    Some(std::iter::once(fixed.clone()).chain(broader_queries(&fixed)).collect())
}

/// Search `plain` in turn until one finds something; then, when they found little and
/// `typed` is set, the typo fix `fix` gives, in turn the same way. Each search starts once
/// the one before has found nothing for `quiet` (or ended), and earlier ones keep
/// listening, so their late answers still arrive. `start` runs one search, adding what it
/// finds to its counter. Returns peers and folders found once every search has ended;
/// `None` when the client went away or a search couldn't start.
async fn chain<S, SF, F, FF>(
    plain: Vec<String>,
    typed: Option<String>,
    quiet: Duration,
    start: S,
    fix: F,
) -> Option<(u32, u32)>
where
    S: Fn(String, Option<String>, Arc<AtomicU32>) -> SF,
    SF: Future<Output = Option<(u32, u32)>> + Send + 'static,
    F: Fn(String) -> FF,
    FF: Future<Output = Option<Vec<String>>> + Send + 'static,
{
    let mut running = tokio::task::JoinSet::new();
    let mut peers = 0u32;
    let (found, found_fixed) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    // The fix is looked up as soon as the first search comes up empty, so it's ready.
    let mut fixing = None;
    for query in plain {
        if found.load(Ordering::Relaxed) > 0 {
            break;
        }
        running.spawn(start(query, None, found.clone()));
        turn(&mut running, &mut peers, quiet).await?;
        if fixing.is_none()
            && found.load(Ordering::Relaxed) == 0
            && let Some(typed) = &typed
        {
            fixing = Some(tokio::spawn(fix(typed.clone())));
        }
    }
    if let Some(typed) = typed {
        // Found some, though maybe little: wait for all of it before deciding.
        if found.load(Ordering::Relaxed) > 0 {
            drain(&mut running, &mut peers).await?;
        }
        if found.load(Ordering::Relaxed) < THIN {
            let fixing = fixing.unwrap_or_else(|| tokio::spawn(fix(typed.clone())));
            for query in fixing.await.ok().flatten().unwrap_or_default() {
                if found_fixed.load(Ordering::Relaxed) > 0 {
                    break;
                }
                running.spawn(start(query, Some(typed.clone()), found_fixed.clone()));
                turn(&mut running, &mut peers, quiet).await?;
            }
        }
    }
    drain(&mut running, &mut peers).await?;
    Some((peers, found.load(Ordering::Relaxed) + found_fixed.load(Ordering::Relaxed)))
}

/// Wait until every search has ended or `quiet` has passed. `None` when one failed.
async fn turn(running: &mut tokio::task::JoinSet<Option<(u32, u32)>>, peers: &mut u32, quiet: Duration) -> Option<()> {
    let deadline = tokio::time::sleep(quiet);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            joined = running.join_next() => match joined {
                None => return Some(()),
                Some(Ok(Some((p, _)))) => *peers += p,
                Some(_) => return None,
            },
            () = &mut deadline => return Some(()),
        }
    }
}

/// Wait for every search to end. `None` when one failed.
async fn drain(running: &mut tokio::task::JoinSet<Option<(u32, u32)>>, peers: &mut u32) -> Option<()> {
    while let Some(joined) = running.join_next().await {
        *peers += joined.ok()??.0;
    }
    Some(())
}

/// Fewer folders than this is little enough that a search for the typed words with
/// their typos fixed follows.
const THIN: u32 = 3;

/// One Soulseek search, streamed. `corrected_from` is what was typed, when `query`
/// is it with typos fixed. `None` when the client went away or the search couldn't start.
async fn run(
    app: &AppState,
    client: &delune_soulseek::Client,
    query: String,
    corrected_from: Option<&str>,
    tx: &mpsc::Sender<SearchEvent>,
    found: &AtomicU32,
) -> Option<(u32, u32)> {
    let mut search = match client.search(&query).await {
        Ok(search) => search,
        Err(e) => {
            let error = ApiError::new("soulseek-unavailable", format!("Can't search right now: {e}."));
            let _ = tx.send(SearchEvent::Failed { error }).await;
            return None;
        }
    };
    let timeout_secs = u32::try_from(app.search_timeout.as_secs()).unwrap_or(u32::MAX);
    let corrected_from = corrected_from.map(str::to_owned);
    tx.send(SearchEvent::Started { query, timeout_secs, corrected_from }).await.ok()?;

    let (mut peers, mut total) = (0u32, 0u32);
    loop {
        let response = tokio::select! {
            response = search.next() => response,
            () = tx.closed() => return None,
        };
        let Some(response) = response else { break };
        peers += 1;
        let mut items = candidates(&response);
        if items.is_empty() {
            continue;
        }
        if let Some(history) = app.db.peers(&[response.username.as_str()]).remove(&response.username) {
            for item in &mut items {
                item.peer = Some(history.clone());
            }
        }
        let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
        total += count;
        found.fetch_add(count, Ordering::Relaxed);
        tx.send(SearchEvent::Candidates { items }).await.ok()?;
    }
    Some((peers, total))
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// Group one peer's files into release candidates.
#[must_use]
pub fn candidates(response: &SearchResponse) -> Vec<Candidate> {
    let mut folders: BTreeMap<&str, Vec<&SharedFile>> = BTreeMap::new();
    for file in &response.files {
        folders.entry(file.folder()).or_default().push(file);
    }

    folders
        .into_iter()
        .filter_map(|(folder, files)| {
            let entries: Vec<CandidateFile> = files
                .iter()
                .map(|f| {
                    let quality = f.quality();
                    CandidateFile {
                        path: f.path.clone(),
                        name: f.file_name().to_owned(),
                        size: f.size,
                        audio: quality.is_some(),
                        quality_label: quality.map(|q| q.to_string()),
                        quality,
                        duration_secs: f.duration_secs,
                    }
                })
                .collect();

            let audio: Vec<&CandidateFile> = entries.iter().filter(|f| f.audio).collect();
            if audio.is_empty() {
                return None;
            }
            let qualities: Vec<Quality> = audio.iter().filter_map(|f| f.quality).collect();
            let worst = qualities.iter().copied().min_by_key(Quality::rank);
            let mixed_quality = qualities.iter().any(|q| {
                q.codec != qualities[0].codec
                    || q.bit_depth != qualities[0].bit_depth
                    || q.sample_rate != qualities[0].sample_rate
            });
            let duration_secs = audio.iter().map(|f| f.duration_secs).sum::<Option<u32>>();
            let has_cover = entries.iter().any(|f| {
                std::path::Path::new(&f.name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| ["jpg", "jpeg", "png"].iter().any(|img| e.eq_ignore_ascii_case(img)))
            });
            let (title, parent) = display_names(folder);

            Some(Candidate {
                id: format!("{}\u{1f}{folder}", response.username),
                username: response.username.clone(),
                folder: folder.to_owned(),
                title,
                parent,
                audio_files: u32::try_from(audio.len()).unwrap_or(u32::MAX),
                total_bytes: entries.iter().map(|f| f.size).sum(),
                duration_secs,
                quality_label: worst.map(|q| q.to_string()),
                quality_rank: worst.map_or(0, |q| q.rank()),
                quality: worst,
                mixed_quality,
                has_cover,
                free_slot: response.free_slot,
                avg_speed: response.avg_speed,
                queue_length: response.queue_length,
                peer: None,
                files: entries,
            })
        })
        .collect()
}

/// Pick a human title for a folder. Disc sub-folders (`CD1`, `Disc 2`) take their
/// name from the album folder above them.
pub(crate) fn display_names(folder: &str) -> (String, Option<String>) {
    let segments: Vec<&str> = folder.split(['\\', '/']).filter(|s| !s.is_empty() && !s.starts_with("@@")).collect();
    let last = segments.last().copied().unwrap_or(folder);
    let parent = segments.len().checked_sub(2).map(|i| segments[i]);
    if is_disc_folder(last)
        && let Some(album) = parent
    {
        let artist = segments.len().checked_sub(3).map(|i| segments[i].to_owned());
        return (format!("{album} ({last})"), artist);
    }
    (last.to_owned(), parent.map(str::to_owned))
}

pub(crate) fn is_disc_folder(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix("cd").or_else(|| lower.strip_prefix("disc")).or_else(|| lower.strip_prefix("disk"));
    rest.is_some_and(|r| {
        let r = r.trim_start_matches([' ', '_', '-']);
        !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    type Log = Arc<std::sync::Mutex<Vec<(String, Option<String>, std::time::Instant)>>>;

    /// How long a fake search listens; much longer than the quiet spell the tests use.
    const SEARCH_MS: u64 = 1_000;

    /// A fake search that lasts `SEARCH_MS`: `finds` says how many folders each query
    /// turns up, and after how long. `"fail"` can't start.
    type Searching = std::pin::Pin<Box<dyn Future<Output = Option<(u32, u32)>> + Send>>;

    fn fake(
        log: &Log,
        finds: &'static [(&'static str, u32, u64)],
    ) -> impl Fn(String, Option<String>, Arc<AtomicU32>) -> Searching {
        let log = log.clone();
        move |query, typed, found| {
            log.lock().unwrap().push((query.clone(), typed, std::time::Instant::now()));
            let hit = finds.iter().find(|(q, _, _)| *q == query).copied();
            // Found at once: counted before the search is even polled, so a busy test
            // machine can't make it look quiet.
            if let Some((_, n, 0)) = hit {
                found.fetch_add(n, Ordering::Relaxed);
            }
            Box::pin(async move {
                if query == "fail" {
                    return None;
                }
                if let Some((_, n, after)) = hit.filter(|h| h.2 > 0) {
                    tokio::time::sleep(Duration::from_millis(after)).await;
                    found.fetch_add(n, Ordering::Relaxed);
                }
                tokio::time::sleep(Duration::from_millis(SEARCH_MS)).await;
                Some((1, hit.map_or(0, |h| h.1)))
            })
        }
    }

    fn started(log: &Log) -> Vec<(String, Option<String>)> {
        log.lock().unwrap().iter().map(|(q, t, _)| (q.clone(), t.clone())).collect()
    }

    fn no_fix(_: String) -> std::future::Ready<Option<Vec<String>>> {
        std::future::ready(None)
    }

    #[tokio::test]
    async fn a_search_that_finds_nothing_hands_over_before_it_ends() {
        let log = Log::default();
        let t0 = std::time::Instant::now();
        let plain = ["a", "b", "c", "d"].map(String::from).to_vec();
        let found = chain(plain, None, Duration::from_millis(40), fake(&log, &[("c", 2, 0)]), no_fix).await;
        // "c" found something, so "d" never starts; "a" and "b" kept listening.
        assert_eq!(found, Some((3, 2)));
        assert_eq!(started(&log), [("a".into(), None), ("b".into(), None), ("c".into(), None)]);
        let c_at = log.lock().unwrap()[2].2 - t0;
        assert!(c_at < Duration::from_millis(SEARCH_MS * 3 / 4), "the third search waited {c_at:?}");
    }

    #[tokio::test]
    async fn the_typo_fix_starts_as_soon_as_nothing_turns_up() {
        let log = Log::default();
        let t0 = std::time::Instant::now();
        let fix = |typed: String| async move {
            assert_eq!(typed, "teh beatles");
            Some(vec!["the beatles".to_owned()])
        };
        let plain = vec!["teh beatles".to_owned()];
        let found = chain(
            plain,
            Some("teh beatles".into()),
            Duration::from_millis(40),
            fake(&log, &[("the beatles", 5, 0)]),
            fix,
        )
        .await;
        assert_eq!(found, Some((2, 5)));
        assert_eq!(started(&log), [("teh beatles".into(), None), ("the beatles".into(), Some("teh beatles".into()))]);
        let fix_at = log.lock().unwrap()[1].2 - t0;
        assert!(fix_at < Duration::from_millis(SEARCH_MS * 3 / 4), "the fix waited {fix_at:?}");
    }

    #[tokio::test]
    async fn little_found_waits_for_the_whole_search_before_fixing() {
        let log = Log::default();
        let t0 = std::time::Instant::now();
        let fix = |_| async { Some(vec!["fixed".to_owned()]) };
        let plain = vec!["typed".to_owned()];
        let finds = &[("typed", 1, 0), ("fixed", 4, 0)];
        let found = chain(plain, Some("typed".into()), Duration::from_millis(40), fake(&log, finds), fix).await;
        assert_eq!(found, Some((2, 5)));
        let fix_at = log.lock().unwrap()[1].2 - t0;
        assert!(fix_at >= Duration::from_millis(SEARCH_MS), "the fix didn't wait for the search: {fix_at:?}");
    }

    #[tokio::test]
    async fn plenty_found_skips_the_fix_and_the_broader_searches() {
        let log = Log::default();
        let fix = |_: String| async { panic!("no fix needed") };
        let plain = ["typed", "broader"].map(String::from).to_vec();
        let found =
            chain(plain, Some("typed".into()), Duration::from_millis(40), fake(&log, &[("typed", THIN, 0)]), fix).await;
        assert_eq!(found, Some((1, THIN)));
        assert_eq!(started(&log), [("typed".into(), None)]);
    }

    #[tokio::test]
    async fn a_search_that_cant_start_ends_the_chain() {
        let log = Log::default();
        let plain = ["a", "fail", "c"].map(String::from).to_vec();
        let found = chain(plain, None, Duration::from_millis(40), fake(&log, &[]), no_fix).await;
        assert_eq!(found, None);
        assert_eq!(started(&log).len(), 2);
    }

    fn file(path: &str, size: u64, depth: Option<u32>, rate: Option<u32>, duration: Option<u32>) -> SharedFile {
        SharedFile {
            path: path.into(),
            size,
            extension: path.rsplit('.').next().unwrap().into(),
            bitrate_kbps: None,
            duration_secs: duration,
            vbr: false,
            sample_rate: rate,
            bit_depth: depth,
        }
    }

    fn response(files: Vec<SharedFile>) -> SearchResponse {
        SearchResponse {
            username: "moon".into(),
            token: 1,
            files,
            free_slot: true,
            avg_speed: 1_000_000,
            queue_length: 2,
            private_files: vec![],
        }
    }

    #[test]
    fn groups_by_folder_and_skips_folders_without_audio() {
        let r = response(vec![
            file(r"@@moon\Music\Radiohead\OK Computer\01 - Airbag.flac", 30, Some(16), Some(44_100), Some(284)),
            file(
                r"@@moon\Music\Radiohead\OK Computer\02 - Paranoid Android.flac",
                60,
                Some(16),
                Some(44_100),
                Some(386),
            ),
            file(r"@@moon\Music\Radiohead\OK Computer\cover.jpg", 1, None, None, None),
            file(r"@@moon\Music\Radiohead\Scans\booklet.png", 5, None, None, None),
        ]);
        let found = candidates(&r);
        assert_eq!(found.len(), 1);
        let c = &found[0];
        assert_eq!(c.title, "OK Computer");
        assert_eq!(c.parent.as_deref(), Some("Radiohead"));
        assert_eq!(c.audio_files, 2);
        assert_eq!(c.files.len(), 3);
        assert_eq!(c.total_bytes, 91);
        assert_eq!(c.duration_secs, Some(670));
        assert_eq!(c.quality_label.as_deref(), Some("FLAC 16/44.1"));
        assert!(c.has_cover);
        assert!(!c.mixed_quality);
    }

    #[test]
    fn reports_worst_quality_and_mixed_flag() {
        let r = response(vec![
            file(r"@@moon\Album\01.flac", 1, Some(24), Some(96_000), None),
            file(r"@@moon\Album\02.flac", 1, Some(16), Some(44_100), None),
        ]);
        let c = &candidates(&r)[0];
        assert_eq!(c.quality_label.as_deref(), Some("FLAC 16/44.1"));
        assert!(c.mixed_quality);
        assert_eq!(c.duration_secs, None, "unknown durations don't add up to a total");
    }

    #[test]
    fn disc_folders_use_the_album_name() {
        assert_eq!(
            display_names(r"@@moon\Music\Pink Floyd\The Wall\CD 2"),
            ("The Wall (CD 2)".to_owned(), Some("Pink Floyd".to_owned()))
        );
        assert_eq!(display_names(r"@@moon\Disc1"), ("Disc1".to_owned(), None));
        assert!(!is_disc_folder("CDs"));
        assert!(is_disc_folder("disk_03"));
    }
}
