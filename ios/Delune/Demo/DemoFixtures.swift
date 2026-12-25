import Foundation

/// What the demo server answers. One route per endpoint in `DeluneAPI`.
///
/// To add an endpoint: add its typed method to `DeluneAPI` (or an extension of it), then a route
/// here, e.g. `route("GET", "/soulseek/rooms/:name") { request in .ok(rooms[request.segments[3]]) }`.
/// `:name` matches any one path segment. Answer with `.ok(value)` (any Encodable, sent as snake_case
/// JSON like the real server), `.json("...")`, `.empty` or `.failure(404, "no-such-thing")`.
enum DemoFixtures {
    // MARK: Routing

    struct Response: Sendable {
        var status: Int
        var data: Data

        static func ok(_ value: some Encodable) -> Response {
            Response(status: 200, data: (try? APIClient.encoder.encode(value)) ?? Data("null".utf8))
        }

        static func json(_ text: String) -> Response { Response(status: 200, data: Data(text.utf8)) }
        static let empty = Response(status: 204, data: Data())

        static func failure(_ status: Int, _ code: String, _ message: String = "Not in the demo.") -> Response {
            Response(status: status, data: (try? APIClient.encoder.encode(ServerError(code: code, message: message))) ?? Data())
        }
    }

    struct Route: Sendable {
        var method: String
        var pattern: [String]
        var answer: @Sendable (DemoRequest) -> Response

        func matches(_ request: DemoRequest) -> Bool {
            let segments = request.segments
            guard method == request.method, segments.count == pattern.count else { return false }
            return zip(pattern, segments).allSatisfy { $0.hasPrefix(":") || $0 == $1 }
        }
    }

