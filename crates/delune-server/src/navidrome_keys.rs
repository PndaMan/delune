//! Navidrome API keys delune holds for people, so Explore can read their plays.
//!
//! Subsonic only tells someone their own play counts, and delune keeps no passwords.
//! So when someone signs in, delune uses the password they just typed, once, to make
//! them a Navidrome API key (a player called "delune" in their "Players & API keys"),
//! then forgets the password. The key reads their plays from then on. They can revoke
//! it in Navidrome; delune drops it when they're removed or sign out everywhere.
//!
//! Keys are sealed with AES-256-GCM (the username as associated data, so one person's
//! sealed key can't be passed off as another's) under a key kept in
//! `<data dir>/navidrome-keys.secret`, readable by delune only. The database alone,
//! or a backup of it, doesn't reveal them; a backup restored elsewhere just means
//! everyone signs in again. Keys never appear in logs, `Debug` output or responses.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::store::Database;

const STORE_KEY: &str = "navidrome-keys";
const SECRET_FILE: &str = "navidrome-keys.secret";
/// What the key is called in the person's "Players & API keys".
pub const PLAYER_NAME: &str = "delune";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

#[derive(Clone, Serialize, Deserialize)]
struct Sealed {
    /// Navidrome's id for the player that holds the key, for revoking it.
    player: String,
    /// Nonce then ciphertext, base64.
    key: String,
}

/// Whether Navidrome makes keys at all: unknown until delune has tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Support {
    #[default]
    Unknown,
    Yes,
    /// Older than 0.65, or the key didn't work once made.
    No,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    keys: BTreeMap<String, Sealed>,
    #[serde(default)]
    support: Support,
}

/// Everyone's keys, sealed.
pub struct NavidromeKeys {
    store: Option<Arc<Database>>,
    cipher: LessSafeKey,
    saved: Mutex<Saved>,
}

impl std::fmt::Debug for NavidromeKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavidromeKeys").field("people", &self.people()).finish_non_exhaustive()
    }
}

impl Default for NavidromeKeys {
    fn default() -> Self {
        Self::with_secret(None, &random_bytes::<32>())
    }
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the operating system's random number generator is unavailable");
    bytes
}

/// A new Navidrome API key: `nds_` and 22 letters and digits, each equally likely.
#[must_use]
pub fn new_key() -> String {
    let mut key = String::from(delune_navidrome::API_KEY_PREFIX);
    while key.len() < delune_navidrome::API_KEY_PREFIX.len() + 22 {
        for b in random_bytes::<32>() {
            // 248 = 4 × 62: dropping the bytes above keeps every character equally likely.
            if b < 248 && key.len() < delune_navidrome::API_KEY_PREFIX.len() + 22 {
                key.push(char::from(ALPHABET[usize::from(b) % ALPHABET.len()]));
            }
        }
    }
    key
}

/// The sealing key from `dir`, made on first use. `None` when it can't be read or
/// written, and the keys then live only until delune restarts.
fn load_secret(dir: &Path) -> Option<[u8; 32]> {
    let path = dir.join(SECRET_FILE);
    if let Ok(bytes) = std::fs::read(&path) {
        return <[u8; 32]>::try_from(bytes.as_slice()).ok();
    }
    let secret = random_bytes::<32>();
    std::fs::create_dir_all(dir).ok()?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path).ok()?;
    std::io::Write::write_all(&mut file, &secret).ok()?;
    Some(secret)
}

impl NavidromeKeys {
    /// Keys saved in `db`, sealed with the secret in `data_dir`.
    #[must_use]
    pub fn open(db: &Arc<Database>, data_dir: &Path) -> Self {
        let Some(secret) = load_secret(data_dir) else {
            tracing::warn!(
                "couldn't keep a secret for Navidrome keys; Explore will need people to sign in again after a restart"
            );
            return Self::with_secret(None, &random_bytes::<32>());
        };
        Self::with_secret(Some(db.clone()), &secret)
    }

    fn with_secret(store: Option<Arc<Database>>, secret: &[u8; 32]) -> Self {
        let saved = store.as_ref().and_then(|db| db.load(STORE_KEY)).unwrap_or_default();
        let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, secret).expect("32 bytes is an AES-256 key"));
        Self { store, cipher, saved: Mutex::new(saved) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Saved> {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, saved: &Saved) {
        if let Some(db) = &self.store {
            db.save(STORE_KEY, saved);
        }
    }

    fn seal(&self, username: &str, key: &str) -> Option<String> {
        let nonce = random_bytes::<NONCE_LEN>();
        let mut data = key.as_bytes().to_vec();
        self.cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(username.as_bytes()), &mut data)
            .ok()?;
        let mut out = nonce.to_vec();
        out.extend(data);
        Some(STANDARD.encode(out))
    }

    fn unseal(&self, username: &str, sealed: &str) -> Option<String> {
        let bytes = STANDARD.decode(sealed).ok()?;
        let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut data = data.to_vec();
        let plain = self.cipher.open_in_place(nonce, Aad::from(username.as_bytes()), &mut data).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }

    /// `username`'s key, if delune holds one that still opens.
    #[must_use]
    pub fn key(&self, username: &str) -> Option<String> {
        let sealed = self.lock().keys.get(username).map(|s| s.key.clone())?;
        self.unseal(username, &sealed)
    }

    /// Whether delune holds a key for `username`.
    #[must_use]
    pub fn has(&self, username: &str) -> bool {
        self.key(username).is_some()
    }

    /// Everyone delune holds a key for.
    #[must_use]
    pub fn people(&self) -> Vec<String> {
        self.lock().keys.keys().cloned().collect()
    }

    /// Keep `key` for `username`, held by Navidrome player `player`. Returns the player
    /// of a key it replaces, to revoke.
    pub fn set(&self, username: &str, player: &str, key: &str) -> Option<String> {
        let sealed = self.seal(username, key)?;
        let mut saved = self.lock();
        let old = saved.keys.insert(username.to_owned(), Sealed { player: player.to_owned(), key: sealed });
        saved.support = Support::Yes;
        self.save(&saved);
        old.map(|o| o.player).filter(|p| p != player)
    }

    /// Drop `username`'s key. Returns its player, to revoke in Navidrome.
    pub fn remove(&self, username: &str) -> Option<String> {
        let mut saved = self.lock();
        let old = saved.keys.remove(username)?;
        self.save(&saved);
        Some(old.player)
    }

    #[must_use]
    pub fn support(&self) -> Support {
        self.lock().support
    }

    pub fn set_support(&self, support: Support) {
        let mut saved = self.lock();
        if saved.support != support {
            saved.support = support;
            self.save(&saved);
        }
    }

    /// What's stored, for tests checking no key is readable in it.
    #[cfg(test)]
    pub(crate) fn stored_json(&self) -> String {
        serde_json::to_string(&*self.lock()).unwrap_or_default()
    }
}

