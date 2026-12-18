//! Free, legal lossless copies of albums from outside Soulseek, for album hunts that
//! found no complete FLAC there.
//!
//! Two places are looked at. The Internet Archive's netlabel and Live Music Archive
//! collections, which delune fetches from only when someone taps Get. And Bandcamp
//! albums that are free or name-your-price, which are only ever opened on Bandcamp:
//! its terms don't allow fetching them for someone.
//!
//! An album is offered only when every track of the hunt's tracklist is there in
//! FLAC. Nothing downloads on its own, and there is no setting that would make it.
//! What's fetched goes through the hunt's album check and waits in Review.
//!
//! The Internet Archive asks automated clients to say who they are and to slow
//! down when told to (<https://archive.org/developers/bots.html>): requests carry
//! a descriptive User-Agent, go one at a time a second apart, and wait out a 429.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use delune_core::api::{FreeOffer, FreeSource};
use delune_core::{Codec, Quality};
use delune_library::album_check::{self, ExpectedTrack, OfferedTrack};
use serde_json::Value;

/// Who delune is, for the Internet Archive. No one's details, just the program.
const USER_AGENT: &str =
    concat!("delune/", env!("CARGO_PKG_VERSION"), " (self-hosted music library; +https://github.com/PndaMan/delune)");
const ARCHIVE: &str = "https://archive.org";
/// The least time between two requests to the Internet Archive.
const GAP: Duration = Duration::from_secs(1);
/// How often one hunt's album is looked for again.
const LOOK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
/// Times a request is tried when the Internet Archive says to slow down.
const TRIES: u32 = 4;
/// The longest a "slow down" is waited out.
const LONGEST_WAIT: Duration = Duration::from_secs(5 * 60);
/// Items looked into per search.
const ITEMS: usize = 3;
/// The most one album may download.
const MAX_ALBUM: u64 = 20 << 30;
/// How alike names must be to be the same despite punctuation or a typo.
const SAME_NAME: f32 = 0.9;

/// The Internet Archive client and which hunts were looked for when.
#[derive(Debug)]
pub struct FreeSources {
    http: reqwest::Client,
    archive: String,
    /// When the Internet Archive was last asked.
    last: tokio::sync::Mutex<Option<Instant>>,
    pub(crate) looked: Mutex<HashMap<String, Instant>>,
}

impl Default for FreeSources {
    fn default() -> Self {
        Self::with_archive(ARCHIVE)
    }
}

impl FreeSources {
    /// Talk to `base` instead of archive.org (tests use a local stand-in).
    #[must_use]
    pub fn with_archive(base: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_default();
        Self {
            http,
            archive: base.trim_end_matches('/').to_owned(),
            last: tokio::sync::Mutex::default(),
            looked: Mutex::default(),
        }
    }

