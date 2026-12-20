//! # delune-navidrome
//!
//! A small, typed client for the parts of the Subsonic API delune needs from
//! Navidrome:
//!
//! | Need                              | Endpoint                 |
//! |-----------------------------------|--------------------------|
//! | Check URL + credentials           | `ping`                   |
//! | Log users in, detect admins       | `getUser`                |
//! | "Already in library?"             | `search3`                |
//! | Pick up imported files            | `startScan`, `getScanStatus` |
//! | Forget files delune moved         | Navidrome's own `/api/missing` |
//! | Mirror a pasted playlist          | `createPlaylist`, Navidrome's own `/api/playlist` |
//! | List, invite, change, remove people | Navidrome's own `/api/user` (admin only) |
//! | Read someone's plays without their password | Navidrome's own `/api/player` API keys (0.65+) |
//! | Someone's album and song ratings  | `getAlbum`, `search3`, `setRating` |
//! | What people are playing, for Last.fm | `getNowPlaying`      |
//!
//! Navidrome has no upload endpoint, so delune runs on the same host and writes to
//! the music folder directly; this client only *tells* Navidrome about it.
//!
//! Authentication uses the Subsonic token scheme: `t = md5(password + salt)` with a
//! fresh random salt per request, so the password itself is never sent. It is still
//! a password-equivalent secret — always use HTTPS for remote servers.
//!
//! A client can instead sign in with a Navidrome API key ([`Client::with_api_key`]):
//! OpenSubsonic's `apiKey` parameter, which Navidrome 0.65 and later accept. Navidrome
//! keeps keys on players, made by their owner through its own API
//! ([`Client::create_api_key`]); they never expire and the owner can revoke them under
//! "Players & API keys".

use md5::{Digest, Md5};
use serde::Deserialize;
use std::fmt::Write as _;
use url::Url;

/// Subsonic API version we speak. Navidrome implements 1.16.1.
pub const API_VERSION: &str = "1.16.1";
/// Sent as the `c` (client) parameter; shows up in Navidrome's player list.
pub const CLIENT_NAME: &str = "delune";
/// The header Navidrome's own API reads its session from.
const NATIVE_AUTH: &str = "x-nd-authorization";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid Navidrome URL: {0}")]
    Url(#[from] url::ParseError),
    /// Without the request's address: Subsonic puts the sign-in token in it.
    #[error("could not reach Navidrome: {0}")]
    Http(reqwest::Error),
    #[error("Navidrome rejected the request ({code}): {message}")]
    Api { code: u32, message: String },
    #[error("unexpected response from server — is this really Navidrome/Subsonic?")]
    Unexpected,
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error.without_url())
    }
}

impl Error {
    /// Subsonic error 40: wrong username or password.
    #[must_use]
    pub const fn is_bad_credentials(&self) -> bool {
        matches!(self, Self::Api { code: 40, .. })
    }

    /// OpenSubsonic error 44: the API key isn't (or is no longer) valid.
    #[must_use]
    pub const fn is_invalid_api_key(&self) -> bool {
        matches!(self, Self::Api { code: 44, .. })
    }

    /// Subsonic error 70: what was asked for doesn't exist.
    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::Api { code: 70, .. })
    }
}

/// A username and password. Its `Debug` hides the password.
#[derive(Clone)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").field("username", &self.username).field("password", &"<hidden>").finish()
    }
}

/// The prefix every Navidrome API key starts with.
pub const API_KEY_PREFIX: &str = "nds_";
/// Characters after the prefix, as Navidrome checks them.
const API_KEY_LENGTH: usize = 22;

