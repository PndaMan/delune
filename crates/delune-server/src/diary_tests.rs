//! The diary over HTTP against a stand-in Navidrome that tells people apart by how
//! they sign in: nobody reads or rates as anyone else, suggestions are only offered,
//! and file ratings are filled in but never replaced.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Query;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use delune_core::api::{Diary, DiaryAlbum, DiaryEntry, DiarySource, NotificationKind, RatingConflict};
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::AudioFile as _;
use lofty::flac::FlacFile;
use lofty::ogg::tag::VorbisComments;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::*;
use crate::accounts::Accounts;

const SAM_KEY: &str = "nds_0123456789abcdefghijKL";

/// What the stand-in knows: ratings per person, and every rating it was sent.
#[derive(Debug, Default)]
struct Navidrome {
    /// (person, id) to stars.
    ratings: BTreeMap<(String, String), u8>,
    /// (person, id, stars), in order.
    set: Vec<(String, String, u8)>,
    /// When each song was last played, for everyone.
    played: Option<String>,
}

type Shared = Arc<Mutex<Navidrome>>;

fn param<'a>(q: &'a [(String, String)], key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Who signed in: delune's own account by password, Sam by his key. Anything else
/// is refused, as Navidrome would.
fn who(q: &[(String, String)]) -> Option<String> {
    match (param(q, "apiKey"), param(q, "u")) {
        (Some(SAM_KEY), None) => Some("sam".into()),
        (None, Some("ada")) => Some("ada".into()),
        _ => None,
    }
}

fn subsonic(body: &Value) -> axum::Json<Value> {
    let mut envelope = json!({ "status": "ok", "version": "1.16.1", "type": "navidrome", "openSubsonic": true });
    for (k, v) in body.as_object().unwrap() {
        envelope[k] = v.clone();
    }
    axum::Json(json!({ "subsonic-response": envelope }))
}

fn failed(code: u32) -> axum::Json<Value> {
    axum::Json(
        json!({ "subsonic-response": { "status": "failed", "version": "1.16.1", "error": { "code": code, "message": "no" } } }),
    )
}

const SONGS: [(&str, &str, u32); 4] =
    [("s1", "Archangel", 1), ("s2", "Near Dark", 2), ("s3", "Ghost Hardware", 3), ("s4", "Endorphin", 4)];

fn song(nd: &Navidrome, person: &str, (id, title, track): (&str, &str, u32)) -> Value {
    json!({ "id": id, "title": title, "track": track, "discNumber": 1, "album": "Untrue", "artist": "Burial",
            "albumId": "al-untrue", "coverArt": "al-untrue",
            "userRating": nd.ratings.get(&(person.to_owned(), id.to_owned())),
            "played": nd.played })
}