/// Make `username` a key with the password they just signed in with, in the
/// background so signing in doesn't wait. Does nothing when delune already holds one
/// or they're delune's own Navidrome account, whose plays it reads anyway. The password
/// is dropped once Navidrome has answered.
pub fn mint(app: &AppState, url: &str, username: &str, password: String) {
    let own = app.navidrome_account.as_ref().is_some_and(|(_, own)| own.eq_ignore_ascii_case(username));
    if own || app.navidrome_keys.has(username) {
        return;
    }
    let (app, url, username) = (app.clone(), url.to_owned(), username.to_owned());
    tokio::spawn(async move {
        let credentials = delune_navidrome::Credentials { username: username.clone(), password };
        let Ok(client) = delune_navidrome::Client::new(&url, credentials) else { return };
        let key = new_key();
        let player = match client.create_api_key(PLAYER_NAME, &key).await {
            Ok(player) => player,
            Err(error) => {
                tracing::warn!(%username, %error, "couldn't make a Navidrome API key; Explore can't see their plays");
                return;
            }
        };
        // A Navidrome older than 0.65 takes the player but not the key: check it works.
        let works = match delune_navidrome::Client::with_api_key(&url, &username, &key) {
            Ok(keyed) => keyed.ping().await.is_ok(),
            Err(_) => false,
        };
        if !works {
            app.navidrome_keys.set_support(Support::No);
            let _ = client.delete_player(&player).await;
            tracing::warn!(%username, "Navidrome doesn't take API keys (it needs 0.65 or later); Explore can't see their plays");
            return;
        }
        if let Some(old) = app.navidrome_keys.set(&username, &player, &key) {
            let _ = client.delete_player(&old).await;
        }
        tracing::info!(%username, "made a Navidrome API key for Explore");
        crate::explore::rebuild(&app, &username);
    });
}

/// Forget `username`'s key and revoke it in Navidrome, in the background. Revoking
/// needs delune's Navidrome account to be an admin; if it isn't, the key stays listed
/// in their "Players & API keys" for them to remove.
pub fn drop_key(app: &AppState, username: &str) {
    let Some(player) = app.navidrome_keys.remove(username) else { return };
    crate::events::changed(app, crate::events::Topic::Explore);
    let Some(navidrome) = app.navidrome.clone() else { return };
    let username = username.to_owned();
    tokio::spawn(async move {
        match navidrome.delete_player(&player).await {
            Ok(()) => tracing::info!(%username, "revoked their Navidrome API key"),
            // Already gone with them, or revoked by them.
            Err(e) if e.is_not_found() => {}
            Err(error) => tracing::warn!(%username, %error, "couldn't revoke their Navidrome API key"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_look_like_navidromes_and_differ() {
        let key = new_key();
        assert!(delune_navidrome::is_api_key(&key), "{key}");
        assert_ne!(new_key(), key);
    }

    #[test]
    fn keys_are_sealed_and_bound_to_their_owner() {
        let keys = NavidromeKeys::default();
        let key = new_key();
        assert_eq!(keys.set("sam", "p1", &key), None);
        assert_eq!(keys.key("sam").as_deref(), Some(key.as_str()));
        let stored = keys.stored_json();
        assert!(!stored.contains(&key) && !stored.contains("nds_"), "only sealed keys are stored");
        assert!(!format!("{keys:?}").contains("nds_"));

        // Sam's sealed key moved to Ann doesn't open.
        let sealed = keys.lock().keys["sam"].clone();
        keys.lock().keys.insert("ann".into(), sealed);
        assert_eq!(keys.key("ann"), None);

        assert_eq!(keys.set("sam", "p2", &new_key()), Some("p1".into()), "the old player is handed back to revoke");
        assert_eq!(keys.remove("sam"), Some("p2".into()));
        assert!(!keys.has("sam"));
        assert_eq!(keys.support(), Support::Yes);
    }

    #[test]
    fn the_secret_survives_restarts_and_is_private() {
        let dir = std::env::temp_dir().join(format!("delune-keys-{}", crate::store::new_id("t")));
        let db = Arc::new(Database::open(&dir).unwrap());
        let key = new_key();
        NavidromeKeys::open(&db, &dir).set("sam", "p1", &key);
        assert_eq!(NavidromeKeys::open(&db, &dir).key("sam").as_deref(), Some(key.as_str()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(dir.join(SECRET_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Without the secret (a database restored elsewhere), keys just don't open.
        std::fs::remove_file(dir.join(SECRET_FILE)).unwrap();
        assert_eq!(NavidromeKeys::open(&db, &dir).key("sam"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
