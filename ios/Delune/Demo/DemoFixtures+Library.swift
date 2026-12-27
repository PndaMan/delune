import Foundation

/// Demo answers for the library area: downloads, review, requests, hunts, history and
/// Settings. These routes come before the shared ones, so they win where both answer a path.
/// Empty-state screenshots (`downloads-empty`, `review-empty`) get empty lists here.
extension DemoFixtures {
    private static func libraryRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    private static var screen: DemoScreen? { DemoMode.screen }

    static var libraryRoutes: [Route] {
        [
            // Downloads, review and history
            libraryRoute("GET", "/downloads") { _ in
                let kept = (downloads + extraHistory).filter { !DemoDeleted.shared.contains($0.id) }
                return switch screen {
                case .downloadsEmpty: .ok(downloads.filter { $0.status == .imported })
                case .reviewEmpty: .ok(downloads.filter { $0.status != .ready })
                default: .ok(kept)
                }
            },
            // Adding music from the phone
            libraryRoute("POST", "/uploads/sessions") { _ in
                .ok(UploadSession(id: "demo-upload", maxChunk: 64 << 20))
            },
            libraryRoute("POST", "/uploads/sessions/:id/finish") { _ in
                .ok(downloads.first { $0.status == .downloading } ?? downloads[0])
            },
            libraryRoute("DELETE", "/uploads/sessions/:id") { _ in .empty },
            libraryRoute("GET", "/downloads/:id/review") { request in
                reviewWithFaults(job(request.segments[1]))
            },
            libraryRoute("POST", "/downloads/:id/accept-faults") { request in
                .ok(review(for: job(request.segments[1])))
            },
            libraryRoute("POST", "/downloads/:id/join") { request in
                .ok(review(for: job(request.segments[1])))
            },
            libraryRoute("GET", "/requests") { _ in
                screen == .downloadsEmpty
                    ? .ok([MusicRequest]()) : .ok(libraryRequests.filter { !DemoDeleted.shared.contains($0.id) })
            },
            libraryRoute("POST", "/requests/:id/decision") { request in
                var decided = libraryRequests.first { $0.id == request.segments[1] } ?? libraryRequests[0]
                let approve = (try? JSONSerialization.jsonObject(with: request.body ?? Data()) as? [String: Any])?["approve"] as? Bool ?? true
                decided.status = approve ? .searching : .declined
                decided.decidedBy = me.username
                decided.decidedAt = now
                return .ok(decided)
            },
            libraryRoute("POST", "/hunts/:id/free") { _ in
                var hunt = libraryHunts[0]
                hunt.freeOffer = nil
                hunt.status = .downloading
                return .ok(hunt)
            },
            libraryRoute("DELETE", "/hunts/:id/free") { _ in
                var hunt = libraryHunts[0]
                hunt.freeOffer = nil
                return .ok(hunt)
            },
            libraryRoute("GET", "/hunts") { _ in
                screen == .downloadsEmpty
                    ? .ok([Hunt]())
                    : .ok((DemoStarted.shared.hunts + libraryHunts + (screen == .playlistMissing || DemoMode.huntSheet != nil ? [missedHunt, triedHunt, refusedHunt] : [])).filter { !DemoDeleted.shared.contains($0.id) }.map { (found: Hunt) -> Hunt in
                        // A listener sees only their own (the server's `can_see`).
                        var hunt = found
                        if !me.permissions.approve { hunt.requestedBy = me.username }
                        return hunt
                    })
            },
            // Starting: the answer is the album asked for, and it stays in the list.
            libraryRoute("POST", "/hunts") { request in
                guard let hunt = startedHunt(request.body) else { return .failure(400, "bad-request", "Which album?") }
                DemoStarted.shared.add([hunt])
                return .ok(hunt)
            },
            libraryRoute("POST", "/hunts/batch") { request in
                let hunts = startedHunts(request.body)
                DemoStarted.shared.add(hunts)
                return .ok(HuntBatch(started: hunts.count, already: 0))
            },
            libraryRoute("GET", "/wishlist") { _ in
                .ok((DemoStarted.shared.wishes + wishlist).filter { !DemoDeleted.shared.contains($0.id) })
            },
            libraryRoute("POST", "/wishlist") { request in
                guard let wish = startedWish(request.body) else { return .failure(400, "bad-request", "What should it look for?") }
                DemoStarted.shared.add(wish)
                return .ok(wish)
            },

            // Account
            libraryRoute("GET", "/session/devices") { _ in .ok(devices) },
            libraryRoute("POST", "/session/devices/sign-out-others") { _ in .ok(devices.filter(\.current)) },
            libraryRoute("DELETE", "/session/devices/:id") { request in .ok(devices.filter { $0.id != request.segments[2] }) },
            libraryRoute("POST", "/session/pair-codes") { _ in
                .ok(PairCode(code: "MOON-4821", server: "https://music.example.com", expiresAt: Int64(Date().timeIntervalSince1970) + 287,
                             link: "delune://pair?server=https%3A%2F%2Fmusic.example.com&code=MOON-4821"))
            },

            // Notification settings
            libraryRoute("GET", "/notifications/settings") { _ in
                .json(#"{"ntfy":"https://ntfy.sh/delune-aidan","discord":null,"muted":["new-release"],"devices":[],"push_key":null}"#)
            },
            libraryRoute("PUT", "/notifications/settings") { request in
                .json(String(data: request.body ?? Data(), encoding: .utf8) ?? "{}")
            },
            libraryRoute("POST", "/notifications/test") { _ in
                .json(#"[{"channel":"ntfy","ok":true,"message":"Sent"}]"#)
            },

            // Admin settings
            libraryRoute("GET", "/diagnostics") { _ in .json(diagnosticsJSON) },
            libraryRoute("GET", "/automation") { _ in
                .ok(AutomationSettings(qualityUpgrades: true, upgradeTo: .lossless, autoDownload: true, preferredQuality: .highest))
            },
            libraryRoute("GET", "/import-options") { _ in .ok(ImportOptions(lyrics: .sidecar, embedCover: true)) },
            libraryRoute("GET", "/library/options") { _ in .ok(LibraryOptions(autoFix: false)) },
            libraryRoute("PUT", "/library/options") { request in
                .json(String(data: request.body ?? Data(), encoding: .utf8) ?? "{}")
            },
            libraryRoute("GET", "/sharing") { _ in .json(sharingJSON) },
            libraryRoute("PUT", "/sharing") { _ in .json(sharingJSON) },
            libraryRoute("PUT", "/sharing/port") { _ in .json(sharingJSON) },
            libraryRoute("GET", "/sources") { _ in
                .json(#"""
                [{"provider":"soulseek","name":"Soulseek","role":"peer-to-peer","enabled":true,"order":1},
                 {"provider":"bandcamp","name":"Bandcamp","role":"streaming","enabled":false,"order":2},
                 {"provider":"qobuz","name":"Qobuz","role":"streaming","enabled":false,"order":3},
                 {"provider":"deezer","name":"Deezer","role":"metadata-only","enabled":false,"order":null}]
                """#)
            },
            libraryRoute("GET", "/setup") { _ in
                .json(#"""
                {"needed":false,"library_dir":"/srv/music","soulseek_username":"moonlit","soulseek_port":2234,
                 "navidrome_url":"http://navidrome:4533","navidrome_username":"aidan",
                 "locked":{"library":false,"soulseek":false,"navidrome":false},
                 "config_path":"/etc/delune/config.toml","can_restart":true}
                """#)
            },
            // A save in the demo changes the port alone: applied live, no restart.
            libraryRoute("PUT", "/setup") { _ in .json(#"{"library":null,"soulseek":null,"navidrome":null}"#) },
            libraryRoute("GET", "/soulseek") { _ in
                .json(#"""
                {"state":"online","username":"moonlit","message":null,"public_ip":"203.0.113.24","listen_port":2234,
                 "reachable":true,"port_mapping":{"state":"mapped","external_ip":"203.0.113.24","message":null}}
                """#)
            },
        ]
    }

    // MARK: Downloads

    /// Older finished jobs, so History has a past.
    static let extraHistory: [DownloadJob] = [
        historyJob("job-in-rainbows", DemoCatalogue.inRainbows, user: "nightowl_88", daysAgo: 4, status: .imported,
                   importedTo: "/music/Radiohead/In Rainbows (2007)"),
        historyJob("job-sable", DemoCatalogue.sable, user: "k.jensen", daysAgo: 6, status: .cancelled),
        historyJob("job-boc", DemoCatalogue.musicHasTheRight, user: "crate.digger", daysAgo: 9, status: .imported,
                   importedTo: "/music/Boards of Canada/Music Has the Right to Children (1998)", requestedBy: "maya"),
    ]

    private static func historyJob(
        _ id: String, _ album: DemoAlbum, user: String, daysAgo: Int64, status: JobStatus, importedTo: String? = nil,
        requestedBy: String? = nil
    ) -> DownloadJob {
        let at = ago(minutes: daysAgo * 24 * 60)
        let folder = "@@music\\\(album.artist)\\\(album.folderTitle) [FLAC]"
        let files = album.tracks.enumerated().map { i, track in
            let name = "\(String(format: "%02d", i + 1)) - \(track).flac"
            return JobFile(path: "\(folder)\\\(name)", name: name, size: 30_000_000,
                           status: status == .imported ? .done : .cancelled, bytes: status == .imported ? 30_000_000 : 9_000_000)
        }
        return DownloadJob(
            id: id, username: user, folder: folder, title: "\(album.folderTitle) [FLAC]", parent: album.artist,
            createdAt: at, status: status, files: files, bytes: files.reduce(0) { $0 + $1.bytes },
            totalBytes: files.reduce(0) { $0 + $1.size }, review: status == .imported ? .ready : .waiting,
            requestedBy: requestedBy, importedTo: importedTo, importedAt: importedTo == nil ? nil : at + 3600,
            priority: nil, waitingForSlot: nil, error: nil)
    }

    /// Be the Cowboy has a track that won't play, so its review shows faults to accept.
    private static func reviewWithFaults(_ job: DownloadJob) -> Response {
        var report = review(for: job)
        guard job.id == "job-cowboy" else { return .ok(report) }
        report.blockedReason = "Track 9 is cut short"
        report.warnings = ["Two Slow Dancers has no cover art"]
        report.tracks = report.tracks.enumerated().map { i, track in
            var track = track
            if i == 8 { track.problem = "Stops after 1:12 of 3:13" }
            if i == 6 { track.problem = nil; track.suspectTranscode = false; track.cutoffHz = 22_050 }
            if i == 2 { track.replaces = "MP3 320" }
            return track
        }
        guard let data = try? APIClient.encoder.encode(report),
              var object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return .ok(report) }
        object["faults"] = ["Track 9 is cut short"]
        guard let out = try? JSONSerialization.data(withJSONObject: object) else { return .ok(report) }
        return Response(status: 200, data: out)
    }

    // MARK: Requests

    static let libraryRequests: [MusicRequest] = requests + [
        MusicRequest(
            id: "req-jubilee", requestedBy: "sam", requestedAt: ago(minutes: 80), title: "Jubilee", artist: "Japanese Breakfast",
            query: "Japanese Breakfast Jubilee", status: .pending,
            cover: DemoCovers.address(artist: "Japanese Breakfast", album: "Jubilee")),
        MusicRequest(
            id: "req-untrue", requestedBy: "maya", requestedAt: ago(minutes: 60 * 50), title: "Untrue", artist: "Burial",
            query: "Burial Untrue", qualityLabel: "FLAC", status: .available, decidedBy: "aidan",
            decidedAt: ago(minutes: 60 * 49), cover: DemoCovers.address(artist: "Burial", album: "Untrue")),
    ]

    // MARK: Hunts

    static let libraryHunts: [Hunt] = {
        let boc = DemoCatalogue.musicHasTheRight
        let watching = Hunt(
            id: "hunt-boc", artist: boc.artist, album: boc.title, year: boc.year, cover: boc.cover,
            tracks: [], requestedBy: "maya", createdAt: ago(minutes: 60 * 30), status: .watching, minQuality: .lossless,
            attempts: [
                HuntAttempt(username: "k.jensen", folder: "@@music\\BoC\\MHTRTC", qualityLabel: "MP3 256", jobId: "job-y",
                            outcome: .failed, reason: "Only MP3, and you asked for lossless", picked: false,
                            startedAt: ago(minutes: 60 * 29)),
                HuntAttempt(username: "sundaypaper", folder: "@@music\\Boards of Canada\\1998 - MHTRTC", qualityLabel: "FLAC",
                            jobId: "job-z", outcome: .stalled, reason: "Stuck in sundaypaper's queue for an hour",
                            picked: false, startedAt: ago(minutes: 60 * 27)),
            ],
            options: [], message: "Only MP3 so far", lastSearched: ago(minutes: 60 * 2))
        let rounds = DemoCatalogue.rounds
        let free = Hunt(
            id: "hunt-free", artist: rounds.artist, album: rounds.title, year: rounds.year, cover: rounds.cover,
            tracks: [], requestedBy: "maya", createdAt: ago(minutes: 60 * 40), status: .watching, minQuality: .lossless,
            attempts: [], options: [], message: "Nobody is sharing it yet",
            lastSearched: ago(minutes: 60), noFlac: false,
            freeOffer: FreeOffer(source: "internet-archive", url: "https://archive.org/details/demo-rounds", foundAt: ago(minutes: 2)))
        return [free] + hunts + [watching]
    }()

    /// The playlist's "not found" album: the downloader missed it, and said why.
    static var missedHunt: Hunt {
        let sable = DemoCatalogue.sable
        var hunt = Hunt(
            id: "hunt-sable", artist: sable.artist, album: sable.title, year: sable.year, cover: sable.cover,
            tracks: [], requestedBy: "aidan", createdAt: ago(minutes: 60 * 6), status: .watching, minQuality: .lossless,
            attempts: [HuntAttempt(username: "yt-dlp", folder: "", qualityLabel: nil, jobId: "job-sable", outcome: .failed,
                                   reason: "yt-dlp stopped (exit 1). Last line: ERROR: No video formats found",
                                   picked: false, startedAt: ago(minutes: 60 * 2), external: "yt-dlp")],
            options: [], message: "yt-dlp: ERROR: No video formats found", lastSearched: ago(minutes: 60))
        hunt.fallbackTried = true
        return hunt
    }

    /// A Search again the server turned down: the sheet says why in one red line, with one way out.
    static var refusedHunt: Hunt {
        let jubilee = DemoCatalogue.jubilee
        var hunt = Hunt(
            id: "hunt-refused", artist: jubilee.artist, album: jubilee.title, year: jubilee.year, cover: jubilee.cover,
            tracks: [], requestedBy: "aidan", createdAt: ago(minutes: 60 * 4), status: .watching, minQuality: .lossless,
            attempts: [], options: [], message: "Nobody is sharing it yet", lastSearched: ago(minutes: 30))
        hunt.reason = "Soulseek isn't connected."
        return hunt
    }

    /// Copies tried for all sorts of reasons, then the downloader, which found nothing: the hunt
    /// sheet folds them into one line per reason.
    static var triedHunt: Hunt {
        let untrue = DemoCatalogue.untrue
        let folder = "@@music\\Burial\\Untrue"
        let offline = { (user: String) in
            "Gave up after 5 tries: couldn't connect to \(user); they may be offline or behind a firewall"
        }
        var hunt = Hunt(
            id: "hunt-untrue", artist: untrue.artist, album: untrue.title, year: untrue.year, cover: untrue.cover,
            tracks: [], requestedBy: "aidan", createdAt: ago(minutes: 60 * 9), status: .watching, minQuality: .lossless,
            attempts: [
                HuntAttempt(username: "anna", folder: folder, qualityLabel: "FLAC", jobId: "job-t1", outcome: .failed,
                            reason: offline("anna"), picked: false, startedAt: ago(minutes: 60 * 8)),
                HuntAttempt(username: "bob", folder: folder, qualityLabel: "FLAC", jobId: "job-t2", outcome: .failed,
                            reason: offline("bob"), picked: false, startedAt: ago(minutes: 60 * 7)),
                HuntAttempt(username: "carl", folder: folder, qualityLabel: "FLAC", jobId: "job-t3", outcome: .failed,
                            reason: offline("carl"), picked: false, startedAt: ago(minutes: 60 * 6)),
                HuntAttempt(username: "dave", folder: folder, qualityLabel: "FLAC 24/44", jobId: "job-t4", outcome: .failed,
                            reason: "dave declined: File not shared.", picked: false, startedAt: ago(minutes: 60 * 5)),
                HuntAttempt(username: "SpotiFLAC", folder: "", qualityLabel: nil, jobId: "job-t5", outcome: .failed,
                            reason: "SpotiFLAC stopped (exit 1). Last line: No results", picked: false,
                            startedAt: ago(minutes: 60 * 4), external: "SpotiFLAC"),
            ],
            options: [], message: "SpotiFLAC: No results", lastSearched: ago(minutes: 60))
        hunt.fallbackTried = true
        return hunt
    }

    // MARK: Account

    static let devices: [SessionDevice] = [
        SessionDevice(id: "dev-1", device: "delune on iPhone", createdAt: ago(minutes: 60 * 24 * 30), lastSeen: now, current: true),
        SessionDevice(id: "dev-2", device: "Firefox on Linux", createdAt: ago(minutes: 60 * 24 * 90),
                      lastSeen: ago(minutes: 60 * 3), current: false),
        SessionDevice(id: "dev-3", device: "Safari on Mac", createdAt: ago(minutes: 60 * 24 * 12),
                      lastSeen: ago(minutes: 60 * 24 * 5), current: false),
    ]

    // MARK: Admin

    static let diagnosticsJSON = #"""
    {"checked_at":\#(now - 120),"version":"0.1.1","checks":[
     {"id":"slsk-port","area":"soulseek","title":"Listening port","state":"warning","summary":"Nobody has connected to port 2234 yet.","fix":"Forward port 2234 on your router, or turn on automatic port forwarding.","link":"/settings/sharing"},
     {"id":"slsk-login","area":"soulseek","title":"Soulseek account","state":"ok","summary":"Signed in as moonlit.","fix":null,"link":null},
     {"id":"share-index","area":"sharing","title":"Shared library","state":"ok","summary":"15,902 files in 1,284 folders.","fix":null,"link":null},
     {"id":"library-dir","area":"library","title":"Music folder","state":"ok","summary":"/srv/music has 712 GB free.","fix":null,"link":null},
     {"id":"navidrome","area":"services","title":"Navidrome","state":"ok","summary":"Reachable, version 0.53.","fix":null,"link":null},
     {"id":"deezer","area":"services","title":"Deezer","state":"info","summary":"Used for covers and tracklists.","fix":null,"link":null}]}
    """#

    static let sharingJSON = #"""
    {"settings":{"enabled":true,"share_name":"moonlit","slots":4,"queue_per_user":200,"speed_limit_kib":1024,
      "download_limit_kib":null,"refuse_leechers":false,"downloads_at_once":3,"upnp":true,"distributed_children":2,
      "banned":[],"schedule":null,"description":"Sharing with delune","away":false,"auto_reconnect":true},
     "scheduled":false,"listen_port":2234,"port_locked":false,"library_dir":"/srv/music","scanning":false,"files":15902,"folders":1284,
     "last_scan":\#(now - 60 * 60 * 5),"error":null}
    """#
}

// MARK: - Library demo screens

extension DemoScreen {
    /// Where the app starts for this screen: sign-in and pairing are shown before the tabs.
    var startPhase: AppModel.Phase? {
        switch self {
        case .signIn, .signInExpired: .signIn(URL(string: "https://music.example.com")!)
        case .pairing: .pairing
        default: nil
        }
    }
}

#if canImport(SwiftUI)
extension Router {
    /// The library area's `-demo-screen` cases (see `openDemoScreen(_:)`).
    func openLibraryDemoScreen(_ screen: DemoScreen) {
        switch screen {
        case .downloadsEmpty: go(.tab(.downloads))
        case .reviewEmpty: go(.review)
        case .requests:
            go(.tab(.downloads))
            DownloadsNavigation.shared.show(.requests)
        case .reviewDetail, .reviewDeleted:
            openReview("job-punisher")
            guard screen == .reviewDeleted else { return }
            // Delete it from its detail screen as if by hand: back to the list, then the row goes.
            Task {
                await DemoMode.wait { AppModel.shared.downloads.job(id: "job-punisher") != nil }
                try? await DemoMode.pause(.seconds(1.5))
                guard let job = AppModel.shared.downloads.job(id: "job-punisher") else { return }
                ReviewNavigation.discardFromDetail(job)
            }
        case .huntFree, .huntListener:
            go(.tab(.downloads))
            Task {
                let id = screen == .huntFree ? DemoMode.huntSheet ?? "hunt-free" : "hunt-desire"
                await DemoMode.wait { AppModel.shared.hunts.hunt(id: id) != nil }
                try? await DemoMode.pause(.seconds(1))
                DownloadsNavigation.shared.openHunt = AppModel.shared.hunts.hunt(id: id)
            }
        case .downloadsListener:
            go(.tab(.downloads))
        case .addMusic:
            go(.tab(.downloads))
            AddMusicModel.shared.show(.init(name: "In Rainbows", progress: 0.42))
        case .addMusicFailed:
            go(.tab(.downloads))
            AddMusicModel.shared.show(.init(name: "In Rainbows", progress: 0.42, failure: UploadJob.keepsDropping))
        case .addMusicCopyFailed:
            go(.tab(.downloads))
            AddMusicModel.shared.show(.init(name: "Voice memos", failure: "Only lossless music can be added.", notStaged: true))
        case .downloadSheet, .downloadRunning, .downloadFailed:
            go(.tab(.downloads))
            let id = switch screen {
            case .downloadRunning: "job-ok-computer"
            case .downloadFailed: "job-dragon"
            default: "job-cowboy"
            }
            Task {
                await DemoMode.wait { AppModel.shared.downloads.job(id: id) != nil }
                try? await DemoMode.pause(.seconds(1))
                if let job = AppModel.shared.downloads.job(id: id) { DownloadsNavigation.shared.openJob(job) }
            }
        default: break
        }
    }
}
#endif
