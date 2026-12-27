//! Uploads in pieces against what goes wrong on the way: pieces cut off, sent twice, sent out of
//! place or damaged, the server restarting, the same file picked twice, odd names, a finish whose
//! answer was lost. Whatever happens, an upload is finished whole or not at all.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine as _;
use http_body_util::BodyExt as _;
use serde_json::Value;
use sha2::Digest as _;
use tower::ServiceExt as _;

use super::{MAX_CHUNK, MAX_SESSION_FILES, gather, sessions_dir, slot};
use crate::AppState;

struct World {
    app: AppState,
    root: std::path::PathBuf,
    sam: String,
    kim: String,
    lee: String,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn world(name: &str) -> World {
    use delune_core::api::Permissions;
    let base = std::env::var_os("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    let root = base.join(format!("delune-uploads-{name}-{}", std::process::id()));
    let accounts = Arc::new(crate::accounts::Accounts::in_memory(Some("http://navidrome.invalid".into())));
    let (sam, _) = accounts.signed_in("sam", false);
    let (kim, _) = accounts.signed_in("kim", false);
    let (lee, _) = accounts.signed_in("lee", false);
    accounts.set_person_permissions("lee", Permissions { download: false, ..Permissions::MEMBER });
    World { app: AppState { accounts, data_dir: root.join("data"), ..AppState::default() }, root, sam, kim, lee }
}

impl World {
    async fn send(
        &self,
        method: &str,
        uri: &str,
        token: &str,
        headers: &[(&str, String)],
        body: Body,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri).header("authorization", format!("Bearer {token}"));
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let response = crate::router(self.app.clone()).oneshot(request.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn start(&self, token: &str) -> (StatusCode, String) {
        let (status, session) = self.send("POST", "/api/v1/uploads/sessions", token, &[], Body::empty()).await;
        (status, session["id"].as_str().unwrap_or_default().to_owned())
    }

    async fn piece(&self, id: &str, index: usize, name: &str, offset: u64, bytes: &[u8]) -> (StatusCode, Value) {
        self.piece_with(id, index, name, offset, bytes, &[]).await
    }

    async fn piece_with(
        &self,
        id: &str,
        index: usize,
        name: &str,
        offset: u64,
        bytes: &[u8],
        headers: &[(&str, String)],
    ) -> (StatusCode, Value) {
        let name: String = name
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    char::from(b).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let uri = format!("/api/v1/uploads/sessions/{id}/files/{index}?name={name}&offset={offset}");
        self.send("PUT", &uri, &self.sam, headers, Body::from(bytes.to_vec())).await
    }

    async fn finish(&self, id: &str, token: &str, body: &Value) -> (StatusCode, Value) {
        let uri = format!("/api/v1/uploads/sessions/{id}/finish");
        let headers = [("content-type", "application/json".to_owned())];
        self.send("POST", &uri, token, &headers, Body::from(body.to_string())).await
    }

    fn received(&self, id: &str, index: usize) -> u64 {
        self.app.upload_sessions.lock().get(id).and_then(|s| s.files.get(index).map(|p| p.received)).unwrap_or(0)
    }
}

fn digest(bytes: &[u8]) -> (&'static str, String) {
    (
        "content-digest",
        format!("sha-256=:{}:", base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(bytes))),
    )
}

/// Made-up audio: what's in it doesn't matter until it's checked.
fn audio(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| u8::try_from(i % 251).unwrap_or(0).wrapping_mul(31).wrapping_add(seed)).collect()
}

#[tokio::test]
async fn a_piece_out_of_place_is_told_where_to_carry_on() {
    let w = world("offsets");
    let (_, id) = w.start(&w.sam).await;
    let song = audio(10_000, 1);
    assert_eq!(w.piece(&id, 0, "01 Glass Hours.flac", 0, &song[..4000]).await.0, StatusCode::OK);
    // Every offset but 4000 is refused with where the file ends, and adds nothing.
    for offset in [0, 1, 3999, 4001, 5000, 9999, 10_000, u64::MAX] {
        let (status, got) = w.piece(&id, 0, "01 Glass Hours.flac", offset, &song[4000..]).await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::CONFLICT, Some(4000)), "offset {offset}");
        assert_eq!(w.received(&id, 0), 4000);
    }
    let (status, got) = w.piece(&id, 0, "01 Glass Hours.flac", 4000, &song[4000..]).await;
    assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(10_000)));
    // A file nothing has arrived of starts at 0, whatever index.
    for index in [1, 7, MAX_SESSION_FILES - 1] {
        let (status, got) = w.piece(&id, index, "02 Sundial.flac", 5, b"late").await;
        assert_eq!((status, got["received"].as_u64()), (StatusCode::CONFLICT, Some(0)), "index {index}");
    }
    for index in [MAX_SESSION_FILES, MAX_SESSION_FILES + 1, usize::MAX] {
        assert_eq!(w.piece(&id, index, "x.flac", 0, b"x").await.0, StatusCode::BAD_REQUEST, "index {index}");
    }
}

