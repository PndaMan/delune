//! Being found and downloaded from: other people's searches reach us and get a
//! correct answer, and what we advertise can be downloaded however it's asked for.
//! Against a fake server and fake peers, over real TCP sockets on localhost.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use bytes::Bytes;
use delune_soulseek::client::{Client, Config, SessionState};
use delune_soulseek::frame::{FrameCodec, split_code};
use delune_soulseek::peer::{PeerInit, PeerMessage, SearchResponse, SharedFile, code as peer_code, direction};
use delune_soulseek::server::code;
use delune_soulseek::wire::{Reader, Writer};
use delune_soulseek::{IndexedFile, ShareIndex, UploadState};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_util::codec::Framed;

type Conn = Framed<TcpStream, FrameCodec>;
const WAIT: Duration = Duration::from_secs(10);
const ME: &str = "delune-test";
/// Decomposed, the way a folder copied from a Mac is named on disk.
const SHARED: &str = "Music\\Bjo\u{308}rk\\Homogenic\\01 Hunter.flac";

fn framed(stream: TcpStream) -> Conn {
    Framed::new(stream, FrameCodec::new(1 << 20))
}

async fn next_frame(conn: &mut Conn) -> Bytes {
    timeout(WAIT, conn.next()).await.expect("timed out waiting for a frame").expect("connection closed").unwrap()
}

async fn expect_code(conn: &mut Conn, wanted: u32) -> Vec<u8> {
    loop {
        let frame = next_frame(conn).await;
        let (message_code, body) = split_code(&frame).unwrap();
        if message_code == wanted {
            return body.to_vec();
        }
    }
}

async fn next_peer_message(conn: &mut Conn) -> PeerMessage {
    loop {
        let frame = next_frame(conn).await;
        let (message_code, body) = split_code(&frame).unwrap();
        if let Some(message) = PeerMessage::decode(message_code, body).unwrap() {
            return message;
        }
    }
}

async fn online_client() -> (Client, Conn, u16) {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    // Made up per run: the fake server checks nothing.
    let password = format!("pw-{}-{}", std::process::id(), server.local_addr().unwrap().port());
    let mut config = Config::new(ME, password);
    config.server = server.local_addr().unwrap().to_string();
    config.listen_port = Some(0);
    let client = Client::start(config);

    let (socket, _) = timeout(WAIT, server.accept()).await.unwrap().unwrap();
    let mut conn = framed(socket);
    expect_code(&mut conn, code::LOGIN).await;
    let mut ok = Writer::new();
    ok.bool(true).string("hi").ip(Ipv4Addr::LOCALHOST).string("hash").bool(false);
    conn.send(ok.finish(code::LOGIN)).await.unwrap();
    let port = u16::try_from(Reader::new(&expect_code(&mut conn, code::SET_WAIT_PORT).await).u32().unwrap()).unwrap();
    let mut state = client.state();
    timeout(WAIT, state.wait_for(|s| matches!(s, SessionState::Online { .. }))).await.unwrap().unwrap();
    (client, conn, port)
}