async fn stand_in() -> (String, Shared) {
    let shared: Shared = Arc::default();
    let (albums, songs, rates, search, lists) =
        (shared.clone(), shared.clone(), shared.clone(), shared.clone(), shared.clone());
    let router = axum::Router::new()
        .route("/rest/ping", get(|| async { subsonic(&json!({})) }))
        .route("/rest/getScanStatus", get(|| async { subsonic(&json!({ "scanStatus": { "scanning": false } })) }))
        .route(
            "/rest/getAlbum",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let Some(person) = who(&q) else { return failed(40) };
                if param(&q, "id") != Some("al-untrue") {
                    return failed(70);
                }
                let nd = albums.lock().unwrap();
                let songs: Vec<Value> = SONGS.iter().map(|s| song(&nd, &person, *s)).collect();
                subsonic(&json!({ "album": { "id": "al-untrue", "name": "Untrue", "artist": "Burial", "year": 2007,
                    "coverArt": "al-untrue", "userRating": nd.ratings.get(&(person, "al-untrue".to_owned())), "song": songs } }))
            }),
        )
        .route(
            "/rest/getSong",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let Some(person) = who(&q) else { return failed(40) };
                let nd = songs.lock().unwrap();
                match SONGS.iter().find(|s| Some(s.0) == param(&q, "id")) {
                    Some(s) => subsonic(&json!({ "song": song(&nd, &person, *s) })),
                    None => failed(70),
                }
            }),
        )
        .route(
            "/rest/setRating",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let Some(person) = who(&q) else { return failed(40) };
                let id = param(&q, "id").unwrap_or_default().to_owned();
                let stars: u8 = param(&q, "rating").and_then(|r| r.parse().ok()).unwrap_or(0);
                let mut nd = rates.lock().unwrap();
                nd.ratings.insert((person.clone(), id.clone()), stars);
                nd.set.push((person, id, stars));
                subsonic(&json!({}))
            }),
        )
        .route(
            "/rest/search3",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                let Some(person) = who(&q) else { return failed(40) };
                let nd = search.lock().unwrap();
                if param(&q, "query") == Some("") {
                    let first = param(&q, "songOffset").unwrap_or("0") == "0";
                    let songs: Vec<Value> =
                        if first { SONGS.iter().map(|s| song(&nd, &person, *s)).collect() } else { Vec::new() };
                    return subsonic(&json!({ "searchResult3": { "song": songs } }));
                }
                subsonic(&json!({ "searchResult3": { "album": [{ "id": "al-untrue", "name": "Untrue", "artist": "Burial" }] } }))
            }),
        )
        .route(
            "/rest/getAlbumList2",
            get(move |Query(q): Query<Vec<(String, String)>>| async move {
                if who(&q).is_none() {
                    return failed(40);
                }
                let nd = lists.lock().unwrap();
                subsonic(&json!({ "albumList2": { "album": [
                    { "id": "al-untrue", "name": "Untrue", "artist": "Burial", "played": nd.played }
                ] } }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, shared)
}

struct World {
    app: AppState,
    router: axum::Router,
    nd: Shared,
    /// The library owner: delune's own Navidrome account.
    ada: String,
    /// Has a Navidrome key.
    sam: String,
    /// Signed in, but delune has no way to his ratings.
    tom: String,
    library: PathBuf,
    _dir: tempfile::TempDir,
}

async fn world() -> World {
    let (url, nd) = stand_in().await;
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("music");
    std::fs::create_dir_all(&library).unwrap();
    let credentials = delune_navidrome::Credentials { username: "ada".into(), password: "x".into() };
    let accounts = Arc::new(Accounts::in_memory(Some(url.clone())));
    let app = AppState {
        navidrome: Some(delune_navidrome::Client::new(&url, credentials).unwrap()),
        navidrome_account: Some((url, "ada".into())),
        accounts: accounts.clone(),
        library: Arc::new(crate::review::LibrarySettings {
            library_dir: Some(library.clone()),
            ..crate::review::LibrarySettings::default()
        }),
        ..AppState::default()
    };
    app.navidrome_keys.set("sam", "p1", SAM_KEY);
    let (ada, _) = accounts.signed_in("ada", true);
    let (sam, _) = accounts.signed_in("sam", false);
    let (tom, _) = accounts.signed_in("tom", false);
    World { router: crate::router(app.clone()), app, nd, ada, sam, tom, library, _dir: dir }
}

impl World {
    async fn call(&self, method: &str, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    fn rate(&self, person: &str, id: &str, stars: u8) {
        self.nd.lock().unwrap().ratings.insert((person.into(), id.into()), stars);
    }

    fn sent(&self) -> Vec<(String, String, u8)> {
        self.nd.lock().unwrap().set.clone()
    }
}

#[tokio::test]
async fn everyone_rates_as_themselves_and_nobody_else() {
    let w = world().await;
    let (status, _) =
        w.call("PUT", "/api/v1/diary/albums/al-untrue/rating", &w.sam, Some(json!({ "rating": 4 }))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = w.call("PUT", "/api/v1/diary/songs/s1/rating", &w.ada, Some(json!({ "rating": 5 }))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        w.sent(),
        [("sam".into(), "al-untrue".into(), 4), ("ada".into(), "s1".into(), 5)],
        "each through their own sign-in"
    );

    // Tom has no key: refused, and nothing reaches Navidrome under anyone's name.
    for (method, uri, body) in [
        ("PUT", "/api/v1/diary/albums/al-untrue/rating", Some(json!({ "rating": 2 }))),
        ("PUT", "/api/v1/diary/songs/s1/rating", Some(json!({ "rating": 2 }))),
        ("GET", "/api/v1/diary/albums/al-untrue", None),
        ("POST", "/api/v1/diary", Some(json!({ "album_id": "al-untrue" }))),
    ] {
        let (status, body) = w.call(method, uri, &w.tom, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(body["code"], "cant-rate");
    }
    assert_eq!(w.sent().len(), 2);
    let (_, diary) = w.call("GET", "/api/v1/diary", &w.tom, None).await;
    assert_eq!(diary["can_rate"], false);

    // Sam sees his own album rating, not Ada's.
    w.rate("ada", "al-untrue", 1);
    let (_, album) = w.call("GET", "/api/v1/diary/albums/al-untrue", &w.sam, None).await;
    assert_eq!(album["rating"], 4);

    for bad in [0, 6] {
        let (status, _) = w.call("PUT", "/api/v1/diary/songs/s2/rating", &w.sam, Some(json!({ "rating": bad }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = w.call("GET", "/api/v1/diary", "not-a-session", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn diaries_are_private() {
    let w = world().await;
    let (status, body) = w
        .call("POST", "/api/v1/diary", &w.sam, Some(json!({ "album_id": "al-untrue", "note": "  night bus  " })))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let entry: DiaryEntry = serde_json::from_value(body).unwrap();
    assert_eq!((entry.source, entry.note.as_deref()), (DiarySource::Added, Some("night bus")));

    let (_, ada) = w.call("GET", "/api/v1/diary", &w.ada, None).await;
    assert!(ada["entries"].as_array().unwrap().is_empty(), "Ada can't see Sam's diary");
    let uri = format!("/api/v1/diary/{}", entry.id);
    let (status, _) = w.call("PATCH", &uri, &w.ada, Some(json!({ "note": "mine now" }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = w.call("DELETE", &uri, &w.ada, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, sam) = w.call("GET", "/api/v1/diary", &w.sam, None).await;
    let diary: Diary = serde_json::from_value(sam).unwrap();
    assert_eq!(diary.entries.len(), 1);
    assert!(diary.can_rate && !diary.file_sync, "only the library owner's ratings follow the files");
    let (status, _) = w.call("GET", "/api/v1/diary/conflicts", &w.sam, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) =
        w.call("POST", "/api/v1/diary/conflicts/rc1/resolve", &w.sam, Some(json!({ "keep": "file" }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let long = "x".repeat(500);
    let (_, changed) = w.call("PATCH", &uri, &w.sam, Some(json!({ "note": long }))).await;
    assert_eq!(changed["note"].as_str().unwrap().chars().count(), NOTE_CHARS);
    let (status, _) = w.call("DELETE", &uri, &w.sam, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_unrated_album_is_offered_its_song_average_and_nothing_is_set() {
    let w = world().await;
    w.rate("sam", "s1", 4);
    w.rate("sam", "s2", 5);
    w.rate("sam", "s3", 4);
    let (status, body) = w.call("GET", "/api/v1/diary/album?artist=Burial&album=Untrue", &w.sam, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let album: DiaryAlbum = serde_json::from_value(body).unwrap();
    assert_eq!((album.rating, album.suggested), (None, Some(4)));
    assert_eq!(album.songs.iter().map(|s| s.rating).collect::<Vec<_>>(), [Some(4), Some(5), Some(4), None]);
    assert!(w.sent().is_empty(), "a suggestion is never applied by itself");

    // Taking it is one ordinary rating, after which there's nothing to suggest.
    let (_, body) = w.call("PUT", "/api/v1/diary/albums/al-untrue/rating", &w.sam, Some(json!({ "rating": 4 }))).await;
    let album: DiaryAlbum = serde_json::from_value(body).unwrap();
    assert_eq!((album.rating, album.suggested), (Some(4), None));
}

#[test]
fn suggestions_round_half_up_and_need_enough_ratings() {
    assert_eq!(suggest(&[Some(4), Some(5)]), Some(5), "4.5 rounds up");
    assert_eq!(suggest(&[Some(3), Some(4), Some(4)]), Some(4));
    assert_eq!(suggest(&[Some(1), Some(2), Some(2), None]), Some(2));
    assert_eq!(suggest(&[Some(5), None, None, None]), None, "one song of four says too little");
    assert_eq!(suggest(&[None, None]), None);
    assert_eq!(suggest(&[]), None);
}

#[test]
fn played_through_means_most_of_it_lately() {
    let t = Some(1_000);
    assert!(mostly_played(&[t, t, t, None], 900));
    assert!(!mostly_played(&[t, t, None, None], 900));
    assert!(!mostly_played(&[t, t, Some(10), Some(10)], 900), "an old play doesn't count");
    assert!(mostly_played(&[t, t], 900) && !mostly_played(&[t, None], 900));
    assert!(!mostly_played(&[], 0));
}

#[test]
fn notifications_are_short_and_never_cut() {
    assert_eq!(notification_text("Untrue", Some("Burial")), ("Rate Untrue?".into(), Some("Burial".into())));
    let long = "Actual Life 3 (January 1 - September 9 2022)";
    let (title, detail) = notification_text(long, Some("Fred again.."));
    assert!(title.chars().count() <= crate::notifications::TITLE_CHARS && !title.contains('…'));
    assert_eq!(detail.as_deref(), Some(long));
    assert!(crate::apns::worth_pushing(Some(NotificationKind::DiaryAdded)));
}

#[tokio::test]
async fn albums_played_through_are_logged_with_one_notification() {
    let w = world().await;
    // The first look starts from now; earlier plays aren't logged.
    check_plays(&w.app, "sam").await;
    assert!(w.app.diaries.entries("sam").is_empty());

    w.app.diaries.set_plays_seen_for_tests("sam", 1);
    w.nd.lock().unwrap().played = Some("2026-12-17T09:00:00Z".into());
    w.rate("sam", "s1", 5);
    w.rate("sam", "s2", 5);
    check_plays(&w.app, "sam").await;
    let entries = w.app.diaries.entries("sam");
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].source, entries[0].suggested), (DiarySource::Played, Some(5)));
    let inbox = w.app.notifications.inbox("sam");
    assert_eq!(inbox.items.len(), 1);
    assert_eq!(inbox.items[0].kind, NotificationKind::DiaryAdded);
    assert_eq!(inbox.items[0].title, "Rate Untrue?");
    assert_eq!(inbox.items[0].link.as_deref(), Some("/diary/al-untrue"));
    assert!(w.sent().is_empty(), "logging rates nothing");

    // Played again soon after: not logged twice.
    w.app.diaries.set_plays_seen_for_tests("sam", 1);
    check_plays(&w.app, "sam").await;
    assert_eq!(w.app.diaries.entries("sam").len(), 1);
    assert!(w.app.notifications.inbox("ada").items.is_empty(), "nobody else hears");
}

#[test]
fn at_most_two_notifications_a_day() {
    let diaries = Diaries::default();
    let entry = |album: &str, at: u64| DiaryEntry {
        id: crate::store::new_id("d"),
        album_id: album.into(),
        album: album.into(),
        artist: None,
        year: None,
        cover: None,
        logged_at: at,
        source: DiarySource::Imported,
        rating: None,
        suggested: None,
        note: None,
    };
    let told: Vec<bool> =
        ["a", "b", "c"].iter().map(|a| diaries.log("sam", entry(a, 1_000), false).unwrap().1).collect();
    assert_eq!(told, [true, true, false]);
    assert!(diaries.log("sam", entry("d", 1_000 + 86_400), false).unwrap().1, "a new day");
    assert!(diaries.log("sam", entry("a", 2_000), false).is_none(), "logged lately");
    assert!(!diaries.log("sam", entry("a", 2_000), true).unwrap().1, "by hand: logged, never notified");
}

#[test]
fn the_sync_never_replaces_a_rating() {
    assert_eq!(step(None, Some(4)), Step::FillNavidrome(4));
    assert_eq!(step(Some(3), None), Step::FillFile(3));
    assert_eq!(step(Some(3), Some(3)), Step::Agree);
    assert_eq!(step(None, None), Step::Nothing);
    assert_eq!(step(Some(2), Some(5)), Step::Conflict { navidrome: 2, file: 5 }, "asked, not settled");
    assert!(inside(Path::new("/music"), "../etc/passwd").is_none());
    assert!(inside(Path::new("/music"), "/etc/passwd").is_none());
    assert_eq!(inside(Path::new("/music"), "a/b.flac"), Some(PathBuf::from("/music/a/b.flac")));
}

/// A FLAC file with no audio, tagged as a track of Untrue.
fn flac(path: &Path, title: &str, track: u32, rating: Option<&str>) {
    let mut bytes = b"fLaC".to_vec();
    bytes.extend_from_slice(&[0x80, 0, 0, 34]);
    bytes.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
    let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36);
    bytes.extend_from_slice(&packed.to_be_bytes());
    bytes.extend_from_slice(&[0; 16]);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    let mut file = FlacFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap();
    let mut tag = VorbisComments::default();
    for (k, v) in [("TITLE", title), ("ALBUM", "Untrue"), ("ARTIST", "Burial"), ("TRACKNUMBER", &track.to_string())] {
        tag.push(k.to_owned(), v.to_owned());
    }
    if let Some(r) = rating {
        tag.push("RATING".to_owned(), r.to_owned());
    }
    file.set_vorbis_comments(tag);
    file.save_to_path(path, WriteOptions::default()).unwrap();
}

fn comments(path: &Path) -> Vec<(String, String)> {
    let file = FlacFile::read_from(&mut File::open(path).unwrap(), ParseOptions::new()).unwrap();
    file.vorbis_comments().unwrap().items().map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
}

#[tokio::test]
async fn files_and_navidrome_fill_each_other_and_disagreements_wait() {
    let w = world().await;
    let album = w.library.join("Burial/Untrue (2007)");
    flac(&album.join("01 - Archangel.flac"), "Archangel", 1, Some("4"));
    flac(&album.join("02 - Near Dark.flac"), "Near Dark", 2, None);
    flac(&album.join("03 - Ghost Hardware.flac"), "Ghost Hardware", 3, Some("5"));
    flac(&album.join("04 - Endorphin.flac"), "Endorphin", 4, None);
    w.rate("ada", "s2", 3);
    w.rate("ada", "s3", 2);
    // Sam's ratings never reach the files.
    w.rate("sam", "s4", 1);
    let before_ghost = std::fs::read(album.join("03 - Ghost Hardware.flac")).unwrap();
    let before_near = comments(&album.join("02 - Near Dark.flac"));

    sync_files(&w.app).await.unwrap();

    assert_eq!(w.sent(), [("ada".into(), "s1".into(), 4)], "only the file-only rating went to Navidrome, as Ada");
    let near = comments(&album.join("02 - Near Dark.flac"));
    let added: Vec<_> = near.iter().filter(|i| !before_near.contains(i)).collect();
    assert_eq!(added, [&("FMPS_RATING".to_owned(), "0.6".to_owned())], "only the rating tag was added");
    assert_eq!(near.len(), before_near.len() + 1);
    assert_eq!(std::fs::read(album.join("03 - Ghost Hardware.flac")).unwrap(), before_ghost, "the disagreement waits");
    assert_eq!(delune_library::rating::read(&album.join("04 - Endorphin.flac")).unwrap(), None);

    let (status, body) = w.call("GET", "/api/v1/diary/conflicts", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    let conflicts: Vec<RatingConflict> = serde_json::from_value(body).unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!((conflicts[0].song_id.as_str(), conflicts[0].navidrome, conflicts[0].file), ("s3", 2, 5));
    let (_, diary) = w.call("GET", "/api/v1/diary", &w.ada, None).await;
    assert_eq!((diary["file_sync"].clone(), diary["conflicts"].clone()), (json!(true), json!(1)));

    // Running again changes nothing: settled songs stay settled, the conflict stays asked.
    sync_files(&w.app).await.unwrap();
    assert_eq!(w.sent().len(), 1);
    assert_eq!(w.app.diaries.conflicts()[0].id, conflicts[0].id, "same conflict, same id");

    // Changed in Navidrome meanwhile: refused, and listed afresh.
    w.rate("ada", "s3", 1);
    let uri = format!("/api/v1/diary/conflicts/{}/resolve", conflicts[0].id);
    let (status, _) = w.call("POST", &uri, &w.ada, Some(json!({ "keep": "file" }))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(w.sent().len(), 1, "nothing was set");
    let fresh = w.app.diaries.conflicts();
    assert_eq!((fresh.len(), fresh[0].navidrome), (1, 1));

    // Keep the file's: Navidrome gets 5, the file is untouched.
    let uri = format!("/api/v1/diary/conflicts/{}/resolve", fresh[0].id);
    let (status, _) = w.call("POST", &uri, &w.ada, Some(json!({ "keep": "file" }))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(w.sent().last().unwrap(), &("ada".into(), "s3".into(), 5));
    assert_eq!(std::fs::read(album.join("03 - Ghost Hardware.flac")).unwrap(), before_ghost);
    assert!(w.app.diaries.conflicts().is_empty());
}

#[tokio::test]
async fn an_imported_files_rating_never_reaches_navidrome() {
    let w = world().await;
    let album = w.library.join("Burial/Untrue (2007)");
    flac(&album.join("CD1/01 - Archangel.flac"), "Archangel", 1, Some("4"));
    flac(&album.join("CD1/02 - Near Dark.flac"), "Near Dark", 2, None);
    w.rate("ada", "s2", 3);
    w.app.diaries.imported_into(["Burial/Untrue (2007)/CD1".to_owned()]);
    // A folder that only starts the same way isn't one delune imported.
    w.app.diaries.imported_into(["Burial/Untrue".to_owned()]);

    sync_files(&w.app).await.unwrap();
    sync_files(&w.app).await.unwrap();

    assert!(w.sent().is_empty(), "the sharer's 4 stars stayed out of Navidrome");
    assert_eq!(
        delune_library::rating::read(&album.join("CD1/02 - Near Dark.flac")).unwrap(),
        Some(3),
        "ours still fills the file"
    );
    assert!(w.app.diaries.conflicts().is_empty());
}

#[tokio::test]
async fn keeping_navidromes_rewrites_only_the_files_rating() {
    let w = world().await;
    let path = w.library.join("Burial/Untrue (2007)/03 - Ghost Hardware.flac");
    flac(&path, "Ghost Hardware", 3, Some("100"));
    w.rate("ada", "s3", 2);
    sync_files(&w.app).await.unwrap();
    let before = comments(&path);
    let id = w.app.diaries.conflicts()[0].id.clone();
    let (status, _) = w
        .call("POST", &format!("/api/v1/diary/conflicts/{id}/resolve"), &w.ada, Some(json!({ "keep": "navidrome" })))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let after = comments(&path);
    let changed: Vec<_> = after.iter().filter(|i| !before.contains(i)).collect();
    assert_eq!(changed, [&("RATING".to_owned(), "40".to_owned())], "same field, same scale");
    assert_eq!(after.len(), before.len());
    assert!(w.sent().is_empty(), "Navidrome keeps its own");
}