/// The same piece sent again, as a phone does when its answer is lost: told it's in, never
/// written twice.
#[tokio::test]
async fn a_piece_sent_twice_is_written_once() {
    let w = world("twice");
    let (_, id) = w.start(&w.sam).await;
    let song = audio(3000, 2);
    for (offset, piece) in [(0u64, &song[..1000]), (1000, &song[1000..2000]), (2000, &song[2000..])] {
        for attempt in 0..3 {
            let (status, got) = w.piece(&id, 0, "01 Glass Hours.flac", offset, piece).await;
            let expected = if attempt == 0 { StatusCode::OK } else { StatusCode::CONFLICT };
            assert_eq!((status, got["received"].as_u64()), (expected, Some(offset + 1000)));
        }
    }
    let on_disk = std::fs::read(sessions_dir(&w.app.data_dir).join(&id).join("0")).unwrap();
    assert_eq!(on_disk, song);
}

/// A connection cut halfway through a piece: what arrived is kept, and the piece is sent on from
/// there.
#[tokio::test]
async fn a_piece_cut_off_carries_on_from_what_arrived() {
    let w = world("cut");
    let (_, id) = w.start(&w.sam).await;
    let song = audio(8000, 3);
    for cut in [1usize, 512, 2999] {
        let offset = w.received(&id, 0);
        let start = usize::try_from(offset).unwrap();
        let arrived = bytes::Bytes::copy_from_slice(&song[start..start + cut]);
        let stream = futures_util::stream::iter(vec![
            Ok::<_, std::io::Error>(arrived),
            Err(std::io::Error::new(std::io::ErrorKind::ConnectionReset, "gone")),
        ]);
        let uri = format!("/api/v1/uploads/sessions/{id}/files/0?name=01.flac&offset={offset}");
        let (status, got) = w.send("PUT", &uri, &w.sam, &[], Body::from_stream(stream)).await;
        assert_eq!((status, got["code"].as_str()), (StatusCode::BAD_REQUEST, Some("interrupted")));
        assert_eq!(w.received(&id, 0), offset + cut as u64, "what arrived counts");
        assert!(!w.app.upload_sessions.lock()[&id].busy(), "the file isn't left busy");
    }
    let offset = w.received(&id, 0);
    let (status, got) = w.piece(&id, 0, "01.flac", offset, &song[usize::try_from(offset).unwrap()..]).await;
    assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(8000)));
    let on_disk = std::fs::read(sessions_dir(&w.app.data_dir).join(&id).join("0")).unwrap();
    assert_eq!(on_disk, song, "nothing lost or doubled");
}

