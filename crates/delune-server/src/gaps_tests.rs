//! Getting an album's missing songs over the API: who may, and that nothing is fetched twice.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use delune_core::api::{
    AlbumSongs, HuntStatus, HuntTrack, JobStatus, LibraryMatch, LibraryState, LibraryTrack, ReviewState, SongState,
    SongsOnTheWay, TargetAlbum, TracklistState,
};
use serde_json::Value;
use tower::ServiceExt as _;

use crate::AppState;
use crate::explore::sources::{ListedSong, Listing, keep_listings};

const SONGS: [&str; 4] = ["Kettle On", "Morning Show", "Dishes", "Sign Off"];

/// "Kitchen Radio" with its second and fourth songs missing, and people to ask for them.
struct House {
    app: AppState,
    admin: String,
    member: String,
    listener: String,
}

fn target() -> TargetAlbum {
    TargetAlbum { artist: "Pell Ottoway".into(), album: "Kitchen Radio".into() }
}

impl House {
    fn new() -> Self {
        let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
        let (admin, _) = accounts.signed_in("ada", true);
        let (member, _) = accounts.signed_in("sam", false);
        let (listener, _) = accounts.signed_in("lee", false);
        accounts.set_person_permissions("sam", delune_core::api::Permissions::MEMBER);
        accounts.set_person_permissions("lee", delune_core::api::Role::Listener.permissions().unwrap());
        let db = Arc::new(crate::store::Database::in_memory());
        let endpoints = crate::explore::Endpoints {
            deezer: "http://deezer.invalid".into(),
            listenbrainz: "http://listenbrainz.invalid".into(),
            listenbrainz_labs: "http://listenbrainz.invalid".into(),
            musicbrainz: "http://musicbrainz.invalid".into(),
        };
        let explore = Arc::new(crate::explore::Explore::with(&db, endpoints, None));
        let credentials = delune_navidrome::Credentials { username: "x".into(), password: "x".into() };
        let downloads = Arc::new(crate::downloads::Downloads::open(&db));
        let gaps = Arc::new(crate::gaps::Gaps::open(&db));
        let navidrome = delune_navidrome::Client::new("http://navidrome.invalid", credentials).ok();
        let app = AppState { downloads, navidrome, accounts, gaps, db, explore, ..AppState::default() };
        let house = Self { app, admin, member, listener };
        house.library_has(&[1, 3]);
        house
    }

    fn library_has(&self, places: &[u32]) {
        let track = |n: &u32| LibraryTrack {
            title: SONGS[usize::try_from(*n - 1).unwrap()].into(),
            track: Some(*n),
            disc: Some(1),
            duration_secs: Some(200),
        };
        let found = LibraryMatch {
            state: LibraryState::InLibrary,
            album: Some("Kitchen Radio".into()),
            artist: Some("Pell Ottoway".into()),
            year: Some(2008),
            tracks: places.iter().map(track).collect(),
            quality_label: None,
            quality: None,
            navidrome_link: None,
        };
        crate::library::remember(&self.app, "Pell Ottoway", "Kitchen Radio", found);
    }

    fn catalogue_knows(&self) {
        self.catalogue_lists(&SONGS);
    }

    fn catalogue_lists(&self, titles: &[&str]) {
        let songs = (1..).zip(titles).map(|(position, title)| ListedSong {
            disc: 1,
            position,
            title: (*title).into(),
            artist: Some("Pell Ottoway".into()),
            duration_secs: Some(200),
            deezer_id: Some(u64::from(position)),
        });
        keep_listings(&self.app, "Pell Ottoway", "Kitchen Radio", &[Listing { songs: songs.collect() }]);
    }