async fn answer_address(server: &mut Conn, username: &str, port: u16) {
    loop {
        let body = expect_code(server, code::GET_PEER_ADDRESS).await;
        if Reader::new(&body).string().unwrap() == username {
            break;
        }
    }
    let mut w = Writer::new();
    w.string(username).ip(Ipv4Addr::LOCALHOST).u32(u32::from(port)).u32(0).u16(0);
    server.send(w.finish(code::GET_PEER_ADDRESS)).await.unwrap();
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("delune-findable-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn share(dir: &std::path::Path, data: &[u8]) -> ShareIndex {
    let disk_path = dir.join("01 Hunter.flac");
    std::fs::write(&disk_path, data).unwrap();
    ShareIndex::new(vec![IndexedFile {
        file: SharedFile {
            path: SHARED.into(),
            size: data.len() as u64,
            extension: "flac".into(),
            bitrate_kbps: None,
            duration_secs: Some(255),
            vbr: false,
            sample_rate: Some(44_100),
            bit_depth: Some(16),
        },
        disk_path,
    }])
}

/// The search response that arrives when we connect to `searcher` to answer them.
async fn answer_from(listener: &TcpListener) -> SearchResponse {
    let (socket, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
    let mut conn = framed(socket);
    let init = PeerInit::decode(&next_frame(&mut conn).await).unwrap();
    assert!(matches!(init, PeerInit::PeerInit { ref username, ref kind, .. } if username == ME && kind == "P"));
    SearchResponse::decode(&expect_code(&mut conn, peer_code::SEARCH_RESPONSE).await).unwrap()
}

/// Without a parent we're the root of our own branch. Saying so lets the server send
/// searches straight to us; before, delune only said "no parent", and searches
/// reached it only once a suggested parent worked out.
#[tokio::test]
async fn a_client_without_a_parent_is_its_own_branch_root_and_answers_searches_the_server_sends() {
    let (client, mut server, _) = online_client().await;
    let dir = temp_dir("root");
    client.set_share_index(share(&dir, b"flac"));

    let (mut no_parent, mut root, mut level, mut stats, mut counts) = (false, false, false, false, false);
    while !(no_parent && root && level && stats && counts) {
        let frame = next_frame(&mut server).await;
        let (message_code, body) = split_code(&frame).unwrap();
        let mut r = Reader::new(body);
        match message_code {
            code::HAVE_NO_PARENT => no_parent |= r.bool().unwrap(),
            code::BRANCH_ROOT => root |= r.string().unwrap() == ME,
            code::BRANCH_LEVEL => level |= r.u32().unwrap() == 0,
            code::GET_USER_STATS => stats |= r.string().unwrap() == ME,
            // Our share counts, once the index is in.
            code::SHARED_FOLDERS_FILES => counts |= (r.u32().unwrap(), r.u32().unwrap()) == (1, 1),
            _ => {}
        }
    }

    // The server's measure of our upload speed goes into search results.
    let mut w = Writer::new();
    w.string(ME).u32(123_456).u32(10).u32(0).u32(1).u32(1);
    server.send(w.finish(code::GET_USER_STATS)).await.unwrap();

    // A search embedded in a server message, as branch roots get them. Composed
    // accents and other case than the decomposed name on disk.
    let mut search = Writer::new();
    search.u8(3).u32(49).string("far-away").u32(777).string("BJÖRK hunter");
    server.send(search.finish(code::EMBEDDED_MESSAGE)).await.unwrap();

    let searcher = TcpListener::bind("127.0.0.1:0").await.unwrap();
    answer_address(&mut server, "far-away", searcher.local_addr().unwrap().port()).await;
    let response = answer_from(&searcher).await;
    assert_eq!((response.username.as_str(), response.token), (ME, 777));
    assert_eq!(response.files.len(), 1);
    assert_eq!(response.files[0].path, SHARED, "the path exactly as we share it");
    assert!(response.free_slot, "nothing is uploading, so a slot is free");
    assert_eq!((response.avg_speed, response.queue_length), (123_456, 0));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Room and user searches arrive from the server as plain searches; the words can
/// be in folder names and carry accents the file name doesn't.
#[tokio::test]
async fn answers_server_searches_by_folder_words_without_accents() {
    let (client, mut server, _) = online_client().await;
    let dir = temp_dir("folder-words");
    client.set_share_index(share(&dir, b"flac"));

    let mut w = Writer::new();
    w.string("seeker").u32(4243).string("bjork homogenic -live");
    server.send(w.finish(code::FILE_SEARCH)).await.unwrap();

    let searcher = TcpListener::bind("127.0.0.1:0").await.unwrap();
    answer_address(&mut server, "seeker", searcher.local_addr().unwrap().port()).await;
    let response = answer_from(&searcher).await;
    assert_eq!((response.token, response.files.len()), (4243, 1));
    assert_eq!(response.files[0].path, SHARED);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Some clients search a user's shares by asking them directly.
#[tokio::test]
async fn answers_a_search_a_peer_sends_directly() {
    let (client, _server, port) = online_client().await;
    let dir = temp_dir("direct");
    client.set_share_index(share(&dir, b"flac"));

    let mut peer = framed(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    peer.send(PeerInit::PeerInit { username: "browser".into(), kind: "P".into(), token: 0 }.encode()).await.unwrap();
    peer.send(PeerMessage::FileSearchRequest { token: 31, query: "hunter".into() }.encode()).await.unwrap();
    let response = SearchResponse::decode(&expect_code(&mut peer, peer_code::SEARCH_RESPONSE).await).unwrap();
    assert_eq!((response.token, response.files.len()), (31, 1));
    assert_eq!(response.files[0].path, SHARED);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A download asked for with `/` separators, other case and composed accents still
/// finds the advertised file, and the transfer uses the name as they asked for it,
/// which is the name their client is waiting on.
#[tokio::test]
async fn a_queued_file_asked_for_in_another_form_is_accepted_and_sent() {
    let (client, mut server, port) = online_client().await;
    let dir = temp_dir("upload");
    let data: Vec<u8> = (0..120_000).map(|i| u8::try_from(i % 239).unwrap()).collect();
    client.set_share_index(share(&dir, &data));
    let mut changes = client.uploads_changed();
    let asked = "music/Björk/homogenic/01 hunter.flac";

    let downloader = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut peer = framed(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    peer.send(PeerInit::PeerInit { username: "listener".into(), kind: "P".into(), token: 0 }.encode()).await.unwrap();
    peer.send(PeerMessage::QueueUpload { filename: asked.into() }.encode()).await.unwrap();

    let PeerMessage::TransferRequest { direction: dir_code, token, filename, size } =
        next_peer_message(&mut peer).await
    else {
        panic!("expected a transfer request")
    };
    assert_eq!((dir_code, filename.as_str(), size), (direction::UPLOAD, asked, Some(data.len() as u64)));
    peer.send(PeerMessage::TransferResponse { token, allowed: true, reason: None }.encode()).await.unwrap();

    answer_address(&mut server, "listener", downloader.local_addr().unwrap().port()).await;
    let (socket, _) = timeout(WAIT, downloader.accept()).await.unwrap().unwrap();
    let mut file_conn = framed(socket);
    let init = PeerInit::decode(&next_frame(&mut file_conn).await).unwrap();
    assert!(matches!(init, PeerInit::PeerInit { ref kind, .. } if kind == "F"));
    let parts = file_conn.into_parts();
    let (mut raw, mut buffered) = (parts.io, parts.read_buf.to_vec());
    while buffered.len() < 4 {
        let mut chunk = [0u8; 4];
        let n = timeout(WAIT, raw.read(&mut chunk)).await.unwrap().unwrap();
        buffered.extend_from_slice(&chunk[..n]);
    }
    assert_eq!(u32::from_le_bytes(buffered[..4].try_into().unwrap()), token);
    raw.write_all(&0u64.to_le_bytes()).await.unwrap();
    let mut received = vec![0u8; data.len()];
    timeout(WAIT, raw.read_exact(&mut received)).await.unwrap().unwrap();
    assert_eq!(received, data);
    drop(raw);

    let done = timeout(WAIT, async {
        loop {
            if let Some(upload) = client.uploads().into_iter().find(|u| u.filename == asked)
                && upload.state.is_finished()
            {
                return upload.state;
            }
            changes.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(done, UploadState::Completed { bytes: data.len() as u64 });
    std::fs::remove_dir_all(dir).unwrap();
}