#[tokio::test]
async fn a_damaged_piece_is_let_go_and_sent_again() {
    let w = world("checksum");
    let (_, id) = w.start(&w.sam).await;
    let song = audio(4000, 4);
    let (first, rest) = song.split_at(2000);
    let (status, got) = w.piece_with(&id, 0, "01.flac", 0, first, &[digest(first)]).await;
    assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(2000)));

    // Damaged on the way: one byte flipped, a byte short, a byte over, another piece's digest.
    let mut flipped = rest.to_vec();
    flipped[17] ^= 1;
    let over = [rest, &[0u8][..]].concat();
    let damaged: [(&[u8], &[u8]); 4] = [(&flipped, rest), (&rest[..1999], rest), (&over, rest), (rest, first)];
    for (sent, said) in damaged {
        let (status, got) = w.piece_with(&id, 0, "01.flac", 2000, sent, &[digest(said)]).await;
        assert_eq!((status, got["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("bad-checksum")));
        assert_eq!(w.received(&id, 0), 2000, "none of it is kept");
    }
    // A checksum that can't be read is refused before anything is written.
    for header in ["sha-256=abc", "sha-256=:not base64:", "sha-256=:YWJj:", "SHA-256=::"] {
        let (status, got) = w.piece_with(&id, 0, "01.flac", 2000, rest, &[("content-digest", header.into())]).await;
        assert_eq!((status, got["code"].as_str()), (StatusCode::BAD_REQUEST, Some("bad-digest")), "{header}");
        assert_eq!(w.received(&id, 0), 2000);
    }
    // Only other algorithms: nothing to check against.
    let (status, _) =
        w.piece_with(&id, 0, "01.flac", 2000, &rest[..10], &[("content-digest", "sha-512=:AAAA:".into())]).await;
    assert_eq!(status, StatusCode::OK);
    let (status, got) = w.piece_with(&id, 0, "01.flac", 2010, &rest[10..], &[digest(&rest[10..])]).await;
    assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(4000)));
    let on_disk = std::fs::read(sessions_dir(&w.app.data_dir).join(&id).join("0")).unwrap();
    assert_eq!(on_disk, song);
}

#[tokio::test]
async fn a_piece_bigger_than_the_server_takes_keeps_nothing() {
    let w = world("too-big");
    let (_, id) = w.start(&w.sam).await;
    let big = vec![7u8; usize::try_from(MAX_CHUNK).unwrap() + 1];
    let (status, got) = w.piece(&id, 0, "01.flac", 0, &big).await;
    assert_eq!((status, got["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too-big")));
    assert_eq!(w.received(&id, 0), 0);
    let (status, got) = w.piece(&id, 0, "01.flac", 0, &big[..1000]).await;
    assert_eq!((status, got["received"].as_u64()), (StatusCode::OK, Some(1000)));
}