    /// Whether hunt `id` is due a look, marking it looked at now when it is.
    pub(crate) fn due(&self, id: &str) -> bool {
        let mut looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        if looked.get(id).is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return false;
        }
        if looked.len() > 2000 {
            looked.retain(|_, at| at.elapsed() < LOOK_EVERY);
        }
        looked.insert(id.to_owned(), Instant::now());
        true
    }

    /// An item's page.
    #[must_use]
    pub fn item_page(&self, identifier: &str) -> String {
        format!("{}/details/{identifier}", self.archive)
    }

    /// The item an offer's page is for, if it's one of this archive's.
    #[must_use]
    pub fn item_of(&self, page: &str) -> Option<String> {
        let id = page.strip_prefix(&format!("{}/details/", self.archive))?;
        valid_identifier(id).then(|| id.to_owned())
    }

    /// Wait for this request's turn: one at a time, [`GAP`] apart.
    async fn turn(&self) -> tokio::sync::MutexGuard<'_, Option<Instant>> {
        let mut last = self.last.lock().await;
        if let Some(wait) = last.and_then(|at| GAP.checked_sub(at.elapsed())) {
            tokio::time::sleep(wait).await;
        }
        *last = Some(Instant::now());
        last
    }

    /// GET `url`, waiting out "slow down" answers.
    async fn send(&self, url: reqwest::Url) -> Result<reqwest::Response, String> {
        for attempt in 0..TRIES {
            let response = {
                let _turn = self.turn().await;
                self.http.get(url.clone()).send().await.map_err(|e| e.without_url().to_string())?
            };
            let status = response.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                let wait = retry_after(&response).unwrap_or(Duration::from_secs(5 << attempt)).min(LONGEST_WAIT);
                tracing::info!(?wait, "the Internet Archive asked delune to slow down");
                tokio::time::sleep(wait).await;
                continue;
            }
            return response.error_for_status().map_err(|e| e.without_url().to_string());
        }
        Err("The Internet Archive is busy.".to_owned())
    }

    async fn json(&self, url: reqwest::Url) -> Result<Value, String> {
        self.send(url).await?.json().await.map_err(|e| e.without_url().to_string())
    }

    fn url(&self, path: &[&str]) -> Result<reqwest::Url, String> {
        let mut url = reqwest::Url::parse(&self.archive).map_err(|e| e.to_string())?;
        url.path_segments_mut().map_err(|()| "not a base address".to_owned())?.extend(path);
        Ok(url)
    }

    /// Items that might be the album: their identifiers, best guesses first.
    async fn search(&self, artist: &str, album: &str) -> Result<Vec<String>, String> {
        let mut url = self.url(&["advancedsearch.php"])?;
        url.query_pairs_mut()
            .append_pair("q", &search_query(artist, album))
            .append_pair("fl[]", "identifier")
            .append_pair("fl[]", "title")
            .append_pair("fl[]", "creator")
            .append_pair("rows", "20")
            .append_pair("output", "json");
        let found = self.json(url).await?;
        let docs = found.pointer("/response/docs").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(docs
            .iter()
            .filter(|doc| {
                let title = doc.get("title").and_then(Value::as_str).unwrap_or_default();
                creators(doc).iter().any(|creator| same_release(creator, title, artist, album))
            })
            .filter_map(|doc| doc.get("identifier").and_then(Value::as_str))
            .filter(|id| valid_identifier(id))
            .map(str::to_owned)
            .take(ITEMS)
            .collect())
    }

    /// An item's FLAC files.
    async fn flac_files(&self, identifier: &str) -> Result<Vec<ArchiveFile>, String> {
        let metadata = self.json(self.url(&["metadata", identifier])?).await?;
        Ok(flac_files(&metadata))
    }

    /// The Internet Archive item with every track of the album in FLAC, if there is one.
    pub(crate) async fn find_archive(
        &self,
        artist: &str,
        album: &str,
        expected: &[ExpectedTrack],
    ) -> Result<Option<String>, String> {
        if expected.is_empty() {
            return Ok(None);
        }
        for identifier in self.search(artist, album).await? {
            if whole_album(expected, &self.flac_files(&identifier).await?) {
                return Ok(Some(identifier));
            }
        }
        Ok(None)
    }

    /// Download an item's FLAC files into `staging`, once its files are checked again
    /// to be the whole album.
    pub(crate) async fn fetch_archive(
        &self,
        identifier: &str,
        expected: &[ExpectedTrack],
        staging: &Path,
    ) -> Result<(), String> {
        let files = self.flac_files(identifier).await.map_err(|_| "Couldn't reach the Internet Archive.".to_owned())?;
        if !whole_album(expected, &files) {
            return Err("The Internet Archive no longer has the whole album.".to_owned());
        }
        tokio::fs::create_dir_all(staging)
            .await
            .map_err(|e| format!("Couldn't make a folder to download into: {e}"))?;
        let mut total: u64 = 0;
        for file in &files {
            let Some(name) = Path::new(&file.name).file_name() else { continue };
            let mut path = vec!["download", identifier];
            path.extend(file.name.split('/'));
            let mut response = self.send(self.url(&path)?).await.map_err(|_| "The download was cut off.".to_owned())?;
            let target = staging.join(name);
            let mut out = std::fs::File::create(&target).map_err(|e| format!("Couldn't save the download: {e}"))?;
            while let Some(chunk) = response.chunk().await.map_err(|_| "The download was cut off.".to_owned())? {
                total += chunk.len() as u64;
                if total > MAX_ALBUM {
                    return Err("That download is far bigger than an album should be.".to_owned());
                }
                out.write_all(&chunk).map_err(|e| format!("Couldn't save the download: {e}"))?;
            }
        }
        Ok(())
    }
}

