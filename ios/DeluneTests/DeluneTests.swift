import Foundation
import Testing

@testable import Delune

// MARK: - Pairing input

@Suite struct PairingLinkTests {
    @Test func pairLinkCarriesServerAndCode() {
        let link = "delune://pair?server=http%3A%2F%2F192.168.1.20%3A7474&code=k7qf-2mxp"
        #expect(PairingLink.server(from: link) == "http://192.168.1.20:7474")
        #expect(PairingLink.code(from: link) == "K7QF-2MXP")
        #expect(PairingLink.candidates(link).first?.absoluteString == "http://192.168.1.20:7474")
        #expect(PairingLink.isPairingLink(URL(string: link)!))
    }

    @Test func connectLinkHasNoCode() {
        let link = "delune://connect?server=https%3A%2F%2Fmusic.example.com%2Fdelune"
        #expect(PairingLink.server(from: link) == "https://music.example.com/delune")
        #expect(PairingLink.code(from: link) == nil)
        #expect(PairingLink.candidates(link).first?.absoluteString == "https://music.example.com/delune")
    }

    @Test func openLinksAreNotPairing() {
        #expect(!PairingLink.isPairingLink(URL(string: "delune://open/review")!))
        #expect(PairingLink.server(from: "delune://open/review") == nil)
    }

    @Test func bareHostTriesDelunesPortAndProxyPath() {
        let tried = PairingLink.candidates("music.home").map(\.absoluteString)
        #expect(tried == [
            "http://music.home",
            "http://music.home:7474",
            "http://music.home/delune",
            "https://music.home/delune",
        ])
    }

    @Test func httpsNeverFallsBackToHttp() {
        let tried = PairingLink.candidates("https://delune.example.com/").map(\.absoluteString)
        #expect(tried == [
            "https://delune.example.com",
            "https://delune.example.com:7474",
            "https://delune.example.com/delune",
        ])
    }

    @Test func pastedWebAddressesLoseTheirPath() {
        let tried = PairingLink.candidates("http://10.0.0.5:7474/api/v1/health?x=1").map(\.absoluteString)
        #expect(tried.first == "http://10.0.0.5:7474")
    }

    @Test func junkIsRejected() {
        #expect(PairingLink.candidates("").isEmpty)
        #expect(PairingLink.candidates("not an address").isEmpty)
        #expect(PairingLink.candidates("ftp://host").isEmpty)
        #expect(PairingLink.candidates("delune://pair?code=ABCD").isEmpty)
    }
}

// MARK: - Deep links

@Suite struct DestinationTests {
    @Test(arguments: [
        ("/review", Destination.tab(.review)),
        ("/review/abc", .tab(.review)),
        ("/downloads", .tab(.downloads)),
        ("/requests", .tab(.downloads)),
        ("/wishlist", .wishlist),
        ("/?wishlist=true", .wishlist),
        ("/", .tab(.search)),
        ("/settings", .settings),
        ("/settings/health", .settings),
        ("/reviewers", .tab(.search)),
        ("delune://open/review", .tab(.review)),
        ("delune://open/downloads", .tab(.downloads)),
        ("delune://open/requests", .tab(.downloads)),
        ("delune://open/wishlist", .wishlist),
        ("delune://open/", .tab(.search)),
        ("delune://somewhere/review", .tab(.search)),
        ("https://music.example.com/review", .tab(.review)),
    ])
    func routes(link: String, expected: Destination) {
        #expect(Destination.from(link: link) == expected)
    }

    @Test func missingLinkGoesHome() {
        #expect(Destination.from(link: nil) == .tab(.search))
        #expect(Destination.from(link: "") == .tab(.search))
    }
}

// MARK: - Server-Sent Events

@Suite struct SSEParserTests {
    @Test func eventsEndAtBlankLines() {
        var parser = SSEParser()
        #expect(parser.feed(": keep-alive") == nil)
        #expect(parser.feed("") == nil)
        #expect(parser.feed("data: downloads") == nil)
        #expect(parser.feed("") == "downloads")
        #expect(parser.feed("data:{\"a\":1}\r") == nil)
        #expect(parser.feed("data: more") == nil)
        #expect(parser.feed("\r") == "{\"a\":1}\nmore")
    }
}