/// A finish that says how big each file is never makes a partial upload: it's refused with what
/// has arrived, the upload stays, and once the rest is in it finishes.
#[tokio::test]
async fn a_partial_upload_is_never_finished() {
    let w = world("partial");
    let (_, id) = w.start(&w.sam).await;
    let (one, two) = (audio(3000, 5), audio(2000, 6));
    w.piece(&id, 0, "01 Glass Hours.flac", 0, &one).await;
    w.piece(&id, 1, "02 Sundial.flac", 0, &two[..500]).await;
    let sizes = |s: &[u64]| serde_json::json!({ "title": "Glass Hours", "sizes": s });

    // Short, missing a file, a file that's more than its size, a file the sender doesn't have.
    let refused: [(&[u64], &[u64]); 5] = [
        (&[3000, 2000], &[3000, 500]),
        (&[3000, 2000, 10], &[3000, 500, 0]),
        (&[3000, 400], &[3000, 500]),
        (&[3000], &[3000, 500]),
        (&[2999, 500], &[3000, 500]),
    ];
    for (said, arrived) in refused {
        let (status, got) = w.finish(&id, &w.sam, &sizes(said)).await;
        assert_eq!((status, got["code"].as_str()), (StatusCode::CONFLICT, Some("incomplete")), "{said:?}");
        let got: Vec<u64> = got["received"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
        assert_eq!(got, arrived, "{said:?}");
        assert!(w.app.upload_sessions.lock().contains_key(&id), "the upload stays to carry on");
    }
    assert!(w.app.downloads.list().is_empty(), "no download was made of a partial upload");

    w.piece(&id, 1, "02 Sundial.flac", 500, &two[500..]).await;
    // An empty file the sender has, never sent, is whole as it is.
    let (status, job) = w.finish(&id, &w.sam, &sizes(&[3000, 2000, 0])).await;
    assert_eq!(status, StatusCode::OK, "{job}");
    assert_eq!(w.app.downloads.list().len(), 1);
}

/// The finish went through but its answer was lost: sending it again is the same job, not a
/// second upload; to anyone else the upload doesn't exist.
#[tokio::test]
async fn a_finish_sent_again_is_the_same_job() {
    let w = world("finish-twice");
    let (_, id) = w.start(&w.sam).await;
    w.piece(&id, 0, "01 Glass Hours.flac", 0, &audio(1000, 7)).await;
    let body = serde_json::json!({ "title": "Glass Hours", "sizes": [1000] });
    let (status, first) = w.finish(&id, &w.sam, &body).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    for _ in 0..3 {
        let (status, again) = w.finish(&id, &w.sam, &body).await;
        assert_eq!((status, again["id"].as_str()), (StatusCode::OK, first["id"].as_str()));
    }
    assert_eq!(w.finish(&id, &w.kim, &body).await.0, StatusCode::NOT_FOUND);
    assert_eq!(w.app.downloads.list().len(), 1, "one download, however often it's finished");
    // Its pieces are gone with it.
    assert_eq!(w.piece(&id, 0, "01 Glass Hours.flac", 1000, b"more").await.0, StatusCode::NOT_FOUND);
    // An id never started is not found.
    assert_eq!(w.finish("0123456789abcdef", &w.sam, &body).await.0, StatusCode::NOT_FOUND);
}

/// The server restarts mid-upload: the upload is gone, and says so, so the phone starts over
/// rather than finishing what's left.
#[tokio::test]
async fn a_server_restart_forgets_uploads_on_their_way() {
    let w = world("restart");
    let (_, id) = w.start(&w.sam).await;
    w.piece(&id, 0, "01.flac", 0, &audio(1000, 8)).await;
    crate::uploads::clear_sessions(&w.app.data_dir);
    let restarted = World {
        app: AppState { upload_sessions: Arc::default(), ..w.app.clone() },
        root: w.root.join("unused"),
        sam: w.sam.clone(),
        kim: w.kim.clone(),
        lee: w.lee.clone(),
    };
    let (status, got) = restarted.piece(&id, 0, "01.flac", 1000, b"rest").await;
    assert_eq!((status, got["code"].as_str()), (StatusCode::NOT_FOUND, Some("no-upload")));
    let body = serde_json::json!({ "sizes": [1004] });
    assert_eq!(restarted.finish(&id, &w.sam, &body).await.0, StatusCode::NOT_FOUND);
    assert!(!sessions_dir(&w.app.data_dir).join(&id).exists(), "its pieces are gone");
    assert!(restarted.app.downloads.list().is_empty());
}

#[tokio::test]
async fn only_someone_who_may_add_music_can_upload() {
    let w = world("refused");
    let (status, _) = w.start(&w.lee).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Signed out.
    let response = crate::router(w.app.clone())
        .oneshot(Request::post("/api/v1/uploads/sessions").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // Someone else's upload: every step looks like no upload at all.
    let (_, id) = w.start(&w.sam).await;
    let uri = format!("/api/v1/uploads/sessions/{id}/files/0?name=01.flac&offset=0");
    for token in [&w.kim, &w.lee] {
        assert_eq!(w.send("PUT", &uri, token, &[], Body::from("x")).await.0, StatusCode::NOT_FOUND);
        assert_eq!(w.finish(&id, token, &serde_json::json!({})).await.0, StatusCode::NOT_FOUND);
    }
}

/// The same file picked twice goes in once; two files that only share a name both go in.
#[test]
fn the_same_file_picked_twice_goes_in_once() {
    let w = world("duplicates");
    let dir = w.root.join("session");
    let staging = w.root.join("staging");
    std::fs::create_dir_all(&dir).unwrap();
    let (song, other) = (audio(500, 9), audio(500, 10));
    let files: Vec<(&str, &[u8])> = vec![
        ("01 Glass Hours.flac", &song),
        ("01 Glass Hours.flac", &song),
        ("Disc 2/01 GLASS HOURS.flac", &song),
        ("01 Glass Hours.flac", &other),
        ("02 Sundial.flac", &song[..499]),
        ("cover.jpg", b"jpg"),
        ("cover.jpg", b"jpg"),
    ];
    for (i, (_, bytes)) in files.iter().enumerate() {
        std::fs::write(dir.join(i.to_string()), bytes).unwrap();
    }
    let listed: Vec<(String, u64)> = files.iter().map(|(n, b)| ((*n).to_owned(), b.len() as u64)).collect();
    gather(&dir, &listed, &staging).unwrap();
    let mut staged: Vec<String> =
        std::fs::read_dir(&staging).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    staged.sort();
    assert_eq!(staged, ["01 Glass Hours (2).flac", "01 Glass Hours.flac", "02 Sundial.flac", "cover.jpg"]);
    assert_eq!(std::fs::read(staging.join("01 Glass Hours (2).flac")).unwrap(), other);
}

/// Names as phones, PCs and zips have them: each lands inside the staging folder, under a name
/// a file system takes, never hidden, never on top of another.
#[test]
fn odd_file_names_land_safely() {
    let staging = Path::new("/staging");
    let long = "Ä".repeat(200);
    let names: Vec<String> = [
        "01 Glass Hours.flac",
        "../../etc/passwd.flac",
        "..\\..\\boot.flac",
        "/abs/path/02 Sundial.flac",
        "C:\\Music\\03 Velvet Noon.flac",
        "CD1\\01 Glass Hours.flac",
        "cd2/01 glass hours.flac",
        "Glass: Hours?.flac",
        "Glass <Hours>|*.flac",
        "Glass \"Hours\".flac",
        "tab\there.flac",
        "new\nline.flac",
        "nul\0byte.flac",
        "  spaced  .flac",
        "Café Brindle.flac",
        "Cafe\u{301} Brindle\u{300}.flac",
        "ＧＬＡＳＳ.flac",
        "ひかり.flac",
        "🎵 emoji.flac",
        "song.FLAC",
        "song.tar.gz.flac",
        "no extension",
        "trailing.dot.",
        "%20encoded%2F.flac",
        "100% & more #1.flac",
        "a+b=c.flac",
        "CON.flac",
        "-dash first.flac",
        "Very long \u{200b}zero width.flac",
        &format!("{long}.flac"),
        &format!("{long}{long}.flac"),
        &format!("short.{}", "x".repeat(300)),
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let mut taken = HashSet::new();
    let mut seen = HashSet::new();
    for name in &names {
        let Some(path) = slot(staging, &mut taken, name) else { panic!("{name:?} has a place") };
        assert_eq!(path.parent(), Some(staging), "{name:?} stays inside");
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(file.len() <= 255, "{name:?}: {} bytes", file.len());
        assert!(!file.starts_with('.') && !file.is_empty(), "{name:?} isn't hidden");
        assert!(
            !file.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')),
            "{name:?}: {file:?}"
        );
        assert!(seen.insert(file.to_lowercase()), "{name:?} lands on another file");
    }
    // Long names keep their extension.
    let cut = slot(staging, &mut HashSet::new(), &format!("{long}{long}.flac")).unwrap();
    assert!(cut.to_string_lossy().ends_with(".flac"));
    // Hidden files and shadows aren't music.
    for hidden in [".hidden.flac", "Album/._01.flac", "", "/", "   "] {
        assert_eq!(slot(staging, &mut HashSet::new(), hidden), None, "{hidden:?}");
    }
}

/// The same odd names through the whole upload: what was sent is what's staged.
#[tokio::test]
async fn odd_file_names_go_up_whole() {
    let w = world("names");
    let (_, id) = w.start(&w.sam).await;
    let names = ["100% & more #1.flac", "a+b=c.flac", "Café Brindle.flac", "ひかり.flac", "Glass: Hours?.flac"];
    for (i, name) in names.iter().enumerate() {
        let (status, _) = w.piece(&id, i, name, 0, &audio(100, 11)).await;
        assert_eq!(status, StatusCode::OK, "{name}");
        assert_eq!(w.app.upload_sessions.lock()[&id].files[i].name, *name, "the name arrives as sent");
    }
}