/// Whether `key` looks like a Navidrome API key: `nds_` and 22 letters and digits.
#[must_use]
pub fn is_api_key(key: &str) -> bool {
    key.strip_prefix(API_KEY_PREFIX)
        .is_some_and(|rest| rest.len() == API_KEY_LENGTH && rest.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// A Navidrome server connection for one user. Its `Debug` hides the password and key.
#[derive(Clone)]
pub struct Client {
    base: Url,
    creds: Credentials,
    /// Signs in with this API key instead of the password when set.
    api_key: Option<String>,
    http: reqwest::Client,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base.as_str())
            .field("username", &self.creds.username)
            .field("auth", &if self.api_key.is_some() { "api key" } else { "password" })
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(base_url: &str, creds: Credentials) -> Result<Self, Error> {
        let mut base = Url::parse(base_url)?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        // A Navidrome that accepts connections but never answers mustn't hang sign-in,
        // library checks or the wishlist behind them.
        let http = reqwest::Client::builder()
            .user_agent(concat!("delune/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        Ok(Self { base, creds, api_key: None, http })
    }

    /// A connection for `username` that signs in with a Navidrome API key. Only the
    /// Subsonic API works this way; Navidrome's own API needs a password.
    pub fn with_api_key(base_url: &str, username: &str, key: &str) -> Result<Self, Error> {
        let mut client = Self::new(base_url, Credentials { username: username.to_owned(), password: String::new() })?;
        client.api_key = Some(key.to_owned());
        Ok(client)
    }

    /// How this client signs in to the Subsonic API: a fresh salted token, or the key.
    fn auth(&self) -> Vec<(&'static str, String)> {
        let mut auth = if let Some(key) = &self.api_key {
            vec![("apiKey", key.clone())]
        } else {
            let salt = random_salt();
            vec![("u", self.creds.username.clone()), ("t", auth_token(&self.creds.password, &salt)), ("s", salt)]
        };
        auth.extend([("v", API_VERSION.to_owned()), ("c", CLIENT_NAME.to_owned())]);
        auth
    }

    /// Check that the URL points at a Subsonic server and the credentials work.
    pub async fn ping(&self) -> Result<ServerInfo, Error> {
        let body: Envelope<Empty> = self.get("ping", &[]).await?;
        body.into_result().map(|(info, _)| info)
    }

    pub async fn user(&self, username: &str) -> Result<User, Error> {
        let body: Envelope<UserBody> = self.get("getUser", &[("username", username)]).await?;
        body.into_result().map(|(_, b)| b.user)
    }

    /// Search albums and songs. Navidrome also matches MusicBrainz IDs here, which is
    /// how delune checks "do we already own this release?".
    pub async fn search(&self, query: &str, albums: u32, songs: u32) -> Result<SearchResult, Error> {
        let (albums, songs) = (albums.to_string(), songs.to_string());
        let params = [("query", query), ("artistCount", "0"), ("albumCount", &albums), ("songCount", &songs)];
        let body: Envelope<SearchBody> = self.get("search3", &params).await?;
        body.into_result().map(|(_, b)| b.search_result3)
    }

    /// Ask Navidrome to scan for changes. Requires an admin user.
    pub async fn start_scan(&self, full: bool) -> Result<ScanStatus, Error> {
        let body: Envelope<ScanBody> =
            self.get("startScan", &[("fullScan", if full { "true" } else { "false" })]).await?;
        body.into_result().map(|(_, b)| b.scan_status)
    }

    /// One album with its songs.
    pub async fn album(&self, id: &str) -> Result<AlbumWithSongs, Error> {
        let body: Envelope<AlbumBody> = self.get("getAlbum", &[("id", id)]).await?;
        body.into_result().map(|(_, b)| b.album)
    }

    /// Set the signed-in user's rating of an album, song or artist: 1 to 5, or 0 to
    /// remove it (`setRating`). Ratings are per user, so this changes only theirs.
    pub async fn set_rating(&self, id: &str, rating: u8) -> Result<(), Error> {
        if rating > 5 {
            return Err(Error::Api { code: 10, message: "ratings go from 0 to 5".into() });
        }
        let rating = rating.to_string();
        let body: Envelope<Empty> = self.get("setRating", &[("id", id), ("rating", rating.as_str())]).await?;
        body.into_result().map(|_| ())
    }

    /// One song, with the signed-in user's rating (`getSong`).
    pub async fn song(&self, id: &str) -> Result<Song, Error> {
        #[derive(Deserialize)]
        struct SongBody {
            song: Song,
        }
        let body: Envelope<SongBody> = self.get("getSong", &[("id", id)]).await?;
        body.into_result().map(|(_, b)| b.song)
    }

    /// Albums in name order, a page at a time (`getAlbumList2`).
    pub async fn albums(&self, offset: u32, size: u32) -> Result<Vec<Album>, Error> {
        let (offset, size) = (offset.to_string(), size.min(500).to_string());
        let params = [("type", "alphabeticalByName"), ("offset", offset.as_str()), ("size", size.as_str())];
        let body: Envelope<AlbumListBody> = self.get("getAlbumList2", &params).await?;
        body.into_result().map(|(_, b)| b.album_list2.album)
    }

    /// Every song, a page at a time: `search3` with an empty query lists them all.
    pub async fn songs(&self, offset: u32, size: u32) -> Result<Vec<Song>, Error> {
        let (offset, size) = (offset.to_string(), size.min(500).to_string());
        let params = [
            ("query", ""),
            ("artistCount", "0"),
            ("albumCount", "0"),
            ("songCount", size.as_str()),
            ("songOffset", offset.as_str()),
        ];
        let body: Envelope<SearchBody> = self.get("search3", &params).await?;
        body.into_result().map(|(_, b)| b.search_result3.song)
    }

    /// One of `getAlbumList2`'s lists (`frequent`, `recent`, `starred`, `highest`...),
    /// a page at a time. Play counts, ratings and stars on each album are the signed-in
    /// user's own.
    pub async fn album_list(&self, kind: &str, offset: u32, size: u32) -> Result<Vec<Album>, Error> {
        let (offset, size) = (offset.to_string(), size.min(500).to_string());
        let params = [("type", kind), ("offset", offset.as_str()), ("size", size.as_str())];
        let body: Envelope<AlbumListBody> = self.get("getAlbumList2", &params).await?;
        body.into_result().map(|(_, b)| b.album_list2.album)
    }

    /// Songs that sound like song `id`, from the library (`getSimilarSongs2`). With a
    /// sound-alike plugin (such as AudioMuse-AI) Navidrome answers from the audio itself.
    pub async fn similar_songs(&self, id: &str, count: u32) -> Result<Vec<Song>, Error> {
        #[derive(Deserialize, Default)]
        struct Similar {
            #[serde(default)]
            song: Vec<Song>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct SimilarBody {
            #[serde(default)]
            similar_songs2: Similar,
        }
        let count = count.clamp(1, 500).to_string();
        let body: Envelope<SimilarBody> =
            self.get("getSimilarSongs2", &[("id", id), ("count", count.as_str())]).await?;
        body.into_result().map(|(_, b)| b.similar_songs2.song)
    }

    /// One artist, with their MusicBrainz id when the library knows it (`getArtist`).
    pub async fn artist(&self, id: &str) -> Result<Artist, Error> {
        let body: Envelope<ArtistBody> = self.get("getArtist", &[("id", id)]).await?;
        body.into_result().map(|(_, b)| b.artist)
    }

    /// The albums added to the library most recently.
    pub async fn newest_albums(&self, size: u32) -> Result<Vec<Album>, Error> {
        let size = size.min(500).to_string();
        let params = [("type", "newest"), ("offset", "0"), ("size", size.as_str())];
        let body: Envelope<AlbumListBody> = self.get("getAlbumList2", &params).await?;
        body.into_result().map(|(_, b)| b.album_list2.album)
    }

    /// Cover art for an album or song, and its content type.
    pub async fn cover_art(&self, id: &str, size: u32) -> Result<(Vec<u8>, String), Error> {
        let url = self.base.join("rest/getCoverArt")?;
        let size = size.to_string();
        let response = self
            .http
            .get(url)
            .query(&self.auth())
            .query(&[("id", id), ("size", size.as_str())])
            .send()
            .await?
            .error_for_status()?;
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_owned();
        if !content_type.starts_with("image/") {
            return Err(Error::Api { code: 70, message: "no cover art".into() });
        }
        Ok((response.bytes().await?.to_vec(), content_type))
    }

    pub async fn scan_status(&self) -> Result<ScanStatus, Error> {
        let body: Envelope<ScanBody> = self.get("getScanStatus", &[]).await?;
        body.into_result().map(|(_, b)| b.scan_status)
    }

    /// What everyone is playing right now (`getNowPlaying`).
    pub async fn now_playing(&self) -> Result<Vec<NowPlaying>, Error> {
        let body: Envelope<NowPlayingBody> = self.get("getNowPlaying", &[]).await?;
        body.into_result().map(|(_, b)| b.now_playing.entry)
    }

    /// A new playlist of these songs, in this order, owned by this client's user.
    pub async fn create_playlist(&self, name: &str, song_ids: &[String]) -> Result<Playlist, Error> {
        let mut form = vec![("name", name)];
        form.extend(song_ids.iter().map(|id| ("songId", id.as_str())));
        let body: Envelope<PlaylistBody> = self.post("createPlaylist", &form).await?;
        body.into_result().map(|(_, b)| b.playlist)
    }

    /// Replace a playlist's songs with these, in this order. Needs its owner or an
    /// admin; [`Error::is_not_found`] when it's gone.
    pub async fn replace_playlist(&self, id: &str, song_ids: &[String]) -> Result<(), Error> {
        let mut form = vec![("playlistId", id)];
        form.extend(song_ids.iter().map(|id| ("songId", id.as_str())));
        let body: Envelope<Empty> = self.post("createPlaylist", &form).await?;
        body.into_result().map(|_| ())
    }

    /// Delete a playlist. Needs its owner or an admin.
    pub async fn delete_playlist(&self, id: &str) -> Result<(), Error> {
        let body: Envelope<Empty> = self.get("deletePlaylist", &[("id", id)]).await?;
        body.into_result().map(|_| ())
    }

    /// Give a playlist to another Navidrome user, by username. Needs an admin and
    /// Navidrome's own API.
    pub async fn give_playlist(&self, id: &str, username: &str) -> Result<(), Error> {
        let token = self.native_token().await?;
        let users = self.users_with(&token).await?;
        let Some(owner) = users.into_iter().find(|u| u.user_name == username) else {
            return Err(Error::Api { code: 70, message: "no such user".into() });
        };
        // Send the playlist back as Navidrome has it, so nothing but the owner changes.
        let url = self.base.join(&format!("api/playlist/{id}"))?;
        let mut playlist: serde_json::Value = self
            .http
            .get(url.clone())
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .map_err(|_| Error::Unexpected)?;
        let Some(fields) = playlist.as_object_mut() else { return Err(Error::Unexpected) };
        fields.insert("ownerId".into(), owner.id.into());
        fields.insert("ownerName".into(), owner.user_name.into());
        self.http
            .put(url)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .json(&playlist)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// Everyone with a Navidrome account. Needs an admin.
    pub async fn users(&self) -> Result<Vec<NativeUser>, Error> {
        let token = self.native_token().await?;
        self.users_with(&token).await
    }

    async fn users_with(&self, token: &str) -> Result<Vec<NativeUser>, Error> {
        let response = self
            .http
            .get(self.base.join("api/user")?)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .query(&[("_start", "0"), ("_end", "10000")])
            .send()
            .await?;
        checked(response).await?.json().await.map_err(|_| Error::Unexpected)
    }

    /// One Navidrome account, by username (case-insensitive, as Navidrome compares them).
    /// [`Error::is_not_found`] when there's none.
    pub async fn find_user(&self, username: &str) -> Result<NativeUser, Error> {
        self.users()
            .await?
            .into_iter()
            .find(|u| u.user_name.eq_ignore_ascii_case(username))
            .ok_or_else(|| Error::Api { code: 70, message: "no such user".into() })
    }

    /// Make a Navidrome account. Needs an admin. The password goes only to Navidrome.
    pub async fn create_user(&self, user: &NewUser) -> Result<NativeUser, Error> {
        let token = self.native_token().await?;
        let body = serde_json::json!({
            "userName": user.username,
            "name": user.name.as_deref().unwrap_or(&user.username),
            "email": user.email.as_deref().unwrap_or(""),
            "password": user.password,
            "isAdmin": user.admin,
        });
        let response = self
            .http
            .post(self.base.join("api/user")?)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .json(&body)
            .send()
            .await?;
        let response = checked(response).await?;
        // Navidrome answers with the new id; read the account back for the rest.
        let created: serde_json::Value = response.json().await.map_err(|_| Error::Unexpected)?;
        match created.get("id").and_then(|v| v.as_str()) {
            Some(id) => self.user_by_id(&token, id).await,
            None => self.find_user(&user.username).await,
        }
    }

    async fn user_by_id(&self, token: &str, id: &str) -> Result<NativeUser, Error> {
        let response = self
            .http
            .get(self.base.join(&format!("api/user/{}", segment(id)))?)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .send()
            .await?;
        checked(response).await?.json().await.map_err(|_| Error::Unexpected)
    }

    /// Change a Navidrome account, by its Navidrome id. Needs an admin. Navidrome
    /// replaces the whole account on update, so this reads it first and sends it back
    /// with only the asked-for fields changed.
    pub async fn update_user(&self, id: &str, change: &UserChange) -> Result<NativeUser, Error> {
        let token = self.native_token().await?;
        let url = self.base.join(&format!("api/user/{}", segment(id)))?;
        let response = self.http.get(url.clone()).header(NATIVE_AUTH, format!("Bearer {token}")).send().await?;
        let mut account: serde_json::Value = checked(response).await?.json().await.map_err(|_| Error::Unexpected)?;
        let Some(fields) = account.as_object_mut() else { return Err(Error::Unexpected) };
        if let Some(admin) = change.admin {
            fields.insert("isAdmin".into(), admin.into());
        }
        if let Some(name) = &change.name {
            fields.insert("name".into(), name.clone().into());
        }
        if let Some(password) = &change.password {
            fields.insert("password".into(), password.clone().into());
        }
        let response = self.http.put(url).header(NATIVE_AUTH, format!("Bearer {token}")).json(&account).send().await?;
        checked(response).await?;
        self.user_by_id(&token, id).await
    }

    /// Remove a Navidrome account, by its Navidrome id. Needs an admin.
    pub async fn delete_user(&self, id: &str) -> Result<(), Error> {
        let token = self.native_token().await?;
        let response = self
            .http
            .delete(self.base.join(&format!("api/user/{}", segment(id)))?)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .send()
            .await?;
        checked(response).await.map(|_| ())
    }

    /// Give this client's user a new API key, named `name` in their "Players & API
    /// keys". `key` must pass [`is_api_key`]; Navidrome keeps only its hash. Returns
    /// the player's id, for [`Self::delete_player`]. Navidrome lets only a key's owner
    /// make it, so this needs the user's own password, not an admin's.
    pub async fn create_api_key(&self, name: &str, key: &str) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Created {
            id: String,
        }
        if !is_api_key(key) {
            return Err(Error::Api { code: 10, message: "not an API key".into() });
        }
        let token = self.native_token().await?;
        let body = serde_json::json!({
            "name": name,
            "client": CLIENT_NAME,
            "userAgent": CLIENT_NAME,
            "apiKey": key,
        });
        let response = self
            .http
            .post(self.base.join("api/player")?)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .json(&body)
            .send()
            .await?;
        let created: Created = checked(response).await?.json().await.map_err(|_| Error::Unexpected)?;
        Ok(created.id)
    }

    /// Remove a player, and with it its API key. Needs its owner or an admin.
    pub async fn delete_player(&self, id: &str) -> Result<(), Error> {
        let token = self.native_token().await?;
        let response = self
            .http
            .delete(self.base.join(&format!("api/player/{}", segment(id)))?)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .send()
            .await?;
        checked(response).await.map(|_| ())
    }

    /// A session on Navidrome's own API, which has what Subsonic lacks.
    async fn native_token(&self) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Login {
            token: String,
        }
        if self.api_key.is_some() {
            return Err(Error::Api { code: 40, message: "Navidrome's own API needs a password".into() });
        }
        let url = self.base.join("auth/login")?;
        let body = serde_json::json!({ "username": self.creds.username, "password": self.creds.password });
        let response = self.http.post(url).json(&body).send().await?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Error::Api { code: 40, message: "Wrong username or password".into() });
        }
        let login: Login = response.error_for_status()?.json().await.map_err(|_| Error::Unexpected)?;
        Ok(login.token)
    }

    /// Tracks Navidrome still lists but can no longer find on disk. Navidrome only.
    pub async fn missing_files(&self) -> Result<Vec<MissingFile>, Error> {
        let token = self.native_token().await?;
        let url = self.base.join("api/missing")?;
        let response = self
            .http
            .get(url)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .query(&[("_start", "0"), ("_end", "10000")])
            .send()
            .await?
            .error_for_status()?;
        response.json().await.map_err(|_| Error::Unexpected)
    }

    /// Drop these missing tracks from Navidrome. Requires an admin user.
    pub async fn forget_missing(&self, ids: &[String]) -> Result<(), Error> {
        if ids.is_empty() {
            return Ok(());
        }
        let token = self.native_token().await?;
        let url = self.base.join("api/missing")?;
        let params: Vec<(&str, &str)> = ids.iter().map(|id| ("id", id.as_str())).collect();
        self.http
            .delete(url)
            .header(NATIVE_AUTH, format!("Bearer {token}"))
            .query(&params)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// Like [`Self::get`], with the parameters in a form body: a long playlist's song
    /// ids don't fit in a URL.
    async fn post<T: for<'de> Deserialize<'de>>(&self, endpoint: &str, form: &[(&str, &str)]) -> Result<T, Error> {
        let url = self.base.join(&format!("rest/{endpoint}"))?;
        let mut auth = self.auth();
        auth.push(("f", "json".to_owned()));
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
        let response = self
            .http
            .post(url)
            .query(&auth)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?
            .error_for_status()?;
        response.json::<T>().await.map_err(|_| Error::Unexpected)
    }

    async fn get<T: for<'de> Deserialize<'de>>(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<T, Error> {
        let url = self.base.join(&format!("rest/{endpoint}"))?;
        let mut auth = self.auth();
        auth.push(("f", "json".to_owned()));
        let response = self.http.get(url).query(&auth).query(params).send().await?.error_for_status()?;
        response.json::<T>().await.map_err(|_| Error::Unexpected)
    }
}

/// `md5(password + salt)` as lowercase hex.
#[must_use]
pub fn auth_token(password: &str, salt: &str) -> String {
    Md5::digest(format!("{password}{salt}").as_bytes()).iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn random_salt() -> String {
    format!("{:016x}", rand::random::<u64>())
}

/// An id as one URL path segment, so it can't reach another route.
fn segment(id: &str) -> String {
    url::form_urlencoded::byte_serialize(id.as_bytes()).collect()
}

/// A native-API answer, or the error it stands for: 401 is bad credentials, 404 not
/// found, anything else Navidrome's own words. The request body is never echoed back,
/// so a password sent in it can't end up in an error message.
async fn checked(response: reqwest::Response) -> Result<reqwest::Response, Error> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let code = match status.as_u16() {
        401 => 40,
        404 => 70,
        other => u32::from(other),
    };
    let body: serde_json::Value = response.json().await.unwrap_or_default();
    let message = native_message(&body).unwrap_or_else(|| status.canonical_reason().unwrap_or("error").to_owned());
    Err(Error::Api { code, message })
}

/// What a native-API error body says: `{"error": "…"}`, or validation errors by field
/// like `{"errors": {"userName": "ra.validation.unique"}}`.
fn native_message(body: &serde_json::Value) -> Option<String> {
    if let Some(text) = body.get("error").and_then(|v| v.as_str()) {
        return Some(text.to_owned());
    }
    let errors = body.get("errors")?.as_object()?;
    let parts: Vec<String> =
        errors.iter().map(|(field, why)| format!("{field}: {}", why.as_str().unwrap_or("invalid"))).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

// ---- Response types -------------------------------------------------------

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    #[serde(rename = "subsonic-response")]
    response: Response<T>,
}

#[derive(Debug, Deserialize)]
struct Response<T> {
    status: String,
    error: Option<ApiError>,
    #[serde(flatten)]
    info: ServerInfo,
    #[serde(flatten)]
    body: Option<T>,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    code: u32,
    message: Option<String>,
}

impl<T> Envelope<T> {
    fn into_result(self) -> Result<(ServerInfo, T), Error> {
        let r = self.response;
        if r.status != "ok" {
            let err = r.error.ok_or(Error::Unexpected)?;
            return Err(Error::Api { code: err.code, message: err.message.unwrap_or_default() });
        }
        let body = r.body.ok_or(Error::Unexpected)?;
        Ok((r.info, body))
    }
}

/// What the server says about itself on every response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub version: String,
    #[serde(rename = "type")]
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    #[serde(default)]
    pub open_subsonic: bool,
}

impl ServerInfo {
    #[must_use]
    pub fn is_navidrome(&self) -> bool {
        self.server_type.as_deref() == Some("navidrome")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub username: String,
    #[serde(default)]
    pub admin_role: bool,
    pub email: Option<String>,
}

/// Body of responses that carry nothing beyond [`ServerInfo`], like `ping`.
#[derive(Debug, Deserialize)]
struct Empty {}

#[derive(Debug, Deserialize)]
struct UserBody {
    user: User,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchResult {
    pub album: Vec<Album>,
    pub song: Vec<Song>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumListBody {
    #[serde(default)]
    album_list2: AlbumList,
}

#[derive(Debug, Default, Deserialize)]
struct AlbumList {
    #[serde(default)]
    album: Vec<Album>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchBody {
    #[serde(default)]
    search_result3: SearchResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    pub song_count: Option<u32>,
    pub music_brainz_id: Option<String>,
    #[serde(default)]
    pub cover_art: Option<String>,
    /// When it was added, as Navidrome writes it (RFC 3339).
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    /// Times the signed-in user played it.
    #[serde(default)]
    pub play_count: Option<u64>,
    /// When the signed-in user last played it (RFC 3339, OpenSubsonic).
    #[serde(default)]
    pub played: Option<String>,
    /// The signed-in user's rating, 1 to 5.
    #[serde(default)]
    pub user_rating: Option<u8>,
    /// When the signed-in user starred it.
    #[serde(default)]
    pub starred: Option<String>,
    /// Its genre, as tagged.
    #[serde(default)]
    pub genre: Option<String>,
}

/// An artist (`getArtist`), without their albums.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub music_brainz_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArtistBody {
    artist: Artist,
}

/// `getAlbum`: the album and its songs in disc and track order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumWithSongs {
    pub id: String,
    pub name: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    #[serde(default)]
    pub cover_art: Option<String>,
    /// The signed-in user's rating, 1 to 5.
    #[serde(default)]
    pub user_rating: Option<u8>,
    #[serde(default)]
    pub song: Vec<Song>,
}

#[derive(Debug, Deserialize)]
struct AlbumBody {
    album: AlbumWithSongs,
}

/// A song someone is playing (`getNowPlaying`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    #[serde(flatten)]
    pub song: Song,
    /// Whose player it is.
    pub username: String,
    /// Whole minutes since it started.
    #[serde(default)]
    pub minutes_ago: u64,
}

#[derive(Debug, Default, Deserialize)]
struct NowPlayingEntries {
    #[serde(default)]
    entry: Vec<NowPlaying>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NowPlayingBody {
    #[serde(default)]
    now_playing: NowPlayingEntries,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub id: String,
    pub title: String,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub path: Option<String>,
    pub suffix: Option<String>,
    pub bit_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub sampling_rate: Option<u32>,
    pub duration: Option<u32>,
    pub track: Option<u32>,
    pub disc_number: Option<u32>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub year: Option<u16>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub album_id: Option<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub cover_art: Option<String>,
    /// The signed-in user's rating, 1 to 5.
    #[serde(default)]
    pub user_rating: Option<u8>,
    /// Times the signed-in user played it.
    #[serde(default)]
    pub play_count: Option<u64>,
    /// When the signed-in user last played it (RFC 3339, OpenSubsonic).
    #[serde(default)]
    pub played: Option<String>,
}

/// A playlist, without its songs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub song_count: Option<u32>,
    #[serde(default)]
    pub owner: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaylistBody {
    playlist: Playlist,
}

/// A user, as Navidrome's own API lists them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeUser {
    /// Navidrome's id, which its API addresses the account by.
    pub id: String,
    pub user_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub is_admin: bool,
    /// When they last signed in to Navidrome (RFC 3339), if ever.
    #[serde(default)]
    pub last_login_at: Option<String>,
}

/// A Navidrome account to make. Its `Debug` hides the password.
#[derive(Clone)]
pub struct NewUser {
    pub username: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub password: String,
    pub admin: bool,
}

/// What to change about a Navidrome account; `None` leaves a field alone. Its `Debug`
/// hides a new password.
#[derive(Clone, Default)]
pub struct UserChange {
    pub admin: Option<bool>,
    pub name: Option<String>,
    pub password: Option<String>,
}

impl std::fmt::Debug for NewUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewUser")
            .field("username", &self.username)
            .field("name", &self.name)
            .field("email", &self.email)
            .field("password", &"<hidden>")
            .field("admin", &self.admin)
            .finish()
    }
}

impl std::fmt::Debug for UserChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserChange")
            .field("admin", &self.admin)
            .field("name", &self.name)
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

/// A track Navidrome lists as missing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MissingFile {
    pub id: String,
    /// Relative to the music folder.
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatus {
    pub scanning: bool,
    #[serde(default)]
    pub count: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScanBody {
    scan_status: ScanStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_matches_subsonic_docs_example() {
        // From the Subsonic API documentation: password "sesame", salt "c19b2d".
        assert_eq!(auth_token("sesame", "c19b2d"), "26719a1196d2a940705a59634eb18eab");
    }

    #[test]
    fn salts_differ() {
        assert_ne!(random_salt(), random_salt());
    }

    #[test]
    fn parses_ping() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome","serverVersion":"0.64.0 (abc)","openSubsonic":true}}"#;
        let env: Envelope<Empty> = serde_json::from_str(json).unwrap();
        let (info, _) = env.into_result().unwrap();
        assert!(info.is_navidrome());
        assert!(info.open_subsonic);
    }

    #[test]
    fn parses_api_error() {
        let json = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","type":"navidrome","error":{"code":40,"message":"Wrong username or password"}}}"#;
        let env: Envelope<Empty> = serde_json::from_str(json).unwrap();
        assert!(env.into_result().unwrap_err().is_bad_credentials());
    }

    #[test]
    fn parses_search3() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome",
          "searchResult3":{"album":[{"id":"a1","name":"OK Computer","artist":"Radiohead","year":1997,"songCount":12}],
          "song":[{"id":"s1","title":"Airbag","suffix":"flac","bitRate":900,"bitDepth":16,"samplingRate":44100}]}}}"#;
        let env: Envelope<SearchBody> = serde_json::from_str(json).unwrap();
        let (_, body) = env.into_result().unwrap();
        assert_eq!(body.search_result3.album[0].name, "OK Computer");
        assert_eq!(body.search_result3.song[0].bit_depth, Some(16));
    }

    #[test]
    fn parses_play_annotations() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","albumList2":{"album":[
          {"id":"a1","name":"Untrue","artist":"Burial","artistId":"ar1","playCount":42,"played":"2026-12-01T10:00:00Z",
           "userRating":5,"starred":"2026-01-01T00:00:00Z","musicBrainzId":"mb1","coverArt":"al-a1"},
          {"id":"a2","name":"Kindred","artist":"Burial"}]}}}"#;
        let env: Envelope<AlbumListBody> = serde_json::from_str(json).unwrap();
        let albums = env.into_result().unwrap().1.album_list2.album;
        assert_eq!((albums[0].play_count, albums[0].user_rating), (Some(42), Some(5)));
        assert_eq!(albums[0].artist_id.as_deref(), Some("ar1"));
        assert!(albums[0].starred.is_some() && albums[1].starred.is_none());
        assert_eq!(albums[1].play_count, None);

        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","artist":{"id":"ar1","name":"Burial",
          "musicBrainzId":"9ddce51c-2b75-4b3e-ac8c-1db09e7c89c6","album":[]}}}"#;
        let env: Envelope<ArtistBody> = serde_json::from_str(json).unwrap();
        assert!(env.into_result().unwrap().1.artist.music_brainz_id.is_some());
    }

    #[test]
    fn parses_now_playing() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","nowPlaying":{"entry":[
          {"id":"s1","title":"Archangel","album":"Untrue","artist":"Burial","duration":238,"username":"sam","minutesAgo":2,"playerId":1}]}}}"#;
        let env: Envelope<NowPlayingBody> = serde_json::from_str(json).unwrap();
        let entries = env.into_result().unwrap().1.now_playing.entry;
        assert_eq!((entries[0].username.as_str(), entries[0].minutes_ago), ("sam", 2));
        assert_eq!((entries[0].song.title.as_str(), entries[0].song.duration), ("Archangel", Some(238)));

        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","nowPlaying":{}}}"#;
        let env: Envelope<NowPlayingBody> = serde_json::from_str(json).unwrap();
        assert!(env.into_result().unwrap().1.now_playing.entry.is_empty());
    }

    #[test]
    fn parses_get_album() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","album":{"id":"al1","name":"Twoism","artist":"Boards of Canada","year":1995,
          "song":[{"id":"s1","title":"Sixtyniner","track":1,"discNumber":1,"suffix":"flac","bitDepth":24,"samplingRate":96000}]}}}"#;
        let env: Envelope<AlbumBody> = serde_json::from_str(json).unwrap();
        let (_, body) = env.into_result().unwrap();
        assert_eq!(body.album.song[0].track, Some(1));
        assert_eq!(body.album.year, Some(1995));
    }

    #[test]
    fn parses_ratings_and_plays_on_songs() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","album":{"id":"al1","name":"Untrue","artist":"Burial",
          "userRating":4,"coverArt":"al-al1","song":[{"id":"s1","title":"Archangel","userRating":5,"playCount":3,
          "played":"2026-12-17T09:00:00Z"},{"id":"s2","title":"Near Dark"}]}}}"#;
        let env: Envelope<AlbumBody> = serde_json::from_str(json).unwrap();
        let album = env.into_result().unwrap().1.album;
        assert_eq!((album.user_rating, album.cover_art.as_deref()), (Some(4), Some("al-al1")));
        assert_eq!((album.song[0].user_rating, album.song[0].play_count), (Some(5), Some(3)));
        assert!(album.song[0].played.is_some());
        assert_eq!((album.song[1].user_rating, album.song[1].played.as_deref()), (None, None));
    }

    #[test]
    fn empty_search_is_not_an_error() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{}}}"#;
        let env: Envelope<SearchBody> = serde_json::from_str(json).unwrap();
        assert_eq!(env.into_result().unwrap().1.search_result3, SearchResult::default());
    }

    #[test]
    fn parses_create_playlist() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome",
          "playlist":{"id":"p1","name":"Road trip","songCount":2,"owner":"sam","public":false,
          "entry":[{"id":"s1","title":"Archangel"},{"id":"s2","title":"Untrue"}]}}}"#;
        let env: Envelope<PlaylistBody> = serde_json::from_str(json).unwrap();
        let (_, body) = env.into_result().unwrap();
        assert_eq!(body.playlist.id, "p1");
        assert_eq!(body.playlist.song_count, Some(2));

        let gone =
            r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"not found"}}}"#;
        let env: Envelope<PlaylistBody> = serde_json::from_str(gone).unwrap();
        assert!(env.into_result().unwrap_err().is_not_found());
    }

    #[test]
    fn parses_native_users() {
        let json = r#"[{"id":"u1","userName":"sam","name":"Sam","isAdmin":false},
          {"id":"u2","userName":"ada","name":"Ada","email":"ada@example.com","isAdmin":true,
           "lastLoginAt":"2026-12-01T10:00:00Z","createdAt":"2026-01-01T00:00:00Z","libraries":[]}]"#;
        let users: Vec<NativeUser> = serde_json::from_str(json).unwrap();
        assert_eq!((users[0].id.as_str(), users[0].user_name.as_str()), ("u1", "sam"));
        assert!(!users[0].is_admin && users[0].last_login_at.is_none());
        assert!(users[1].is_admin && users[1].email == "ada@example.com");
    }

    #[test]
    fn reads_native_errors() {
        let unique = serde_json::json!({"errors": {"userName": "ra.validation.unique"}});
        assert_eq!(native_message(&unique).as_deref(), Some("userName: ra.validation.unique"));
        let plain = serde_json::json!({"error": "Permission denied"});
        assert_eq!(native_message(&plain).as_deref(), Some("Permission denied"));
        assert_eq!(native_message(&serde_json::Value::Null), None);
        assert_eq!(segment("a/../b"), "a%2F..%2Fb");
    }

    #[test]
    fn api_keys_look_like_navidromes() {
        assert!(is_api_key("nds_0123456789abcdefghijKL"));
        assert!(!is_api_key("nds_0123456789abcdefghijK"), "too short");
        assert!(!is_api_key("nds_0123456789abcdefghij-L"));
        assert!(!is_api_key("abc_0123456789abcdefghijKL"));
    }

    #[test]
    fn debug_never_shows_secrets() {
        let creds = Credentials { username: "sam".into(), password: "hunter22".into() };
        assert!(!format!("{creds:?}").contains("hunter22"));
        let client = Client::new("http://nd.invalid", creds).unwrap();
        assert!(!format!("{client:?}").contains("hunter22"));
        let keyed = Client::with_api_key("http://nd.invalid", "sam", "nds_0123456789abcdefghijKL").unwrap();
        assert!(!format!("{keyed:?}").contains("nds_"));
        let auth = keyed.auth();
        assert!(auth.iter().any(|(k, v)| *k == "apiKey" && v.starts_with("nds_")));
        assert!(
            !auth.iter().any(|(k, _)| ["u", "p", "t", "s"].contains(k)),
            "Navidrome refuses a key with other credentials"
        );
    }

    #[test]
    fn base_url_keeps_subpath() {
        let c =
            Client::new("https://example.com/navidrome", Credentials { username: "u".into(), password: "p".into() })
                .unwrap();
        assert_eq!(c.base.join("rest/ping").unwrap().as_str(), "https://example.com/navidrome/rest/ping");
    }
}