/// How long a 429 says to wait, in seconds.
fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let value = response.headers().get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    value.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// Words for an Internet Archive search, without anything its query language reads.
fn quoted(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Netlabel releases and Live Music Archive recordings with FLAC by the artist and
/// named like the album. Other collections hold uploads nobody checked the rights to.
fn search_query(artist: &str, album: &str) -> String {
    format!(
        r#"(collection:netlabels OR collection:etree) AND format:Flac AND creator:("{}") AND title:("{}")"#,
        quoted(artist),
        quoted(album)
    )
}

fn creators(doc: &Value) -> Vec<String> {
    match doc.get("creator") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// Whether an item by `creator` called `title` is `album` by `artist`. Netlabels
/// often title items "Artist - Album".
fn same_release(creator: &str, title: &str, artist: &str, album: &str) -> bool {
    use delune_core::text::similarity;
    if similarity(creator, artist) < SAME_NAME {
        return false;
    }
    let wanted = delune_resolve::query::strip_edition(album);
    let plain = |t: &str| similarity(&delune_resolve::query::strip_edition(t), &wanted) >= SAME_NAME;
    plain(title)
        || [" - ", " – ", " — ", ": "].iter().any(|sep| {
            title.split_once(sep).is_some_and(|(who, what)| similarity(who, artist) >= SAME_NAME && plain(what))
        })
}

/// Internet Archive identifiers: letters, digits, `.`, `-` and `_`.
fn valid_identifier(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// One FLAC file of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ArchiveFile {
    /// Its path within the item.
    name: String,
    title: Option<String>,
    track: Option<u32>,
    duration_secs: Option<u32>,
}

/// The FLAC files an item's metadata lists, leaving out any whose path isn't plain.
fn flac_files(metadata: &Value) -> Vec<ArchiveFile> {
    let files = metadata.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
    files
        .iter()
        .filter(|f| f.get("format").and_then(Value::as_str).is_some_and(|format| format.ends_with("Flac")))
        .filter_map(|f| {
            let name = f.get("name").and_then(Value::as_str)?;
            let plain =
                !name.starts_with('/') && name.split('/').all(|part| !part.is_empty() && part != "." && part != "..");
            let text = |key: &str| f.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
            plain.then(|| ArchiveFile {
                name: name.to_owned(),
                title: text("title").map(str::to_owned),
                track: text("track").and_then(|t| t.split('/').next()?.trim().parse().ok()),
                duration_secs: text("length").and_then(seconds),
            })
        })
        .collect()
}

/// "245.32" or "4:05" as seconds.
fn seconds(length: &str) -> Option<u32> {
    let total = if let Some((m, s)) = length.split_once(':') {
        m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?
    } else {
        length.parse::<f64>().ok()?
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a song's length")]
    (total.is_finite() && total > 0.0).then(|| total.round() as u32)
}

/// Whether the files hold every track of the album, the right lengths.
fn whole_album(expected: &[ExpectedTrack], files: &[ArchiveFile]) -> bool {
    let flac = Quality::lossless(Codec::Flac, 16, 44_100);
    let offered: Vec<OfferedTrack> = files
        .iter()
        .map(|f| {
            let mut track = OfferedTrack::from_file_name(
                Path::new(&f.name).file_name().and_then(|n| n.to_str()).unwrap_or(&f.name),
                f.duration_secs,
                Some(flac),
            );
            if let Some(title) = &f.title {
                track.title.clone_from(title);
            }
            track.number = f.track.or(track.number);
            track
        })
        .collect();
    !expected.is_empty() && album_check::assess(expected, &offered).complete()
}

/// Whether a Bandcamp album can be had for nothing: free, or name-your-price from 0.
#[must_use]
pub fn free_on_bandcamp(price: Option<f64>, name_your_price: bool) -> bool {
    price.map_or(name_your_price, |p| p <= 0.0)
}

/// Whether Bandcamp's tracklist is the whole album.
fn bandcamp_whole(expected: &[ExpectedTrack], titles: &[String]) -> bool {
    let offered: Vec<OfferedTrack> = (1..)
        .zip(titles)
        .map(|(number, title)| OfferedTrack {
            title: title.clone(),
            number: Some(number),
            disc: None,
            duration_secs: None,
            quality: None,
        })
        .collect();
    !expected.is_empty() && album_check::assess(expected, &offered).complete()
}

/// The source's name, as people know it.
#[must_use]
pub const fn source_name(source: FreeSource) -> &'static str {
    match source {
        FreeSource::InternetArchive => "Internet Archive",
        FreeSource::Bandcamp => "Bandcamp",
    }
}

/// An album to look for free: who made it, its title, and the tracklist (from
/// Deezer) every track of which a free copy must hold. Hunts use this now; a
/// playlist's missing albums can too.
#[derive(Debug, Clone, Copy)]
pub struct FreeAlbum<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub tracks: &'a [ExpectedTrack],
}

/// Look for `album` at the free sources not in `declined`: the Internet Archive
/// first, since delune can fetch from it, then Bandcamp. Only looks; never fetches.
pub async fn look(app: &crate::AppState, album: FreeAlbum<'_>, declined: &[FreeSource]) -> Option<FreeOffer> {
    let found_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if !declined.contains(&FreeSource::InternetArchive) {
        match app.free.find_archive(album.artist, album.title, album.tracks).await {
            Ok(Some(identifier)) => {
                return Some(FreeOffer {
                    source: FreeSource::InternetArchive,
                    url: app.free.item_page(&identifier),
                    found_at,
                });
            }
            Ok(None) => {}
            Err(e) => tracing::info!(album = %album.title, error = %e, "couldn't look on the Internet Archive"),
        }
    }
    if !declined.contains(&FreeSource::Bandcamp)
        && let Ok(Some(detail)) = app.bandcamp.find(album.artist, album.title).await
        && free_on_bandcamp(detail.price, detail.name_your_price)
        && bandcamp_whole(album.tracks, &detail.track_titles)
    {
        return Some(FreeOffer { source: FreeSource::Bandcamp, url: detail.url, found_at });
    }
    None
}

/// Why an offer can't be got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotFetchable {
    /// Only opened on its own page (Bandcamp).
    OpenItThere,
    /// Not an offer delune made.
    Unknown,
}