// MARK: - Decoding

@Suite struct DecodingTests {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try APIClient.decoder.decode(T.self, from: Data(json.utf8))
    }

    @Test func me() throws {
        let me = try decode(Me.self, """
        {"username":"aidan","admin":true,"permissions":{"search":true,"download":true,"skip_approval":false,
         "manage":true,"request":true},"can_import":true,"mode":"navidrome",
         "appearance":{"theme":"system","accent":"moon"},"avatar":null,"token":"abc"}
        """)
        #expect(me.username == "aidan")
        #expect(me.permissions.skipApproval == false)
        #expect(me.canImport)
        #expect(me.mode == .navidrome)
        #expect(me.token == "abc")
        #expect(try decode(Me?.self, "null") == nil)
    }

    @Test func searchEvents() throws {
        let candidate = """
        {"id":"u/f","username":"u","folder":"Music\\\\Burial\\\\Untrue","title":"Untrue","parent":"Burial",
         "files":[{"path":"Music\\\\Burial\\\\Untrue\\\\01 Untitled.flac","name":"01 Untitled.flac","size":1000,
           "audio":true,"quality":{"codec":"flac","bit_depth":24,"sample_rate":96000,"bitrate_kbps":null,"vbr":false},
           "quality_label":"FLAC 24/96","duration_secs":45.2}],
         "audio_files":1,"total_bytes":1000,"duration_secs":45.2,
         "quality":{"codec":"flac","bit_depth":24,"sample_rate":96000,"bitrate_kbps":null,"vbr":false},
         "quality_label":"FLAC 24/96","quality_rank":90,"mixed_quality":false,"has_cover":true,"free_slot":true,
         "avg_speed":1048576,"queue_length":0,"peer":null}
        """
        guard case .candidates(let items) = try decode(SearchEvent.self, #"{"type":"candidates","items":[\#(candidate)]}"#)
        else { Issue.record("not candidates"); return }
        #expect(items.first?.tier == .hiRes)
        #expect(items.first?.files.first?.durationSecs == 45.2)

        guard case .started(let query, let timeout) = try decode(SearchEvent.self, #"{"type":"started","query":"burial untrue","timeout_secs":20}"#)
        else { Issue.record("not started"); return }
        #expect(query == "burial untrue" && timeout == 20)

        guard case .failed(let error) = try decode(SearchEvent.self, #"{"type":"failed","error":{"code":"search-excluded","message":"No."}}"#)
        else { Issue.record("not failed"); return }
        #expect(error.code == "search-excluded")

        guard case .resolved(let link) = try decode(SearchEvent.self, """
        {"type":"resolved","link":{"provider":"spotify","kind":"playlist","title":"Mix","artist":null,"album":null,
         "year":null,"tracks":[{"title":"Song","artist":"A, B","album":"LP","duration_secs":200}],"query":"Mix",
         "upc":null,"isrc":null,"musicbrainz":null}}
        """) else { Issue.record("not resolved"); return }
        #expect(link.isPlaylist && link.tracks.count == 1)

        if case .unknown = try decode(SearchEvent.self, #"{"type":"something-new"}"#) {} else {
            Issue.record("unknown events should decode")
        }
    }

    @Test func classification() throws {
        #expect(try decode(Classification.self, #"{"kind":"text","query":"burial"}"#) == .text(query: "burial"))
        #expect(try decode(Classification.self, #"{"kind":"link","provider":"spotify","entity":"playlist","id":"x"}"#).isLink)
        #expect(try decode(Classification.self, #"{"kind":"short-link","provider":"spotify"}"#).isLink)
    }

    @Test func downloadJob() throws {
        let jobs = try decode([DownloadJob].self, """
        [{"id":"j1","username":"u","folder":"f","title":"Untrue","parent":"Burial","created_at":1700000000,
          "status":"downloading","files":[{"path":"p","name":"01.flac","size":100,"status":"transferring","bytes":50,
          "place_in_queue":null,"error":null}],"bytes":50,"total_bytes":100,"review":"waiting","requested_by":"aidan",
          "imported_to":null,"imported_at":null,"priority":0,"waiting_for_slot":null,"error":null},
         {"id":"j2","username":"u","folder":"f","title":"T","parent":null,"created_at":1,"status":"teleporting",
          "files":[],"bytes":0,"total_bytes":0,"review":"ready","requested_by":null,"imported_to":null,
          "imported_at":null,"priority":0,"waiting_for_slot":2,"error":null}]
        """)
        #expect(jobs[0].progress == 0.5)
        #expect(jobs[0].isRunning)
        #expect(jobs[1].status == .unknown)
        #expect(JobDescription.describe(jobs[0]) == "Track 1 of 1 from u")
    }

    @Test func reviewReport() throws {
        let report = try decode(ReviewReport.self, """
        {"album_artist":"Burial","album":"Untrue","year":2007,"tracks":[{"file":"01.flac","destination":"Burial/Untrue/01.flac",
          "title":"Untitled","artist":"Burial","track":1,"disc":1,"quality":null,"quality_label":"FLAC 16/44.1",
          "duration_secs":45,"cutoff_hz":21000,"suspect_transcode":false,"problem":null,"replaces":"MP3 320","skipped":false}],
         "cover":null,"warnings":["Missing track 2"],"conflicts":[],"library_dir":"/music","blocked_reason":null}
        """)
        #expect(report.tracks.first?.replaces == "MP3 320")
        #expect(report.warnings == ["Missing track 2"])
    }

    @Test func notificationsAndPush() throws {
        let inbox = try decode(Inbox.self, """
        {"unread":1,"items":[{"id":"n1","kind":"review-ready","at":1700000000,"title":"Untrue is ready",
          "detail":null,"link":"/review","read":false}]}
        """)
        #expect(inbox.items.first?.kind == "review-ready")
        #expect(Destination.from(link: inbox.items.first?.link) == .tab(.review))
        let status = try decode(APNsStatus.self, #"{"available":false,"topic":null}"#)
        #expect(!status.available && status.topic == nil)
    }

    @Test func wishlistRequestsEncodeSnakeCase() throws {
        let data = try APIClient.encoder.encode(WishlistRequest(query: "a b", track: "b", playlist: "p", autoDownload: false, minQuality: .hiRes))
        let object = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        #expect(object?["auto_download"] as? Bool == false)
        #expect(object?["min_quality"] as? String == "hi-res")
    }
}

// MARK: - Playlist import

@Suite struct PlaylistImportTests {
    @Test func cleansEditionNotes() {
        #expect(PlaylistImport.clean("Hey Jude (Remastered 2015)") == "Hey Jude")
        #expect(PlaylistImport.clean("Song - 2011 Remaster") == "Song")
    }

    @Test func albumsAreAskedForOnce() {
        let tracks = [
            ResolvedTrack(title: "One", artist: "Artist, Guest", album: "LP (Deluxe)", durationSecs: nil),
            ResolvedTrack(title: "Two", artist: "Artist", album: "LP", durationSecs: nil),
            ResolvedTrack(title: "Loose", artist: "Other", album: nil, durationSecs: nil),
        ]
        let albums = PlaylistImport.requests(tracks: tracks, playlist: "Mix", mode: .albums, auto: true, quality: .lossless)
        #expect(albums.map(\.query) == ["Artist LP", "Other Loose"])
        #expect(albums.last?.track == "Loose")
        let songs = PlaylistImport.requests(tracks: tracks, playlist: "Mix", mode: .songs, auto: true, quality: .lossless)
        #expect(songs.count == 3)
        #expect(songs.first?.query == "Artist One")
    }
}

// MARK: - Connection

@Suite struct BackoffTests {
    @Test func doublesToThirtySeconds() {
        #expect((0..<7).map(ConnectionMonitor.backoff(attempt:)) == [1, 2, 4, 8, 16, 30, 30])
    }
}
