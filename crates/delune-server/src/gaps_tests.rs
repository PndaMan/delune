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
        let navidrome = delune_navidrome::Client::new("http://navidrome.invalid", credentials).ok();
        let app = AppState { navidrome, accounts, db, explore, ..AppState::default() };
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
        let songs = (1..).zip(SONGS).map(|(position, title)| ListedSong {
            disc: 1,
            position,
            title: title.into(),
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

    let deadline = Instant::now() + Duration::from_secs(20);
    let after = loop {
        let now = house.songs(&house.admin).await;
        if now.getting.is_none() {
            break now;
        }
        assert!(Instant::now() < deadline, "still going: {:?}", states(&now));
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(after.songs[1].state, SongState::NotFound);
    assert_eq!(after.songs[3].state, SongState::NotFound);
    let mut titles: Vec<String> = house.app.downloads.list().into_iter().map(|j| j.title).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Morning Show", "Sign Off"]);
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