/// Start getting `offer` for `album` on someone's say-so: a download job whose
/// files, once fetched, go through the album check to Review. `hunt` ties the job
/// to an album hunt, which then checks and speaks for it.
pub fn get(
    app: &crate::AppState,
    offer: &FreeOffer,
    album: FreeAlbum<'_>,
    requested_by: &str,
    hunt: Option<&str>,
) -> Result<delune_core::api::DownloadJob, NotFetchable> {
    if offer.source != FreeSource::InternetArchive {
        return Err(NotFetchable::OpenItThere);
    }
    let identifier = app.free.item_of(&offer.url).ok_or(NotFetchable::Unknown)?;
    let source = source_name(offer.source);
    let (job, cancelled) = crate::downloads::begin_fetch(
        app,
        source,
        album.title,
        Some(album.artist),
        requested_by,
        hunt.map(str::to_owned),
    );
    let staging = crate::downloads::staging_dir(&app.data_dir, &job.id);
    let tracks = album.tracks.to_vec();
    let (worker, job_id) = (app.clone(), job.id.clone());
    tokio::spawn(async move {
        let work = worker.free.fetch_archive(&identifier, &tracks, &staging);
        crate::downloads::run_external(&worker, &job_id, cancelled, work).await;
    });
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(titles: &[(&str, u32)]) -> Vec<ExpectedTrack> {
        (1..)
            .zip(titles)
            .map(|(position, (title, secs))| ExpectedTrack {
                disc: 1,
                position,
                title: (*title).to_owned(),
                duration_secs: Some(*secs),
            })
            .collect()
    }

    #[test]
    fn searches_only_checked_collections_and_quotes_safely() {
        let q = search_query("Kite \"Theory\"", "Sea:board (Deluxe) OR *");
        assert!(q.starts_with("(collection:netlabels OR collection:etree) AND format:Flac AND "));
        assert!(q.ends_with(r#"creator:("Kite Theory") AND title:("Sea board Deluxe OR")"#), "{q}");
    }

    #[test]
    fn matches_the_album_by_its_artist_only() {
        assert!(same_release("Kite Theory", "Seaboard", "Kite Theory", "Seaboard"));
        assert!(same_release("Kite Theory", "Kite Theory - Seaboard", "Kite Theory", "Seaboard"));
        assert!(same_release("Sigur Rós", "Ágætis byrjun", "Sigur Ros", "Agaetis Byrjun"));
        assert!(!same_release("Kite Theory", "Seaboard Live", "Kite Theory", "Seaboard"));
        assert!(!same_release("Someone Else", "Seaboard", "Kite Theory", "Seaboard"));
        assert!(!same_release("Kite Theory", "Seaboard Part 2", "Kite Theory", "Seaboard Part 1"));
    }

    #[test]
    fn only_plain_flac_paths_count() {
        let metadata = serde_json::json!({"files": [
            {"name": "01 Tide.flac", "format": "Flac", "title": "Tide", "track": "1/2", "length": "201.4"},
            {"name": "disc/02 Hymn.flac", "format": "24bit Flac", "length": "3:05"},
            {"name": "01 Tide.mp3", "format": "VBR MP3"},
            {"name": "../escape.flac", "format": "Flac"},
            {"name": "/etc/passwd.flac", "format": "Flac"},
        ]});
        let files = flac_files(&metadata);
        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0],
            ArchiveFile {
                name: "01 Tide.flac".into(),
                title: Some("Tide".into()),
                track: Some(1),
                duration_secs: Some(201)
            }
        );
        assert_eq!(files[1].duration_secs, Some(185));
        assert!(valid_identifier("netlabel_kt-001.v2"));
        assert!(!valid_identifier("../x") && !valid_identifier("a/b") && !valid_identifier(""));
    }

    #[test]
    fn every_track_must_be_there() {
        let album = tracks(&[("Tide", 201), ("Hymn", 185)]);
        let file =
            |name: &str, secs| ArchiveFile { name: name.into(), title: None, track: None, duration_secs: Some(secs) };
        assert!(whole_album(&album, &[file("01 Tide.flac", 201), file("02 Hymn.flac", 186)]));
        assert!(!whole_album(&album, &[file("01 Tide.flac", 201)]), "one missing");
        assert!(!whole_album(&album, &[file("01 Tide.flac", 201), file("02 Hymn.flac", 40)]), "a cut-off file");
        assert!(!whole_album(&[], &[file("01 Tide.flac", 201)]), "no tracklist, no offer");
    }

    #[test]
    fn bandcamp_counts_only_when_free_and_whole() {
        assert!(free_on_bandcamp(Some(0.0), true));
        assert!(free_on_bandcamp(Some(0.0), false));
        assert!(free_on_bandcamp(None, true));
        assert!(!free_on_bandcamp(Some(1.0), true), "a minimum above nothing isn't free");
        assert!(!free_on_bandcamp(None, false), "no price known");
        let album = tracks(&[("Tide", 201), ("Hymn", 185)]);
        assert!(bandcamp_whole(&album, &["Tide".into(), "Hymn".into()]));
        assert!(!bandcamp_whole(&album, &["Tide".into()]));
    }
}
