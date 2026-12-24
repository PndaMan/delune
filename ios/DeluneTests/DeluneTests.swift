import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif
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
        ("/review", Destination.review),
        ("/review/abc", .review),
        ("/explore", .tab(.explore)),
        ("/profile", .settings),
        ("/downloads", .tab(.downloads)),
        ("/requests", .requests),
        ("/downloads?requests=true", .requests),
        ("/wishlist", .wishlist),
        ("/?wishlist=true", .wishlist),
        ("/", .tab(.search)),
        ("/settings", .settings),
        ("/settings/health", .settingsSection(.health)),
        ("/soulseek", .soulseek(.home)),
        ("/soulseek/users/vinylghost", .soulseek(.user("vinylghost"))),
        ("/soulseek/messages/VinylGhost", .soulseek(.conversation("VinylGhost"))),
        ("/soulseek/rooms/Lossless%20Lounge", .soulseek(.room("Lossless Lounge"))),
        ("/soulseek/uploads", .soulseek(.section(.uploads))),
        ("delune://open/soulseek/messages/crate.digger", .soulseek(.conversation("crate.digger"))),
        ("/history", .history),
        ("/notifications", .inbox),
        ("/radar", .radar),
        ("/artist/Four%20Tet", .artist("Four Tet")),
        ("/artist", .tab(.explore)),
        ("delune://open/soulseek/messages", .soulseek(.section(.messages))),
        ("/reviewers", .tab(.search)),
        ("delune://open/review", .review),
        ("delune://open/downloads", .tab(.downloads)),
        ("delune://open/requests", .requests),
        ("delune://open/wishlist", .wishlist),
        ("delune://open/", .tab(.search)),
        ("delune://somewhere/review", .tab(.search)),
        ("https://music.example.com/review", .review),
    ])
    func routes(link: String, expected: Destination) {
        #expect(Destination.from(link: link) == expected)
    }

    @MainActor @Test func tabsCloseSheetsAndWishlistOpensOverTheTab() {
        let router = Router()
        router.go(.inbox)
        #expect(router.sheet == .inbox)
        router.open(link: "/review")
        #expect(router.sheet == nil)
        #expect(router.tab == .downloads, "Review lives in Downloads, as Ready to check")
        #expect(router.reviewFocus == 1)
        router.openReview("job-1")
        #expect(router.tab == .downloads)
        #expect(DownloadsNavigation.shared.path == NavigationPath([DownloadsRoute.review("job-1")]))
        router.open(link: "/settings")
        #expect(router.sheet == .profile, "Profile opens from the avatar, over the tabs")
        router.open(link: "/profile")
        #expect(router.sheet == .profile)
        router.open(link: "/?wishlist=true")
        #expect(router.sheet == nil)
        #expect(router.tab == .downloads, "The wishlist is a page in Downloads, like History")
        #expect(DownloadsNavigation.shared.path == NavigationPath([DownloadsRoute.wishlist]))
        router.open(link: "/downloads?wishlist=true")
        #expect(DownloadsNavigation.shared.path == NavigationPath([DownloadsRoute.wishlist]))
        router.open(link: "/history")
        #expect(router.sheet == nil)
        #expect(router.tab == .downloads, "History is a page in Downloads")
        #expect(DownloadsNavigation.shared.path == NavigationPath([DownloadsRoute.history]))
        router.goHome()
        #expect(router.sheet == nil)
        #expect(router.searchReset == 1)
    }

    @MainActor @Test func soulseekLinksOpenTheThread() {
        let router = Router()
        router.go(.inbox)
        router.open(link: "/soulseek/messages/vinylghost")
        #expect(router.sheet == nil)
        #expect(router.tab == .soulseek, "Soulseek is its own tab")
        #expect(SoulseekNavigation.shared.path.isEmpty)
        #expect(router.pendingSoulseek == .conversation("vinylghost"))
        #expect(router.pendingSoulseek?.section == .messages)
        #expect(router.pendingSoulseek?.routes == [.conversation("vinylghost")])
    }

    @MainActor @Test func radarLinksOpenNewReleasesOverSearch() {
        let router = Router()
        router.go(.inbox)
        router.open(link: "/radar")
        #expect(router.sheet == nil)
        #expect(router.tab == .search)
        #expect(router.pendingPath == [.radar])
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
        #expect(me.preferences == nil, "older servers leave preferences out")
        #expect(try decode(Me?.self, "null") == nil)

        let withPreferences = try decode(Me.self, """
        {"username":"aidan","admin":false,"permissions":{"search":true,"download":true,"skip_approval":false,
         "manage":false,"request":true},"can_import":false,"mode":"navidrome",
         "appearance":{"theme":"system","accent":"moon"},"preferences":{"auto_playlists":true},"avatar":null}
        """)
        #expect(withPreferences.preferences?.autoPlaylists == true)
    }

    @Test func permissionsReadOldAndNewServers() throws {
        let old = try decode(Permissions.self, #"{"search":true,"download":true,"skip_approval":false,"manage":true,"request":true}"#)
        #expect(old.approve && old.delete && old.people && old.settings && old.soulseek, "manage meant all five")
        let split = try decode(Permissions.self, """
        {"search":true,"download":false,"skip_approval":false,"request":true,"approve":true,"delete":false,
         "people":false,"settings":false,"soulseek":true,"manage":false}
        """)
        #expect(split.approve && split.soulseek)
        #expect(!split.delete && !split.people && !split.settings && !split.manage)
        let sent = try JSONSerialization.jsonObject(with: APIClient.encoder.encode(split)) as? [String: Bool]
        #expect(sent?["skip_approval"] == false)
        #expect(sent?["soulseek"] == true)
        #expect(sent?.count == 10)
    }

    @Test func explore() throws {
        let explore = try decode(Explore.self, """
        {"status":"needs-plays","generated_at":0,"hero":null,"rows":[],"seeds":[]}
        """)
        #expect(explore.status == .needsPlays)
        #expect(explore.fromLibrary == nil, "older servers don't say")
        let library = try decode(Explore.self, """
        {"status":"needs-sign-in","generated_at":1,"hero":null,"rows":[],"seeds":[],"from_library":true,
         "reason":"key-create-failed","reason_detail":"create-failed: (403) no","reason_at":1700000000}
        """)
        #expect(library.reason == "key-create-failed")
        #expect(library.reasonDetail == "create-failed: (403) no")
        #expect(library.reasonAt == 1_700_000_000)
        #expect(library.status == .needsSignIn)
        #expect(library.fromLibrary == true)
        let row = try decode(ExploreRow.self, """
        {"kind":"more-from","seed":null,"picks":[{"id":"deezer:1","artist":"Burial","album":"Antidawn","year":2022,
         "cover":null,"deezer_album":1,"because":["Untrue"],"tracks":5,"duration_secs":2640,"state":"requested"}]}
        """)
        #expect(row.kind == .moreFrom)
        #expect(row.picks[0].state == .requested)
        #expect(row.picks[0].durationSecs == 2640)
        #expect(try decode(ExploreStatus.self, #""someday""#) == .unknown)
    }

    @Test func navidromePlaylist() throws {
        let made = try decode(NavidromePlaylist.self, """
        {"id":"p1","name":"Road trip","added":9,"missing":3}
        """)
        #expect(made.id == "p1")
        #expect(made.added == 9)
        #expect(made.summary == "Playlist made, 3 missing")
        #expect(NavidromePlaylist(id: "p", name: "x", added: 2, missing: 0).summary == "Playlist made")

        let encoded = try APIClient.encoder.encode(Preferences(autoPlaylists: true))
        #expect(String(decoding: encoded, as: UTF8.self) == #"{"auto_playlists":true}"#)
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

        guard case .started(let query, let timeout, let from) = try decode(SearchEvent.self, #"{"type":"started","query":"burial untrue","timeout_secs":20}"#)
        else { Issue.record("not started"); return }
        #expect(query == "burial untrue" && timeout == 20 && from == nil)

        guard case .started(let fixed, _, let typed) = try decode(SearchEvent.self, #"{"type":"started","query":"radiohead","timeout_secs":20,"corrected_from":"radiohed"}"#)
        else { Issue.record("not started"); return }
        #expect(fixed == "radiohead" && typed == "radiohed")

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
        #expect(Destination.from(link: inbox.items.first?.link) == .review)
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

// MARK: - Album hunts

@Suite struct HuntTests {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try APIClient.decoder.decode(T.self, from: Data(json.utf8))
    }

    private static let candidate = """
    {"id":"u/f","username":"crate","folder":"Music\\\\Burial\\\\Untrue","title":"Untrue","parent":"Burial",
     "files":[],"audio_files":12,"total_bytes":1000,"duration_secs":null,
     "quality":{"codec":"flac","bit_depth":16,"sample_rate":44100,"bitrate_kbps":null,"vbr":false},
     "quality_label":"FLAC 16/44.1","quality_rank":80,"mixed_quality":false,"has_cover":true,"free_slot":true,
     "avg_speed":1048576,"queue_length":0,"peer":null}
    """

    private static func hunt(status: String, attempts: String = "[]", options: String = "[]") -> String {
        """
        {"id":"h1","artist":"Burial","album":"Untrue","year":2007,"cover":"https://cdn.example/untrue.jpg",
         "tracks":[{"disc":1,"position":1,"title":"Untitled","duration_secs":45}],
         "requested_by":"aidan","created_at":1700000000,"status":"\(status)","min_quality":"lossless",
         "attempts":\(attempts),"options":\(options),"download_id":null,"playlist":"Night bus",
         "message":"Nobody has track 13.","last_searched":1700000100}
        """
    }

    @Test func needsPickHuntDecodes() throws {
        let attempts = """
        [{"username":"crate","folder":"Music\\\\Untrue","quality_label":"MP3 320","job_id":"j1","outcome":"faulty",
          "reason":"Track 4 is missing.","picked":false,"started_at":1700000050},
         {"username":"vinyl","folder":"U","quality_label":null,"job_id":"j2","outcome":"teleported",
          "reason":null,"started_at":1700000060}]
        """
        let options = #"[{"candidate":\#(Self.candidate),"matched":11,"expected":13,"problems":["Track 13 is missing"]}]"#
        let hunt = try decode(Hunt.self, Self.hunt(status: "needs-pick", attempts: attempts, options: options))
        #expect(hunt.status == .needsPick)
        #expect(hunt.minQuality == .lossless)
        #expect(hunt.tracks.first?.durationSecs == 45)
        #expect(hunt.attempts.map(\.outcome) == [.faulty, .unknown])
        #expect(hunt.attempts[0].reason == "Track 4 is missing.")
        #expect(hunt.attempts[1].picked == nil)
        #expect(hunt.options.first?.id == "u/f")
        #expect(hunt.options.first?.matched == 11 && hunt.options.first?.expected == 13)
        #expect(hunt.options.first?.candidate.tier == .lossless)
        #expect(hunt.options.first?.problems == ["Track 13 is missing"])
        #expect(hunt.playlist == "Night bus" && hunt.downloadId == nil)
        #expect(hunt.isActive && !hunt.isBusy && hunt.canRetry)
    }

    @Test func freeOfferDecodesAndOnlyTheAskerOrAnAdminMayGetIt() throws {
        var json = Self.hunt(status: "watching")
        json.removeLast()
        json += #","free_offer":{"source":"internet-archive","url":"https://archive.org/details/x","found_at":1},"free_declined":["bandcamp"]}"#
        let hunt = try decode(Hunt.self, json)
        #expect(hunt.freeOffer?.fetchable == true)
        #expect(hunt.freeOffer?.label == "Free FLAC on Internet Archive")
        func me(_ name: String, admin: Bool) throws -> Me {
            try decode(Me.self, """
            {"username":"\(name)","admin":\(admin),"permissions":{"search":true,"download":true,"skip_approval":false,
             "manage":false,"request":true},"can_import":false,"mode":"navidrome","avatar":null}
            """)
        }
        #expect(hunt.mayGetFree(try me("aidan", admin: false)))
        #expect(hunt.mayGetFree(try me("boss", admin: true)))
        #expect(!hunt.mayGetFree(try me("ann", admin: false)))
        #expect(!hunt.mayGetFree(nil))
        let item = try decode(InboxItem.self, #"{"id":"n","kind":"free-flac","at":1,"title":"t","detail":null,"link":null,"read":false,"hunt":"h1"}"#)
        #expect(item.hunt == "h1")
    }

    @Test func unknownStatusStillDecodes() throws {
        let hunt = try decode([Hunt].self, "[\(Self.hunt(status: "teleporting"))]").first
        #expect(hunt?.status == .unknown)
        #expect(hunt?.label == "Working on it")
    }

    private func hunt(_ status: HuntStatus, tried outcomes: [AttemptOutcome] = []) throws -> Hunt {
        var hunt = try decode(Hunt.self, Self.hunt(status: "searching"))
        hunt.status = status
        hunt.attempts = outcomes.enumerated().map { index, outcome in
            HuntAttempt(username: "u\(index)", folder: "f", qualityLabel: nil, jobId: "j\(index)", outcome: outcome,
                        reason: nil, picked: nil, startedAt: 0)
        }
        return hunt
    }

    @Test func labelsSayWhereItIs() throws {
        #expect(try hunt(.searching).label == "Looking")
        #expect(try hunt(.searching, tried: [.failed]).label == "Looking for another copy")
        #expect(try hunt(.downloading, tried: [.running]).label == "Downloading")
        #expect(try hunt(.downloading, tried: [.failed, .stalled, .running]).label == "Trying copy 3")
        #expect(try hunt(.checking).label == "Checking")
        #expect(try hunt(.review).label == "Ready to review")
        #expect(try hunt(.needsPick).label == "Pick a copy")
        #expect(try hunt(.watching).label == "Waiting for a better copy")
        #expect(try hunt(.done).label == "In your library")
        #expect(try hunt(.cancelled).label == "Stopped")
        #expect(try !hunt(.done).isActive && !hunt(.cancelled).isActive)
    }

    @Test func findsTheHuntForAnAlbumWhateverTheCase() throws {
        let going = try hunt(.downloading)
        let stopped = try hunt(.cancelled)
        #expect(HuntsModel.find(in: [going], artist: "burial", album: " UNTRUE ")?.id == "h1")
        #expect(HuntsModel.find(in: [stopped], artist: "Burial", album: "Untrue") == nil)
        #expect(HuntsModel.find(in: [going], artist: "Burial", album: "Rival Dealer") == nil)
    }

    /// A finished hunt means the library has the album, so covers, cards and the album page stop
    /// offering it again before the server's own answer catches up.
    @Test func aFinishedHuntCountsAsInTheLibrary() throws {
        let done = try hunt(.done)
        #expect(HuntsModel.finished(in: [done], artist: "burial", album: " UNTRUE "))
        #expect(!HuntsModel.finished(in: [try hunt(.downloading)], artist: "Burial", album: "Untrue"))
        #expect(!HuntsModel.finished(in: [try hunt(.cancelled)], artist: "Burial", album: "Untrue"))
        #expect(!HuntsModel.finished(in: [done], artist: "Burial", album: "Rival Dealer"))
    }

    @Test func requestsEncodeLikeTheWebUI() throws {
        let bare = try APIClient.encoder.encode(HuntRequest(artist: "Burial", album: "Untrue"))
        let object = try #require(try JSONSerialization.jsonObject(with: bare) as? [String: Any])
        #expect(Set(object.keys) == ["artist", "album", "year", "cover", "deezer_id", "tracks", "min_quality", "playlist"])
        #expect(object["year"] is NSNull && object["cover"] is NSNull)
        #expect(object["deezer_id"] is NSNull && object["playlist"] is NSNull)
        #expect((object["tracks"] as? [Any])?.isEmpty == true)
        #expect(object["min_quality"] as? String == "any")

        let album = PlaylistAlbum(artist: "Burial", album: "Untrue", year: 2007, cover: nil, deezerId: 302127,
                                  trackCount: 13, songs: ["Archangel"], inLibrary: false)
        var request = album.huntRequest(playlist: "Night bus", quality: .hiRes)
        request.tracks = [HuntTrack(disc: 1, position: 2, title: "Archangel", durationSecs: 238)]
        let full = try #require(try JSONSerialization.jsonObject(with: APIClient.encoder.encode(request)) as? [String: Any])
        #expect(full["deezer_id"] as? Int == 302127)
        #expect(full["year"] as? Int == 2007)
        #expect(full["min_quality"] as? String == "hi-res")
        #expect(full["playlist"] as? String == "Night bus")
        let track = try #require((full["tracks"] as? [[String: Any]])?.first)
        #expect(track["duration_secs"] as? Int == 238 && track["position"] as? Int == 2)

        let pick = try JSONSerialization.jsonObject(with: APIClient.encoder.encode(HuntPick(candidateId: "u/f"))) as? [String: Any]
        #expect(pick?["candidate_id"] as? String == "u/f")
    }

    @Test func playlistAlbumsDecode() throws {
        let playlist = try decode(PlaylistAlbums.self, """
        {"provider":"spotify","title":"Night bus","songs":3,
         "albums":[{"artist":"Burial","album":"Untrue","year":2007,"cover":"https://cdn.example/u.jpg",
                    "deezer_id":302127,"track_count":13,"songs":["Archangel","Near Dark"],"in_library":false},
                   {"artist":"Kode9","album":"Memories of the Future","year":null,"cover":null,"deezer_id":null,
                    "track_count":null,"songs":["Sine"],"in_library":true}],
         "unmatched":[{"title":"Mystery","artist":null,"album":null,"duration_secs":200}]}
        """)
        #expect(playlist.title == "Night bus" && playlist.songs == 3)
        #expect(playlist.albums.map(\.id) == ["302127", "kode9\nmemories of the future"])
        #expect(playlist.albums[0].songs.count == 2 && !playlist.albums[0].inLibrary)
        #expect(playlist.albums[1].inLibrary && playlist.albums[1].trackCount == nil)
        #expect(playlist.unmatched.first?.title == "Mystery")
        let batch = try decode(HuntBatch.self, #"{"started":4,"already":1}"#)
        #expect(batch == HuntBatch(started: 4, already: 1))
        let skipped = try decode(HuntBatch.self, #"{"started":4,"already":0,"in_library":8}"#)
        #expect(skipped.summary == "Getting 4, 8 in library")
        #expect(HuntBatch(started: 0, already: 0, inLibrary: 3).summary == "All in library")
    }
}

// MARK: - Connection

@Suite struct BackoffTests {
    @Test func doublesToThirtySeconds() {
        #expect((0..<7).map(ConnectionMonitor.backoff(attempt:)) == [1, 2, 4, 8, 16, 30, 30])
    }
}

@Suite struct LiveTopicTests {
    @Test func screensHearTheirTopicsAndCatchUpAfterAGap() {
        #expect(LiveTopic.matches("people", ["people"]))
        #expect(LiveTopic.matches("all", ["people"]), "a reconnect refreshes every screen")
        #expect(!LiveTopic.matches("progress", ["people"]))
        #expect(!LiveTopic.matches("chat", ["favourites"]))
    }
}

// MARK: - Demo mode

/// Every demo fixture decodes through the same typed calls the screens use.
@Suite struct DemoFixtureTests {
    let api = DemoAPI(latency: .zero)

    @Test func sessionAndLibrary() async throws {
        let me = try #require(try await api.currentSession())
        #expect(me.permissions.manage)
        #expect(try await api.health().name == "delune")
        #expect(try await !api.setup().needed)
        #expect(try await !api.radar().isEmpty)
        #expect(try await !api.recentlyAdded().isEmpty)
        #expect(try await api.libraryStats().albums > 0)
    }

    @Test func explorePicks() async throws {
        let explore = try await api.explore()
        let hero = try #require(explore.hero)
        #expect(!explore.rows.isEmpty)
        #expect(!explore.seeds.isEmpty)
        let detail = try await api.pick(hero.id)
        #expect(detail.pick.id == hero.id)
        #expect(!detail.songs.isEmpty)
        let got = try await api.getPick(hero.id)
        #expect(got.hunt?.album == hero.album)
        try await api.dismissPick(hero.id)
        try await api.undismissPick(hero.id)
        try await api.refreshExplore()
        let seed = try await api.setSeed(explore.seeds[0].key, leftOut: true)
        #expect(seed.leftOut)
    }

    @Test func downloadsReviewAndRequests() async throws {
        let jobs = try await api.downloads()
        #expect(jobs.contains { $0.status == .downloading })
        let ready = try #require(jobs.first { $0.status == .ready })
        let report = try #require(try await api.review(ready.id))
        #expect(!report.tracks.isEmpty)
        #expect(try await !api.downloadSpeeds().isEmpty)
        #expect(try await api.requests().contains { $0.status == .pending })
        #expect(try await api.hunts().contains { $0.status == .needsPick })
        #expect(try await !api.wishlist().isEmpty)
        #expect(try await api.importRelease(ready.id).imported > 0)
        try await api.stop(jobs[0].id)
    }

    @Test func searchAndCatalogue() async throws {
        #expect(try await api.classify("ok computer") == .text(query: "ok computer"))
        let music = try await api.musicSearch("radiohead")
        #expect(music.albums.first?.artist == "Radiohead")
        #expect(try await api.album(artist: "Radiohead", title: "OK Computer").tracks.count == 12)
        #expect(try await api.artwork(artist: "Burial", album: "Untrue", context: nil)?.album == "Untrue")
        var found = 0
        var finished = false
        for try await event in api.search("radiohead ok computer") {
            if case .candidates(let items) = event { found += items.count }
            if case .finished = event { finished = true }
        }
        #expect(found > 5)
        #expect(finished)
        #expect(try await api.playlistAlbums(url: "https://open.spotify.com/playlist/x").albums.count == DemoFixtures.searchPlaylist.albums.count)
    }

    @Test func inboxAndSoulseek() async throws {
        #expect(try await api.notifications().unread == 6)
        #expect(try await api.markRead(["n1"]).unread == 5)
        #expect(try await api.markRead(nil).unread == 0)
        #expect(try await api.deleteNotification("n1").items.contains { $0.id == "n1" } == false)
        #expect(try await api.weeklyDigest() == false)
        #expect(try await !api.apnsStatus().available)
        #expect(try await api.soulseekStatus().state == .online)
        #expect(try await api.soulseekStats().sharedFiles > 0)
        #expect(try await !api.favourites().isEmpty)
        #expect(try await !api.chat().conversations.isEmpty)
        #expect(try await api.soulseekUser("vinylghost").exists)
        #expect(try await !api.uploads().isEmpty)
    }

    #if canImport(UIKit)
    @Test func coversAreDrawn() async throws {
        let address = DemoCovers.address(artist: "Radiohead", album: "OK Computer")
        let url = try #require(api.resolve(address))
        let png = try await api.imageData(url)
        #expect(png.count > 1000)
    }
    #endif

    @Test func unknownEndpointsSayNotFound() async {
        await #expect(throws: APIError.self) { try await api.get("/no/such/thing", as: [String].self) }
    }
}

@Suite struct AlbumNameTests {
    @Test(arguments: [
        ("1997 - OK Computer [FLAC 24-96]", "OK Computer"),
        ("Untrue (2007) [FLAC]", "Untrue"),
        ("Rounds", "Rounds"),
        ("[FLAC]", "[FLAC]"),
        ("2020 - Punisher", "Punisher"),
    ])
    func stripsYearAndTags(folder: String, album: String) {
        #expect(Format.albumName(folder) == album)
    }
}

// MARK: - Inbox

@Suite struct InboxTests {
    private func item(_ id: String, at: Int64, title: String = "t", kind: String = "imported", detail: String? = nil,
                      read: Bool = false, actor: String? = nil) -> InboxItem {
        InboxItem(id: id, kind: kind, at: at, title: title, detail: detail, link: nil, read: read, actor: actor)
    }

    @Test func groupsByTodayYesterdayThisWeekAndEarlier() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        // Wednesday 16 December 2026, 15:00 UTC.
        let now = Date(timeIntervalSince1970: 1_797_433_200)
        let t = Int64(now.timeIntervalSince1970)
        let items = [
            item("old", at: t - 86_400 * 20),
            item("today", at: t - 60),
            item("yesterday", at: t - 86_400),
            item("week", at: t - 86_400 * 4),
            item("today2", at: t - 3600),
        ]
        let sections = InboxSection.group(items, now: now, calendar: calendar)
        #expect(sections.map(\.period) == [.today, .yesterday, .thisWeek, .earlier])
        #expect(sections[0].items.map(\.id) == ["today", "today2"], "newest first")
        #expect(sections.map(\.period.title) == ["Today", "Yesterday", "This week", "Earlier"])
        #expect(InboxSection.group([], now: now, calendar: calendar).isEmpty)
    }

    @Test func compactTimes() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        let t = Int64(now.timeIntervalSince1970)
        #expect(InboxText.time(t - 10, now: now) == "now")
        #expect(InboxText.time(t - 60 * 4, now: now) == "4m")
        #expect(InboxText.time(t - 3600 * 3, now: now) == "3h")
        #expect(InboxText.time(t - 86_400 * 2, now: now) == "2d")
        #expect(InboxText.time(t - 86_400 * 15, now: now) == "2w")
        #expect(InboxText.time(t + 30, now: now) == "now", "a server clock a little ahead")
    }

    @Test func albumLeadsAndAFewWordsSayWhatHappened() {
        func about(_ kind: String, title: String = "t", detail: String? = nil, actor: String? = nil,
                   album: String? = "Untrue", artist: String? = "Burial") -> InboxItem {
            InboxItem(id: kind, kind: kind, at: 0, title: title, detail: detail, link: nil, read: false,
                      artist: artist, album: album, actor: actor)
        }
        let added = about("imported", title: "Untrue", detail: "Added by sam", actor: "sam")
        #expect(InboxText.headline(added) == "Untrue")
        #expect(InboxText.note(added) == "Added by Sam", "first names, not usernames")
        #expect(InboxText.note(about("imported", detail: "New from Burial")) == "Added")
        #expect(InboxText.note(about("review-ready", detail: "All 11 tracks, ready for review")) == "Ready to review")
        #expect(InboxText.note(about("request-approved", detail: "Approved", actor: "aidan")) == "Approved by Aidan")
        #expect(InboxText.note(about("new-release", title: "New from Burial", detail: "Untrue")) == "New from Burial")
        #expect(InboxText.note(about("download-failed", detail: "Not found yet, still looking")) == "Not found")
        // No album: the server's own title.
        let outage = about("server-problem", title: "Soulseek offline", detail: "For 40 min", album: nil, artist: nil)
        #expect(InboxText.headline(outage) == "Soulseek offline")
        #expect(InboxText.note(outage) == "For 40 min")
        // A diary prompt keeps its words.
        #expect(InboxText.headline(about("diary-added", title: "Rate Untrue?", detail: "Burial")) == "Rate Untrue?")
    }

    @Test func requestsShowWhoAndWhatTheyWrote() {
        #expect(InboxText.note(item("a", at: 0, kind: "request-new", detail: "for the road trip!")) == "\u{201C}for the road trip!\u{201D}")
        #expect(InboxText.note(item("a", at: 0, kind: "request-new", detail: "maya: road trip", actor: "maya")) == "Maya: \u{201C}road trip\u{201D}")
        #expect(InboxText.note(item("a", at: 0, kind: "request-new", detail: "Asked by maya", actor: "maya")) == "Asked by Maya")
        #expect(InboxText.note(item("d", at: 0, kind: "request-new", detail: "  ")) == nil)
        #expect(InboxText.note(item("e", at: 0, kind: "request-declined", detail: "Declined: already have it")) == "Declined: already have it")
        #expect(InboxText.note(item("e", at: 0, kind: "request-declined", detail: "Declined")) == "Declined")
        #expect(InboxText.note(item("b", at: 0, kind: "playlist-done", detail: "6 albums ready for review.")) == "6 albums ready for review")
        #expect(InboxText.note(item("f", at: 0, kind: "free-flac", detail: "Free FLAC on Internet Archive")) == "Free FLAC on Internet Archive")
    }

    @Test func decodesWhatItsAbout() throws {
        let data = Data("""
        {"unread":1,"items":[{"id":"n1","kind":"request-new","at":1,"title":"maya asked for Untrue","detail":null,
          "link":"/downloads","read":false,"artist":"Burial","album":"Untrue","cover":null,"actor":"maya","actor_avatar":3}]}
        """.utf8)
        let inbox = try APIClient.decoder.decode(Inbox.self, from: data)
        let first = try #require(inbox.items.first)
        #expect(first.actor == "maya" && first.actorAvatar == 3 && first.album == "Untrue")
        // Older servers leave the fields out.
        let old = try APIClient.decoder.decode(Inbox.self, from: Data("""
        {"unread":0,"items":[{"id":"n1","kind":"imported","at":1,"title":"t","detail":null,"link":null,"read":true}]}
        """.utf8))
        #expect(old.items.first?.actor == nil)
    }
}

// MARK: - Error lines

@Suite struct APIErrorLineTests {
    @Test func serverWordsAreKept() {
        let error = APIError.server(status: 409, code: "in-library", message: "That album's already in your library.")
        #expect(error.localizedDescription == "That album's already in your library.")
    }

    @Test func bareStatusesBecomeOneHumanLine() {
        let gateway = APIClient.failure(status: 502, data: Data("<html>Bad Gateway</html>".utf8))
        #expect(gateway.localizedDescription == "Can't reach your server.")
        #expect(APIClient.failure(status: 500, data: Data()).localizedDescription == "Something went wrong on your server.")
        #expect(APIClient.failure(status: 403, data: Data()).localizedDescription == "You don't have permission for that.")
        // No body: a route an older server doesn't have.
        #expect(APIClient.failure(status: 404, data: Data()).localizedDescription == "Needs a newer delune server.")
        #expect(!APIClient.failure(status: 404, data: Data()).isTransient)
        let missing = APIClient.failure(status: 404, data: Data(#"{"code":"not-found","message":"Not found."}"#.utf8))
        #expect(missing.localizedDescription == "Not found.")
        for status in [400, 403, 404, 500, 502] {
            let line = APIClient.failure(status: status, data: Data()).localizedDescription
            #expect(!line.contains(String(status)))
        }
    }

    @Test func soulseekErrorsDontLeakTheLibrarysWords() {
        let line = APIError.line(status: 0, code: "soulseek-unavailable", message: "Can't search right now: not logged in.")
        #expect(line == "Soulseek isn't connected.")
    }

    @Test func swiftAndNetworkErrorsAreNeverShownRaw() {
        #expect(APIError.from(CancellationError()) == .cancelled)
        #expect(APIError.from(URLError(.cancelled)) == .cancelled)
        #expect(APIError.from(URLError(.cannotConnectToHost)) == .offline)
        struct Odd: Error {}
        let line = APIError.message(Odd())
        #expect(!line.contains("Odd"))
        #expect(!line.contains("error 1"))
        let decoding = APIError.message(DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "bad")))
        #expect(!decoding.contains("bad"))
    }

    @Test func demoFailuresReadAsTheyWouldForReal() async {
        let broken = DemoFailure.broken(path: "/wishlist").error(method: "GET", path: "/wishlist")
        #expect(broken?.localizedDescription == "Can't reach your server.")
        #expect(DemoFailure.offline.error(method: "GET", path: "/session") == nil)
        #expect(DemoFailure.forbidden(path: "/stats").error(method: "GET", path: "/radar") == nil)
    }

    #if canImport(SwiftUI)
    @Test func errorTitlesHaveNoFullStop() {
        #expect(ErrorState.title("Can't reach your server.") == "Can't reach your server")
        #expect(ErrorState.title("That didn't work. Try again.") == "That didn't work. Try again.")
        #expect(ErrorState.title("No access") == "No access")
    }
    #endif

    @Test func anOwnedAlbumCarriesItsNavidromeLink() throws {
        let json = #"{"state":"in-library","quality_label":"FLAC 16/44.1","navidrome_link":"https://music.example.com/app/#/album/a1/show"}"#
        let match = try APIClient.decoder.decode(LibraryMatch.self, from: Data(json.utf8))
        #expect(match.inLibrary)
        #expect(match.navidromeLink == "https://music.example.com/app/#/album/a1/show")
        let older = try APIClient.decoder.decode(LibraryMatch.self, from: Data(#"{"state":"not-in-library"}"#.utf8))
        #expect(older.navidromeLink == nil)
    }
}