    private static func route(_ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static func respond(to request: DemoRequest) throws -> (status: Int, data: Data) {
        let response: Response
        if request.method == "DELETE", let id = request.segments.last,
           ["downloads", "wishlist", "requests", "hunts"].contains(request.segments.dropLast().last ?? "")
            || request.path.hasPrefix("/soulseek/chat/users/") {
            // Deletes from lists stick for the rest of the run, as they would on a server.
            DemoDeleted.shared.insert(id)
        }
        if let route = routes.first(where: { $0.matches(request) }) {
            response = route.answer(request)
        } else if request.method == "GET" {
            response = .failure(404, "not-in-demo", "The demo has no \(request.path).")
        } else {
            // Changes succeed quietly; the fixtures stay as they are.
            response = .empty
        }
        guard (200..<300).contains(response.status) else {
            throw APIClient.failure(status: response.status, data: response.data)
        }
        return (response.status, response.data)
    }

    static let routes: [Route] = round3Routes + parityRoutes + peopleRoutes + playlistRoutes + searchRoutes + libraryRoutes + soulseekRoutes + exploreRoutes + healthRoutes + watchRoutes + diaryRoutes + servicesRoutes + [
        // Session
        route("GET", "/health") { _ in .ok(Health(name: "delune", version: "0.1.0", status: "ok")) },
        // As a server that keeps problem reports answers when there's no such one.
        route("GET", "/reports/:id") { _ in .failure(404, "no-such-report") },
        route("GET", "/session") { _ in .ok(me) },
        route("POST", "/session") { _ in .ok(me) },
        route("POST", "/session/pair") { _ in .ok(me) },
        route("PUT", "/session/avatar") { _ in .ok(["avatar": now]) },
        route("GET", "/setup") { _ in
            .ok(SetupStatus(needed: false, libraryDir: "/music", soulseekUsername: "moonlit", navidromeUrl: "http://navidrome:4533"))
        },

        // Search and catalogue
        route("GET", "/classify") { request in
            let q = request.value("q") ?? ""
            return q.isEmpty ? .json(#"{"kind":"empty"}"#) : .ok(["kind": "text", "query": q])
        },
        route("GET", "/music/search") { request in .ok(musicSearch(request.value("q") ?? "")) },
        route("GET", "/music/album") { request in
            .ok(albumInfo(DemoCatalogue.best(for: "\(request.value("artist") ?? "") \(request.value("album") ?? "")")))
        },
        route("GET", "/artwork") { request in
            let album = DemoCatalogue.best(for: "\(request.value("artist") ?? "") \(request.value("album") ?? "")")
            return .ok(Artwork(artist: album.artist, album: album.title, thumb: album.cover, cover: album.cover))
        },
        route("GET", "/radar") { _ in .ok(radar) },
        route("GET", "/library/recent") { _ in .ok(recentlyAdded) },
        route("GET", "/stats") { _ in .ok(stats) },

        // Downloads, review, requests
        route("GET", "/downloads") { _ in .ok(downloads) },
        route("GET", "/downloads/speeds") { _ in .ok(["job-ok-computer": 2_400_000.0, "job-rounds": 860_000.0]) },
        route("POST", "/downloads") { _ in .ok(downloads[0]) },
        route("POST", "/downloads/:id/another-source") { request in .ok(job(request.segments[1])) },
        route("GET", "/downloads/:id/review") { request in .ok(review(for: job(request.segments[1]))) },
        route("POST", "/downloads/:id/import") { _ in .ok(ImportResult(imported: 11, folder: "/music/Phoebe Bridgers/Punisher (2020)", scanStarted: true)) },
        route("GET", "/requests") { _ in .ok(requests) },

        // Hunts and playlists
        route("GET", "/hunts") { _ in .ok(hunts) },
        route("POST", "/hunts") { _ in .ok(hunts[1]) },
        route("POST", "/hunts/batch") { _ in .ok(HuntBatch(started: 3, already: 0)) },
        route("POST", "/hunts/:id/pick") { _ in .ok(hunts[1]) },
        route("POST", "/hunts/:id/retry") { _ in .ok(hunts[0]) },
        route("GET", "/playlists/albums") { _ in .ok(playlist) },

        // Wishlist
        route("GET", "/wishlist") { _ in .ok(wishlist.filter { !DemoDeleted.shared.contains($0.id) }) },
        route("POST", "/wishlist") { _ in .ok(wishlist[0]) },
        route("POST", "/wishlist/batch") { _ in .ok(Added(added: 2)) },
        route("PATCH", "/wishlist/:id") { request in .ok(wishlist.first { $0.id == request.segments[1] } ?? wishlist[0]) },

        // Notifications
        route("GET", "/notifications") { _ in
            .ok(DemoMode.screen == .inboxEmpty ? Inbox(unread: 0, items: []) : inbox)
        },
        route("POST", "/notifications/read") { request in
            let ids = (try? JSONSerialization.jsonObject(with: request.body ?? Data()) as? [String: Any])?["ids"] as? [String]
            var read = inbox
            read.items = read.items.map { var item = $0; if ids?.contains(item.id) ?? true { item.read = true }; return item }
            read.unread = read.items.filter { !$0.read }.count
            return .ok(read)
        },
        route("DELETE", "/notifications/:id") { request in
            var left = inbox
            left.items.removeAll { $0.id == request.segments[1] }
            left.unread = left.items.filter { !$0.read }.count
            return .ok(left)
        },
        route("GET", "/notifications/digest") { _ in .ok(["weekly": false]) },
        route("GET", "/notifications/apns") { _ in .ok(APNsStatus(available: false, topic: nil)) },

        // Soulseek
        route("GET", "/soulseek") { _ in .ok(soulseek) },
        route("GET", "/soulseek/stats") { _ in .ok(soulseekStats) },
        route("GET", "/soulseek/favourites") { _ in .ok(favourites) },
        route("GET", "/soulseek/chat") { _ in .ok(chat) },
        route("GET", "/soulseek/users/:name") { request in .ok(user(request.segments[2])) },
        route("GET", "/soulseek/uploads") { _ in .ok(uploads) },
    ]

    // MARK: Clock

    /// Fixtures are relative to launch, so "2 min ago" stays true in every screenshot.
    static let now = Int64(Date().timeIntervalSince1970)
    static func ago(minutes: Int64) -> Int64 { now - minutes * 60 }

    // MARK: Session

    /// The signed-in demo person (see `viewer`).
    static var me: Me { viewer }

    // MARK: Search

    static func musicSearch(_ q: String) -> MusicSearch {
        let albums = DemoCatalogue.related(to: q)
        let artists = Array(Set(albums.map(\.artist))).sorted()
        return MusicSearch(
            artists: artists.map { ArtistHit(name: $0, picture: DemoCovers.address(artist: $0, album: "artist"), listeners: 1_204_331) },
            albums: albums.map {
                AlbumHit(title: $0.title, artist: $0.artist, year: $0.year, cover: $0.cover, trackCount: $0.tracks.count)
            })
    }

    static func albumInfo(_ album: DemoAlbum) -> AlbumInfo {
        AlbumInfo(
            title: album.title, artist: album.artist, year: album.year, cover: album.cover,
            tracks: zip(album.tracks, album.seconds).enumerated().map {
                AlbumTrack(position: $0.offset + 1, title: $0.element.0, artist: nil, durationSecs: Double($0.element.1),
                           deezerId: Int64(3_135_550 + $0.offset))
            },
            inLibrary: album.title == "Kid A" || DemoMode.screen == .albumOlder
                ? LibraryMatch(state: "in-library", qualityLabel: "FLAC 16/44.1",
                               navidromeLink: "https://music.example.com/app/#/album/kid-a/show")
                : LibraryMatch(state: "not-in-library", qualityLabel: nil))
    }

    /// The people sharing copies, with how each shares: (user, codec, bits, kHz, kbps, free slot, speed, queue).
    private static let sharers: [(String, Codec, Int?, Int?, Int?, Bool, Double, Int)] = [
        ("vinylghost", .flac, 24, 96_000, nil, true, 4_800_000, 0),
        ("nightowl_88", .flac, 16, 44_100, nil, true, 2_900_000, 0),
        ("crate.digger", .flac, 24, 48_000, nil, false, 1_200_000, 4),
        ("mariana", .flac, 16, 44_100, nil, true, 950_000, 0),
        ("lowtide", .mp3, nil, nil, 320, true, 3_100_000, 0),
        ("sundaypaper", .flac, 16, 44_100, nil, false, 610_000, 12),
        ("k.jensen", .mp3, nil, nil, 256, true, 400_000, 0),
        ("hiss&pop", .alac, 16, 44_100, nil, true, 1_700_000, 1),
        ("polarbear", .opus, nil, nil, 160, true, 220_000, 0),
    ]

    static func candidate(_ album: DemoAlbum, sharer index: Int, missing: Int = 0) -> Candidate {
        let (user, codec, bits, rate, kbps, free, speed, queue) = sharers[index % sharers.count]
        let quality = Quality(codec: codec, bitDepth: bits, sampleRate: rate, bitrateKbps: kbps, vbr: false)
        let label: String = {
            switch codec {
            case .flac, .alac:
                let name = codec.rawValue.uppercased()
                guard let bits, let rate else { return name }
                return bits > 16 || rate > 48_000 ? "\(name) \(bits)/\(rate / 1000)" : name
            default: return "\(codec.rawValue.uppercased()) \(kbps ?? 0)"
            }
        }()
        let ext = codec == .alac ? "m4a" : codec.rawValue
        let tag = codec.isLossless ? (bits ?? 16 > 16 ? "[FLAC 24-\((rate ?? 96_000) / 1000)]" : "[FLAC]") : "[\(label)]"
        let folderTitle = "\(album.folderTitle) \(tag)"
        let folder = "@@music\\\(album.artist)\\\(folderTitle)"
        let bytesPerSecond: Int64 = codec.isLossless ? ((bits ?? 16) > 16 ? 400_000 : 110_000) : Int64((kbps ?? 256) * 125)
        let tracks = album.tracks.count - missing
        var files: [CandidateFile] = zip(album.tracks, album.seconds).prefix(tracks).enumerated().map { i, track in
            CandidateFile(
                path: "\(folder)\\\(String(format: "%02d", i + 1)) - \(track.0).\(ext)",
                name: "\(String(format: "%02d", i + 1)) - \(track.0).\(ext)",
                size: bytesPerSecond * Int64(track.1), audio: true, quality: quality, qualityLabel: label,
                durationSecs: Double(track.1))
        }
        files.append(CandidateFile(path: "\(folder)\\cover.jpg", name: "cover.jpg", size: 1_840_211, audio: false))
        let seconds = album.seconds.prefix(tracks).reduce(0, +)
        return Candidate(
            id: "\(user)\u{1F}\(folder)", username: user, folder: folder, title: folderTitle, parent: album.artist,
            files: files, audioFiles: tracks, totalBytes: files.reduce(0) { $0 + $1.size },
            durationSecs: Double(seconds), quality: quality, qualityLabel: label,
            qualityRank: QualityTier(quality).rawValue * 100 + (bits ?? 0), mixedQuality: false, hasCover: true,
            freeSlot: free, avgSpeed: speed, queueLength: queue,
            peer: index == 1 ? PeerHistory(filesDone: 48, filesFailed: 0, bytes: 1_400_000_000, averageSpeed: 2_100_000, lastSeen: ago(minutes: 60 * 26)) : nil)
    }

    /// The `/search` stream: started, results in three batches, then finished.
    static func searchEvents(for q: String, exact: Bool = false) -> [(delay: Duration, data: String)] {
        if let custom = parityStream(for: q) ?? searchStream(for: q, exact: exact) { return custom }
        let albums = DemoCatalogue.related(to: q)
        var found: [Candidate] = []
        for (a, album) in albums.prefix(3).enumerated() {
            let count = a == 0 ? sharers.count : 2
            for s in 0..<count {
                found.append(candidate(album, sharer: s + a * 3, missing: s == 6 ? 2 : 0))
            }
        }
        func batch(_ slice: ArraySlice<Candidate>) -> String {
            let items = (try? APIClient.encoder.encode(Array(slice))).flatMap { String(data: $0, encoding: .utf8) } ?? "[]"
            return #"{"type":"candidates","items":\#(items)}"#
        }
        let query = (try? APIClient.encoder.encode(q)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
        return [
            (.milliseconds(150), #"{"type":"started","query":\#(query),"timeout_secs":20}"#),
            (.milliseconds(500), batch(found.prefix(4))),
            (.milliseconds(700), batch(found.dropFirst(4).prefix(5))),
            (.milliseconds(900), batch(found.dropFirst(9))),
            (.milliseconds(400), #"{"type":"finished","peers":\#(found.count + 31),"candidates":\#(found.count)}"#),
        ]
    }

    // MARK: Downloads

    private static func jobFiles(_ album: DemoAlbum, done: Int, partial: Double, status: FileStatus, size: Int64 = 31_000_000) -> [JobFile] {
        album.tracks.enumerated().map { i, track in
            let path = "@@music\\\(album.artist)\\\(album.folderTitle) [FLAC]\\\(String(format: "%02d", i + 1)) - \(track).flac"
            let fileStatus: FileStatus = i < done ? .done : (i == done ? status : .queued)
            let bytes: Int64 = i < done ? size : (i == done ? Int64(Double(size) * partial) : 0)
            return JobFile(path: path, name: (path as NSString).lastPathComponent, size: size, status: fileStatus, bytes: bytes)
        }
    }

    private static func job(
        id: String, _ album: DemoAlbum, user: String, minutesAgo: Int64, status: JobStatus, done: Int, partial: Double = 0,
        fileStatus: FileStatus = .transferring, review: ReviewState = .waiting, requestedBy: String? = nil,
        waitingForSlot: Int? = nil, error: String? = nil, importedTo: String? = nil
    ) -> DownloadJob {
        let files = jobFiles(album, done: done, partial: partial, status: fileStatus)
        let total = files.reduce(0) { $0 + $1.size }
        let bytes = files.reduce(0) { $0 + $1.bytes }
        return DownloadJob(
            id: id, username: user, folder: "@@music\\\(album.artist)\\\(album.folderTitle) [FLAC]",
            title: "\(album.folderTitle) [FLAC]", parent: album.artist, createdAt: ago(minutes: minutesAgo), status: status,
            files: files, bytes: bytes, totalBytes: total, review: review, requestedBy: requestedBy,
            importedTo: importedTo, importedAt: importedTo == nil ? nil : ago(minutes: minutesAgo - 20),
            priority: nil, waitingForSlot: waitingForSlot, error: error)
    }

    static let downloads: [DownloadJob] = [
        job(id: "job-ok-computer", DemoCatalogue.okComputer, user: "vinylghost", minutesAgo: 4, status: .downloading,
            done: 5, partial: 0.4),
        job(id: "job-rounds", DemoCatalogue.rounds, user: "nightowl_88", minutesAgo: 9, status: .downloading, done: 8,
            partial: 0.7, requestedBy: "sam"),
        job(id: "job-jubilee", DemoCatalogue.jubilee, user: "sundaypaper", minutesAgo: 12, status: .queued, done: 0,
            fileStatus: .queued, waitingForSlot: 3),
        job(id: "job-punisher", DemoCatalogue.punisher, user: "mariana", minutesAgo: 55, status: .ready, done: 11,
            review: .ready),
        job(id: "job-cowboy", DemoCatalogue.beTheCowboy, user: "crate.digger", minutesAgo: 80, status: .ready, done: 14,
            review: .ready, requestedBy: "maya"),
        job(id: "job-dragon", DemoCatalogue.dragon, user: "polarbear", minutesAgo: 140, status: .failed, done: 3,
            fileStatus: .failed, error: "polarbear went offline"),
        job(id: "job-untrue", DemoCatalogue.untrue, user: "lowtide", minutesAgo: 60 * 26, status: .imported, done: 13,
            review: .ready, importedTo: "/music/Burial/Untrue (2007)"),
        job(id: "job-kid-a", DemoCatalogue.kidA, user: "vinylghost", minutesAgo: 60 * 50, status: .imported, done: 10,
            review: .ready, importedTo: "/music/Radiohead/Kid A (2000)"),
    ]

    static func job(_ id: String) -> DownloadJob { downloads.first { $0.id == id } ?? downloads[0] }

    static func review(for job: DownloadJob) -> ReviewReport {
        let album = DemoCatalogue.best(for: "\(job.parent ?? "") \(job.title)")
        let quality = Quality(codec: .flac, bitDepth: 16, sampleRate: 44_100, bitrateKbps: nil, vbr: false)
        let tracks = zip(album.tracks, album.seconds).enumerated().map { i, track in
            ReviewTrack(
                file: job.files[min(i, job.files.count - 1)].path,
                destination: "\(album.artist)/\(album.title) (\(album.year))/\(String(format: "%02d", i + 1)) \(track.0).flac",
                title: track.0, artist: album.artist, track: i + 1, disc: 1, quality: quality, qualityLabel: "FLAC 16/44.1",
                durationSecs: Double(track.1), cutoffHz: i == 6 ? 16_000 : 22_050, suspectTranscode: i == 6,
                problem: i == 6 ? "Sounds like an MP3 turned into FLAC" : nil, replaces: nil, skipped: false)
        }
        return ReviewReport(
            albumArtist: album.artist, album: album.title, year: album.year, tracks: tracks,
            cover: "\(album.artist)/\(album.title) (\(album.year))/cover.jpg",
            warnings: [], conflicts: [], libraryDir: "/music", blockedReason: nil)
    }

    // MARK: Requests

    static let requests: [MusicRequest] = [
        MusicRequest(
            id: "req-cowboy", requestedBy: "maya", requestedAt: ago(minutes: 35), title: "Be the Cowboy", artist: "Mitski",
            query: "Mitski Be the Cowboy", qualityLabel: "FLAC 24/96", note: "for the road trip!", status: .pending,
            cover: DemoCovers.address(artist: "Mitski", album: "Be the Cowboy")),
        MusicRequest(
            id: "req-rounds", requestedBy: "sam", requestedAt: ago(minutes: 60 * 5), title: "Rounds", artist: "Four Tet",
            query: "Four Tet Rounds", status: .downloading, decidedBy: "aidan", decidedAt: ago(minutes: 60 * 4),
            downloadId: "job-rounds", cover: DemoCovers.address(artist: "Four Tet", album: "Rounds")),
        MusicRequest(
            id: "req-sable", requestedBy: "sam", requestedAt: ago(minutes: 60 * 30), title: "SABLE, fABLE", artist: "Bon Iver",
            query: "Bon Iver SABLE fABLE", status: .declined, decidedBy: "aidan", decidedAt: ago(minutes: 60 * 29),
            reason: "Already in the library", cover: DemoCovers.address(artist: "Bon Iver", album: "SABLE, fABLE")),
    ]

    // MARK: Hunts

    static let hunts: [Hunt] = {
        let desire = DemoCatalogue.desire
        let options = [0, 3].map { s in
            HuntOption(
                candidate: candidate(desire, sharer: s, missing: s == 0 ? 1 : 2), matched: desire.tracks.count - (s == 0 ? 1 : 2),
                expected: desire.tracks.count, problems: [s == 0 ? "Missing Billions" : "Missing Smoke and Billions"])
        }
        let huntTracks = { (album: DemoAlbum) in
            zip(album.tracks, album.seconds).enumerated().map { HuntTrack(disc: 1, position: $0.offset + 1, title: $0.element.0, durationSecs: $0.element.1) }
        }
        return [
            Hunt(
                id: "hunt-desire", artist: desire.artist, album: desire.title, year: desire.year, cover: desire.cover,
                tracks: huntTracks(desire), requestedBy: "aidan", createdAt: ago(minutes: 60 * 3), status: .needsPick,
                minQuality: .lossless,
                attempts: [HuntAttempt(username: "lowtide", folder: "@@music\\Caroline Polachek\\Desire", qualityLabel: "FLAC",
                                       jobId: "job-x", outcome: .faulty, reason: "Two tracks wouldn't play", picked: false,
                                       startedAt: ago(minutes: 60 * 2))],
                options: options, lastSearched: ago(minutes: 20)),
            Hunt(
                id: "hunt-ok-computer", artist: "Radiohead", album: "OK Computer", year: 1997,
                cover: DemoCatalogue.okComputer.cover, tracks: huntTracks(DemoCatalogue.okComputer), requestedBy: "aidan",
                createdAt: ago(minutes: 6), status: .downloading, minQuality: .hiRes,
                attempts: [HuntAttempt(username: "vinylghost", folder: downloads[0].folder, qualityLabel: "FLAC 24/96",
                                       jobId: "job-ok-computer", outcome: .running, picked: false, startedAt: ago(minutes: 4))],
                options: [], downloadId: "job-ok-computer", lastSearched: ago(minutes: 5)),
        ]
    }()

    static let playlist = PlaylistAlbums(
        provider: "spotify", title: "Late night drive",
        albums: [DemoCatalogue.untrue, DemoCatalogue.rounds, DemoCatalogue.kidA, DemoCatalogue.jubilee].map {
            PlaylistAlbum(artist: $0.artist, album: $0.title, year: $0.year, cover: $0.cover, trackCount: $0.tracks.count,
                          songs: Array($0.tracks.prefix(2)), inLibrary: $0.title == "Kid A")
        },
        unmatched: [ResolvedTrack(title: "Midnight City (Demo)", artist: "M83")], songs: 9)

    // MARK: Wishlist

    static let wishlist: [WishlistItem] = [
        WishlistItem(id: "wish-1", query: "Big Thief Dragon New Mountain I Believe in You", addedBy: "aidan",
                     addedAt: ago(minutes: 60 * 20), autoDownload: true, minQuality: .lossless, paused: false,
                     lastSearched: ago(minutes: 18), lastMatches: 2,
                     cover: DemoCovers.address(artist: "Big Thief", album: "Dragon New Mountain I Believe in You")),
        WishlistItem(id: "wish-2", query: "Boards of Canada Music Has the Right to Children", addedBy: "maya",
                     addedAt: ago(minutes: 60 * 48), autoDownload: true, minQuality: .hiRes, paused: false,
                     lastSearched: ago(minutes: 42), lastMatches: 0,
                     cover: DemoCovers.address(artist: "Boards of Canada", album: "Music Has the Right to Children")),
        WishlistItem(id: "wish-3", query: "Japanese Breakfast Be Sweet", track: "Be Sweet", addedBy: "aidan",
                     addedAt: ago(minutes: 60 * 72), autoDownload: true, minQuality: .any, paused: true, lastMatches: 0,
                     cover: DemoCovers.address(artist: "Japanese Breakfast", album: "Jubilee")),
    ]

    // MARK: Notifications

    /// Something from each part of the week, with people, covers and the kinds that have neither.
    static let inbox = Inbox(unread: 6, items: [
        InboxItem(id: "n-free", kind: "free-flac", at: ago(minutes: 1), title: DemoCatalogue.rounds.title,
                  detail: "Free FLAC on Internet Archive", link: "/downloads", read: false,
                  artist: DemoCatalogue.rounds.artist, album: DemoCatalogue.rounds.title,
                  cover: DemoCatalogue.rounds.cover, hunt: "hunt-free"),
        InboxItem(id: "n0", kind: "review-ready", at: ago(minutes: 1),
                  title: "Music Has the Right to Children (20th Anniversary Deluxe Remaster) by Boards of Canada is ready",
                  link: "/review", read: false, artist: "Boards of Canada", album: "Music Has the Right to Children",
                  cover: DemoCatalogue.musicHasTheRight.cover),
        InboxItem(id: "n1", kind: "review-ready", at: ago(minutes: 2), title: "Punisher by Phoebe Bridgers is ready for review",
                  detail: "All 11 files arrived from vinylghost.", link: "/review", read: false,
                  artist: "Phoebe Bridgers", album: "Punisher", cover: DemoCatalogue.punisher.cover),
        InboxItem(id: "n2", kind: "request-new", at: ago(minutes: 35), title: "maya asked for Be the Cowboy by Mitski",
                  detail: "for the road trip on Saturday, the long drive up the coast and back again", link: "/downloads", read: false,
                  artist: "Mitski", album: "Be the Cowboy", actor: "maya", actorAvatar: 1),
        InboxItem(id: "n3", kind: "pick-a-copy", at: ago(minutes: 60 * 2), title: "Nobody has all of Desire, I Want to Turn Into You at one quality",
                  detail: "Pick the closest copy, or let delune keep looking.", link: "/downloads", read: false,
                  artist: "Caroline Polachek", album: "Desire, I Want to Turn Into You", cover: DemoCatalogue.desire.cover),
        InboxItem(id: "n4", kind: "new-release", at: ago(minutes: 60 * 5), title: "New album from Bon Iver: SABLE, fABLE",
                  detail: "It's on your wishlist.", link: "/radar", read: false,
                  artist: "Bon Iver", album: "SABLE, fABLE", cover: DemoCatalogue.sable.cover),
        InboxItem(id: "n9", kind: "diary-added", at: ago(minutes: 60 * 20), title: "Rate Kid A?", detail: "Radiohead",
                  link: "/diary/\(diarySuggestedAlbumID)", read: true, artist: "Radiohead", album: "Kid A",
                  cover: DemoCatalogue.kidA.cover),
        InboxItem(id: "n5", kind: "imported", at: ago(minutes: 60 * 26), title: "sam added Untrue by Burial to the library",
                  link: "/review", read: true, artist: "Burial", album: "Untrue", actor: "sam"),
        InboxItem(id: "n6", kind: "playlist-done", at: ago(minutes: 60 * 28), title: "Late night drive is done",
                  detail: "6 albums ready for review, 1 to pick a copy for.", link: "/review", read: true),
        InboxItem(id: "n7", kind: "download-failed", at: ago(minutes: 60 * 24 * 3), title: "Couldn't get Dragon New Mountain by Big Thief",
                  detail: "3 copies didn't work out.", link: "/downloads", read: true,
                  artist: "Big Thief", album: "Dragon New Mountain I Believe in You", cover: DemoCatalogue.dragon.cover),
        InboxItem(id: "n8", kind: "server-problem", at: ago(minutes: 60 * 24 * 9), title: "Soulseek stopped accepting delune's password",
                  link: "/settings/health", read: true),
    ])

    // MARK: Library

    static let radar: [RadarRelease] = [
        RadarRelease(id: 901, artist: "Bon Iver", title: "SABLE, fABLE", kind: "album", releaseDate: "2025-04-11",
                     upcoming: false, cover: DemoCatalogue.sable.cover, inLibrary: false, wished: false, downloading: false),
        RadarRelease(id: 902, artist: "Big Thief", title: "Double Infinity", kind: "album", releaseDate: "2025-09-05",
                     upcoming: false, cover: DemoCovers.address(artist: "Big Thief", album: "Double Infinity"),
                     inLibrary: false, wished: true, downloading: false),
        RadarRelease(id: 903, artist: "Four Tet", title: "Three Drums", kind: "single", releaseDate: "2026-12-19",
                     upcoming: true, cover: DemoCovers.address(artist: "Four Tet", album: "Three Drums"),
                     inLibrary: false, wished: false, downloading: false),
    ]

    static let recentlyAdded: [RecentAlbum] = [DemoCatalogue.untrue, DemoCatalogue.kidA, DemoCatalogue.inRainbows,
                                               DemoCatalogue.musicHasTheRight, DemoCatalogue.sable, DemoCatalogue.jubilee]
        .enumerated().map { i, album in
            RecentAlbum(id: "lib-\(i)", title: album.title, artist: album.artist, year: album.year, cover: album.cover,
                        addedAt: ago(minutes: Int64(60 * 26 * (i + 1))))
        }

    static let stats = LibraryStats(
        computedAt: ago(minutes: 30), albums: 1_284, songs: 15_902, artists: 611, bytes: 712_000_000_000,
        seconds: 4_406_000,
        qualities: [StatShare(label: "Hi-res", count: 2_210, bytes: 180_000_000_000, tier: "hires"),
                    StatShare(label: "Lossless", count: 11_480, bytes: 470_000_000_000, tier: "lossless"),
                    StatShare(label: "Lossy", count: 2_212, bytes: 62_000_000_000, tier: "lossy")],
        topArtists: [StatShare(label: "Radiohead", count: 14, bytes: 0), StatShare(label: "Four Tet", count: 11, bytes: 0),
                     StatShare(label: "Burial", count: 8, bytes: 0)],
        decades: [StatShare(label: "1990s", count: 240, bytes: 0), StatShare(label: "2000s", count: 412, bytes: 0),
                  StatShare(label: "2010s", count: 431, bytes: 0), StatShare(label: "2020s", count: 201, bytes: 0)],
        genres: [StatShare(label: "Electronic", count: 402, bytes: 0), StatShare(label: "Indie", count: 388, bytes: 0)],
        imports: [StatShare(label: LibraryFacts.month(Date()), count: 23, bytes: 0)],
        hiresAlbums: 268, navidromeVersion: "0.60.1 (demo)")

    // MARK: Soulseek

    static let soulseek = SoulseekStatus(
        state: .online, username: "moonlit", message: nil, publicIp: "203.0.113.24", listenPort: 2234, reachable: true)

    static let soulseekStats = SoulseekStats(
        sharedFiles: 15_902, sharedFolders: 1_284, uploadsRunning: 2, uploadsWaiting: 5, downloadsRunning: 2,
        downloadedBytes: 412_000_000_000, uploadedBytes: 1_930_000_000_000, uploadsCompleted: 48_211)

    static let favourites: [FavouriteUser] = [
        FavouriteUser(username: "vinylghost", since: ago(minutes: 60 * 24 * 40), savedAt: ago(minutes: 60 * 3), folders: 4_120, files: 51_330),
        FavouriteUser(username: "nightowl_88", since: ago(minutes: 60 * 24 * 12), savedAt: nil, folders: 880, files: 9_412),
        FavouriteUser(username: "mariana", since: ago(minutes: 60 * 24 * 3), savedAt: ago(minutes: 60 * 50), folders: 230, files: 2_877),
    ]

    static let chat = ChatOverview(
        conversations: [
            ConversationSummary(username: "vinylghost",
                                last: ChatMessage(id: 1, at: ago(minutes: 8), from: "vinylghost", text: "the 24/96 rip is from the 2017 remaster btw", outgoing: false),
                                unread: 1),
            ConversationSummary(username: "mariana",
                                last: ChatMessage(id: 2, at: ago(minutes: 60 * 5), from: "moonlit", text: "thanks, got it all!", outgoing: true),
                                unread: 0),
        ],
        rooms: [RoomSummary(name: "flac", members: 312, joined: true, unread: 4),
                RoomSummary(name: "electronic", members: 1_204, joined: false, unread: 0)])

    static func user(_ name: String) -> SoulseekUser {
        SoulseekUser(
            username: name, exists: true, presence: .online, avgSpeed: 4_800_000, files: 51_330, folders: 4_120,
            country: "NL",
            profile: SoulseekProfile(description: "Lossless only. Ask if you need anything.", hasPicture: false,
                                     queueSize: 0, slotsFree: true, totalUploads: 12))
    }

    static let uploads: [SoulseekUpload] = [
        SoulseekUpload(id: 1, username: "k.jensen", filename: "@@music\\Burial\\Untrue\\02 Archangel.flac", size: 41_000_000,
                       bytes: 23_000_000, status: .transferring, queuedAt: ago(minutes: 3), speed: 1_300_000),
        SoulseekUpload(id: 2, username: "hiss&pop", filename: "@@music\\Radiohead\\Kid A\\01 Everything in Its Right Place.flac",
                       size: 38_000_000, bytes: 0, status: .queued, queuedAt: ago(minutes: 1), speed: 0),
    ]
}

/// What the demo has deleted this run (by the last part of the path: an id or a username).
final class DemoDeleted: @unchecked Sendable {
    static let shared = DemoDeleted()
    private let lock = NSLock()
    private var ids: Set<String> = []

    func insert(_ id: String) { lock.withLock { _ = ids.insert(id) } }
    func contains(_ id: String) -> Bool { lock.withLock { ids.contains(id) } }
    func clear() { lock.withLock { ids = [] } }
}