    async fn call(&self, method: &str, uri: &str, token: &str, body: &str) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = crate::router(self.app.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let body = http_body_util::BodyExt::collect(response.into_body()).await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// The outside downloader runs `script`.
    async fn downloader(&self, script: &str) {
        let settings = serde_json::json!({
            "enabled": true, "mode": "command", "program": "sh", "name": "tool",
            "arguments": ["-c", script, "{url}", "{output}"],
        });
        let (status, body) = self.call("PUT", "/api/v1/external", &self.admin, &settings.to_string()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn songs(&self, token: &str) -> AlbumSongs {
        let uri = "/api/v1/library/album/songs?artist=Pell%20Ottoway&album=Kitchen%20Radio";
        serde_json::from_value(self.call("GET", uri, token, "").await.1).unwrap()
    }

    async fn get(&self, token: &str) -> (StatusCode, Value) {
        let body = r#"{"artist":"Pell Ottoway","album":"Kitchen Radio"}"#;
        self.call("POST", "/api/v1/library/album/missing", token, body).await
    }
}

impl House {
    /// The page once nothing is on its way.
    async fn settled(&self) -> AlbumSongs {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let now = self.songs(&self.admin).await;
            if now.getting.is_none() {
                return now;
            }
            assert!(Instant::now() < deadline, "still going: {:?}", states(&now));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The page once `song` is in `state`.
    async fn until(&self, song: usize, state: SongState) -> AlbumSongs {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let now = self.songs(&self.admin).await;
            if now.songs[song].state == state {
                return now;
            }
            assert!(Instant::now() < deadline, "never {state:?}: {:?}", states(&now));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The titles of every download so far, sorted.
    fn fetched(&self) -> Vec<String> {
        let mut titles: Vec<String> = self.app.downloads.list().into_iter().map(|j| j.title).collect();
        titles.sort_unstable();
        titles
    }
}

fn states(songs: &AlbumSongs) -> Vec<SongState> {
    songs.songs.iter().map(|s| s.state).collect()
}

#[tokio::test]
async fn what_is_missing_shows_in_its_place() {
    use SongState::{Have, Missing};
    let house = House::new();
    let before = house.songs(&house.admin).await;
    assert_eq!(before.tracklist, TracklistState::Looking, "answers before the catalogue does");
    assert_eq!(states(&before), [Have, Have], "with the library's own songs");
    house.catalogue_knows();
    let songs = house.songs(&house.admin).await;
    assert_eq!(songs.tracklist, TracklistState::Known);
    assert_eq!(states(&songs), [Have, Missing, Have, Missing]);
    assert_eq!(songs.songs.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), SONGS);
    assert!(songs.getting.is_none());
}

/// Nowhere to get songs from, or no right to: no button, and a press is refused.
#[tokio::test]
async fn only_someone_who_may_download_can_get_them() {
    let house = House::new();
    house.catalogue_knows();
    assert!(!house.songs(&house.admin).await.can_get, "there's no source yet");
    assert_eq!(house.get(&house.admin).await.0, StatusCode::CONFLICT);

    house.downloader("exit 1").await;
    assert!(house.songs(&house.admin).await.can_get);
    assert!(!house.songs(&house.member).await.can_get, "the downloader is for people who manage delune");
    assert_eq!(house.get(&house.member).await.0, StatusCode::CONFLICT);
    assert!(!house.songs(&house.listener).await.can_get);
    assert_eq!(house.get(&house.listener).await.0, StatusCode::FORBIDDEN);
    assert!(house.app.downloads.list().is_empty(), "nothing was started");
}

/// Two presses at once and one more fetch each missing song once, one after another. When
/// they come to nothing it says so, and they can be asked for again.
#[tokio::test]
async fn a_song_is_never_fetched_twice() {
    let house = House::new();
    house.catalogue_knows();
    house.downloader("sleep 0.5; exit 1").await;
    let (first, second) = tokio::join!(house.get(&house.admin), house.get(&house.admin));
    let mut statuses = [first.0, second.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::ACCEPTED], "one started them, one found them started");
    let started: AlbumSongs = serde_json::from_value(second.1).unwrap();
    assert_eq!(started.getting, Some(SongsOnTheWay { done: 0, of: 2 }));
    house.get(&house.admin).await;

    let after = house.settled().await;
    assert_eq!(after.songs[1].state, SongState::NotFound);
    assert_eq!(after.songs[3].state, SongState::NotFound);
    assert_eq!(house.fetched(), ["Morning Show", "Sign Off"]);
    assert_eq!(house.get(&house.admin).await.0, StatusCode::ACCEPTED, "asked for again");
}

/// Songs in Review, just joined, or being looked for on Soulseek aren't offered again.
#[tokio::test]
async fn each_song_says_where_it_is() {
    let house = House::new();
    house.catalogue_knows();
    house.downloader("exit 1").await;
    let job = |id: &str, title: &str, status| delune_core::api::DownloadJob {
        folder: String::new(),
        title: title.into(),
        target_album: Some(target()),
        review: ReviewState::Ready,
        ..crate::quotas::tests::job(id, "ada", 1, status, None)
    };
    let mut review = job("j1", "Morning Show", JobStatus::Ready);
    review.requested_by = Some("sam".into());
    house.app.downloads.insert_checked(review, None);
    let songs = house.songs(&house.admin).await;
    assert_eq!(songs.songs[1].state, SongState::InReview);
    assert!(songs.getting.is_none(), "waiting in Review isn't on its way");

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let mut joined = job("j2", "Sign Off", JobStatus::Imported);
    joined.imported_at = Some(now);
    house.app.downloads.insert_checked(joined, None);
    assert_eq!(house.songs(&house.admin).await.songs[3].state, SongState::Added, "before Navidrome lists it");
    let (status, _) = house.get(&house.admin).await;
    assert_eq!(status, StatusCode::OK, "nothing left to get");

    let house = House::new();
    house.catalogue_knows();
    let mut hunt = crate::quotas::tests::hunt("h1", "sam", now, HuntStatus::Searching);
    hunt.target_album = Some(target());
    hunt.only_missing = true;
    hunt.tracks = vec![HuntTrack { disc: 1, position: 4, title: "Sign Off".into(), duration_secs: None }];
    house.app.hunts.insert(hunt);
    let songs = house.songs(&house.member).await;
    assert_eq!((songs.songs[1].state, songs.songs[3].state), (SongState::Missing, SongState::Waiting));
    assert_eq!(songs.getting, Some(SongsOnTheWay { done: 0, of: 1 }));
    house.app.hunts.update("h1", |h| h.status = HuntStatus::Watching);
    let songs = house.songs(&house.member).await;
    assert_eq!(songs.songs[3].state, SongState::NotFound, "still looking, but nothing is coming");
    assert!(songs.getting.is_none());
}

/// A Soulseek that's never online, with a password nobody chose.
fn soulseek() -> delune_soulseek::Client {
    let mut secret = [0u8; 16];
    getrandom::fill(&mut secret).unwrap();
    let mut config = delune_soulseek::Config::new("nobody", hex::encode(secret));
    config.server = "127.0.0.1:9".into();
    delune_soulseek::Client::start(config)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

fn song(position: u32) -> HuntTrack {
    let title = SONGS[usize::try_from(position - 1).unwrap()].into();
    HuntTrack { disc: 1, position, title, duration_secs: Some(200) }
}

/// The songs each hunt for the album is after, by the hunt's status.
fn hunts(app: &AppState) -> Vec<(HuntStatus, Vec<String>)> {
    let mut hunts = app.hunts.snapshot();
    hunts.reverse();
    hunts.into_iter().map(|h| (h.status, h.tracks.into_iter().map(|t| t.title).collect())).collect()
}

/// Of two missing songs one is in Review and nobody had the other: Get looks for the other
/// alone, and leaves the one in Review be. However often, and whoever, presses.
#[tokio::test]
async fn get_leaves_what_is_in_review_alone() {
    use SongState::{Have, InReview, NotFound, Waiting};
    let mut house = House::new();
    house.app.soulseek = Some(soulseek());
    house.catalogue_knows();
    let mut found = crate::quotas::tests::hunt("h1", "sam", now() - 60, HuntStatus::Review);
    (found.target_album, found.only_missing) = (Some(target()), true);
    (found.artist, found.album) = ("Pell Ottoway".into(), "Kitchen Radio".into());
    (found.tracks, found.download_id) = (vec![song(2)], Some("j1".into()));
    house.app.hunts.insert(found);
    let mut job = crate::quotas::tests::job("j1", "sam", now() - 50, JobStatus::Ready, Some("h1"));
    (job.title, job.review) = ("Kitchen Radio".into(), ReviewState::Ready);
    job.files = serde_json::from_value(serde_json::json!([{
        "path": "x\\02 - Morning Show.flac", "name": "02 - Morning Show.flac", "size": 5, "bytes": 5,
        "status": "done", "error": null, "place_in_queue": null,
    }]))
    .unwrap();
    house.app.downloads.insert_checked(job, None);
    house.app.gaps.not_found(&target(), [song(4)].iter());
    assert_eq!(states(&house.songs(&house.member).await), [Have, InReview, Have, NotFound]);

    let searches = house.app.hunts.hold_searches().await;
    let (status, body) = house.get(&house.member).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let after =
        [(HuntStatus::Review, vec!["Morning Show".to_owned()]), (HuntStatus::Searching, vec!["Sign Off".to_owned()])];
    assert_eq!(hunts(&house.app), after);
    assert_eq!(states(&house.songs(&house.member).await), [Have, InReview, Have, Waiting]);
    for someone in [&house.member, &house.admin] {
        assert_eq!(house.get(someone).await.0, StatusCode::OK, "already looked for");
    }
    assert_eq!(hunts(&house.app), after);

    // Nobody has it this time either: it says so again.
    drop(searches);
    assert_eq!(states(&house.settled().await), [Have, InReview, Have, NotFound]);
    assert_eq!(house.app.downloads.list().len(), 1, "nothing was downloaded again");
}

/// One song came to nothing while the next is still coming: asking again gets that one,
/// after the one that's coming, and doesn't lose or repeat the other.
#[tokio::test]
async fn asking_again_while_others_are_still_coming() {
    use SongState::{Getting, Have, NotFound, Waiting};
    let house = House::new();
    house.catalogue_knows();
    house.downloader("case $0 in *track/2) exit 1;; esac; sleep 2; exit 1").await;
    assert_eq!(house.get(&house.admin).await.0, StatusCode::ACCEPTED);
    let songs = house.until(3, Getting).await;
    assert_eq!(states(&songs), [Have, NotFound, Have, Getting]);

    let (status, body) = house.get(&house.admin).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let songs: AlbumSongs = serde_json::from_value(body).unwrap();
    assert_eq!(states(&songs), [Have, Waiting, Have, Getting]);
    assert_eq!(songs.getting, Some(SongsOnTheWay { done: 0, of: 2 }));
    assert_eq!(states(&house.settled().await), [Have, NotFound, Have, NotFound]);
    assert_eq!(house.fetched(), ["Morning Show", "Morning Show", "Sign Off"]);
}

/// One song on its way and one queued when delune stops: neither arrived, and both say so,
/// however it stopped. They can be asked for again.
#[test]
fn a_restart_part_way_says_what_did_not_arrive() {
    use SongState::{Getting, Have, NotFound, Waiting};
    let runtime = || tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let first = runtime();
    let mut house = first.block_on(async {
        let house = House::new();
        house.catalogue_knows();
        house.downloader("sleep 5; exit 1").await;
        assert_eq!(house.get(&house.admin).await.0, StatusCode::ACCEPTED);
        assert_eq!(states(&house.until(1, Getting).await), [Have, Getting, Have, Waiting]);
        house
    });
    house.app.downloads.save_if_changed();
    let reopen = |app: &AppState| AppState {
        downloads: Arc::new(crate::downloads::Downloads::open(&app.db)),
        gaps: Arc::new(crate::gaps::Gaps::open(&app.db)),
        ..app.clone()
    };
    let killed = reopen(&house.app);
    first.shutdown_background();
    std::thread::sleep(Duration::from_millis(500));
    let stopped = reopen(&house.app);
    for app in [killed, stopped] {
        house.app = app;
        runtime().block_on(async {
            assert_eq!(states(&house.songs(&house.admin).await), [Have, NotFound, Have, NotFound]);
            let (status, body) = house.get(&house.admin).await;
            assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        });
    }
}

/// A song fetched from its own row is for this album: it shows as coming, Get gets only the
/// others, and nobody fetches it again meanwhile.
#[tokio::test]
async fn a_song_fetched_by_itself_is_not_fetched_again() {
    use SongState::{Getting, Have, Missing, Waiting};
    let house = House::new();
    house.catalogue_knows();
    house.downloader("sleep 4; exit 1").await;
    let one = serde_json::json!({
        "url": "", "title": "Sign Off", "artist": "Pell Ottoway", "deezer_track_id": 4,
        "target_album": { "artist": "Pell Ottoway", "album": "Kitchen Radio" },
    })
    .to_string();
    let (status, body) = house.call("POST", "/api/v1/external/fetch", &house.admin, &one).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["target_album"]["album"], "Kitchen Radio");
    assert_eq!(states(&house.songs(&house.admin).await), [Have, Missing, Have, Getting]);

    assert_eq!(house.get(&house.admin).await.0, StatusCode::ACCEPTED);
    let songs = house.songs(&house.admin).await;
    assert_eq!(songs.songs[3].state, Getting);
    assert_eq!(songs.getting, Some(SongsOnTheWay { done: 0, of: 2 }), "counted together");
    assert!(matches!(songs.songs[1].state, Waiting | Getting), "{:?}", states(&songs));
    let (status, body) = house.call("POST", "/api/v1/external/fetch", &house.admin, &one).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("on-its-way")), "{body}");
    house.settled().await;
    assert_eq!(house.fetched(), ["Morning Show", "Sign Off"]);
}

/// A waiting hunt's turn to search comes while its song is in Review by another way: it
/// doesn't look for it, and carries on waiting in case that comes to nothing.
#[tokio::test]
async fn a_waiting_hunt_leaves_a_song_that_came_another_way() {
    let mut house = House::new();
    house.app.soulseek = Some(soulseek());
    let mut hunt = crate::quotas::tests::hunt("h1", "sam", now(), HuntStatus::Watching);
    (hunt.target_album, hunt.only_missing, hunt.tracks) = (Some(target()), true, vec![song(4)]);
    house.app.hunts.insert(hunt);
    let mut job = crate::quotas::tests::job("j1", "ada", now(), JobStatus::Ready, None);
    (job.folder, job.title, job.target_album) = (String::new(), "Sign Off".into(), Some(target()));
    house.app.downloads.insert_checked(job, None);
    crate::hunts::watch_once(&house.app, "h1").await;
    let hunt = house.app.hunts.get("h1").unwrap();
    assert_eq!((hunt.status, hunt.message.as_deref()), (HuntStatus::Watching, Some("Already on their way")));
    house.library_has(&[1, 3, 4]);
    crate::hunts::watch_once(&house.app, "h1").await;
    assert_eq!(house.app.hunts.get("h1").unwrap().status, HuntStatus::Done);
}

/// The only listing ends in songs of a later edition, and nothing marks them. An album whose
/// files say it's whole is; one whose files say there's more isn't, nor one with a gap.
#[tokio::test]
async fn an_album_whose_files_say_it_is_whole_lacks_nothing() {
    use SongState::{Have, Missing};
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let library = |tracks: &[(u32, &str)]| {
        let mut house = House::new();
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("delune-gaps-{}-{n}", std::process::id()));
        for (n, total) in tracks {
            let title = SONGS[usize::try_from(*n - 1).unwrap()];
            delune_library::testing::flac(
                &root.join(format!("Pell Ottoway/2008 - Kitchen Radio/0{n} - {title}.flac")),
                &[
                    ("TITLE", title),
                    ("ARTIST", "Pell Ottoway"),
                    ("ALBUM", "Kitchen Radio"),
                    ("TRACKNUMBER", &n.to_string()),
                    ("TRACKTOTAL", total),
                ],
            );
        }
        house.app.library = Arc::new(crate::review::LibrarySettings { library_dir: Some(root), ..Default::default() });
        house.library_has(&tracks.iter().map(|(n, _)| *n).collect::<Vec<_>>());
        house.catalogue_lists(&["Kettle On", "Morning Show", "Dishes", "Sign Off", "Late Show", "Encore"]);
        house
    };
    let whole = library(&[(1, "4"), (2, "4"), (3, "4"), (4, "4")]);
    assert_eq!(states(&whole.songs(&whole.admin).await), [Have; 4]);
    let bigger = library(&[(1, "6"), (2, "6"), (3, "6"), (4, "6")]);
    assert_eq!(states(&bigger.songs(&bigger.admin).await), [Have, Have, Have, Have, Missing, Missing]);
    let unsure = library(&[(1, "4"), (2, "4"), (3, "4"), (4, "6")]);
    assert_eq!(states(&unsure.songs(&unsure.admin).await), [Have, Have, Have, Have, Missing, Missing]);
    let gap = library(&[(1, "3"), (2, "3"), (4, "3")]);
    assert_eq!(states(&gap.songs(&gap.admin).await), [Have, Have, Missing, Have, Missing, Missing]);
    for house in [whole, bigger, unsure, gap] {
        let _ = std::fs::remove_dir_all(house.app.library.library_dir.as_ref().unwrap());
    }
}
