import Foundation

/// The Soulseek tab's demo: a busy node with friends, a chat going, rooms, a shared library and a
/// month of people downloading from it. Takes precedence over the older Soulseek routes.
extension DemoFixtures {
    private static func soulseekRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static var soulseekRoutes: [Route] {
        [
            soulseekRoute("GET", "/soulseek/stats") { _ in .ok(soulseekStatsLive) },
            soulseekRoute("GET", "/soulseek/favourites") { _ in .ok(favourites) },
            soulseekRoute("PUT", "/soulseek/favourites/:name") { request in
                let name = request.segments[2]
                return .ok([FavouriteUser(username: name, since: now, savedAt: nil, folders: 0, files: 0)] + favourites)
            },
            soulseekRoute("DELETE", "/soulseek/favourites/:name") { request in
                .ok(favourites.filter { $0.username != request.segments[2] })
            },
            soulseekRoute("GET", "/soulseek/chat") { _ in
                var overview = chatOverview
                overview.conversations.removeAll { DemoDeleted.shared.contains($0.username) }
                return .ok(overview)
            },
            soulseekRoute("GET", "/soulseek/chat/users/:name") { request in .ok(conversation(with: request.segments[3])) },
            soulseekRoute("POST", "/soulseek/chat/users/:name") { request in
                let text = request.body.flatMap { try? JSONDecoder().decode([String: String].self, from: $0)["text"] } ?? ""
                return .ok(ChatMessage(id: Int64(Date().timeIntervalSince1970 * 1000), at: Int64(Date().timeIntervalSince1970),
                                       from: "moonlit", text: text, outgoing: true))
            },
            soulseekRoute("GET", "/soulseek/chat/rooms/:room") { request in .ok(room(request.segments[3])) },
            soulseekRoute("GET", "/soulseek/users/:name") { request in .ok(peer(request.segments[2])) },
            soulseekRoute("GET", "/soulseek/users/:name/shares") { request in .ok(shares(of: request.segments[2])) },
            soulseekRoute("GET", "/soulseek/users/:name/folder") { request in
                .ok(sharedFolder(user: request.segments[2], path: request.value("path") ?? ""))
            },
            soulseekRoute("GET", "/soulseek/uploads") { _ in .ok(liveUploads) },
            soulseekRoute("GET", "/soulseek/uploads/history") { request in
                .ok(transferHistory(HistoryPeriod(rawValue: request.value("period") ?? "30d") ?? .month))
            },
            soulseekRoute("GET", "/sharing") { _ in
                .ok(SharingSummary(settings: .init(enabled: true, banned: []), files: 15_902, folders: 1_284))
            },
        ]
    }

    // MARK: Node

    static let soulseekStatsLive = SoulseekStats(
        sharedFiles: 15_902, sharedFolders: 1_284, uploadsRunning: 3, uploadsWaiting: 4, downloadsRunning: 2,
        downloadedBytes: 412_000_000_000, uploadedBytes: 1_930_000_000_000, uploadsCompleted: 48_211,
        distributedChildren: 3)

    // MARK: Chat

    static let chatOverview = ChatOverview(
        conversations: [
            ConversationSummary(username: "vinylghost", last: vinylghostThread.last, unread: 2),
            ConversationSummary(username: "mariana",
                                last: ChatMessage(id: 2, at: ago(minutes: 60 * 5), from: "moonlit", text: "thanks, got it all!", outgoing: true),
                                unread: 0),
            ConversationSummary(username: "crate.digger",
                                last: ChatMessage(id: 3, at: ago(minutes: 60 * 26), from: "crate.digger",
                                                  text: "any chance you've got the Rounds 10th anniversary bonus disc?", outgoing: false),
                                unread: 0),
            ConversationSummary(username: "k.jensen",
                                last: ChatMessage(id: 4, at: ago(minutes: 60 * 24 * 4), from: "moonlit",
                                                  text: "no worries, queue's moving now", outgoing: true),
                                unread: 0),
            ConversationSummary(username: "sundaypaper",
                                last: ChatMessage(id: 5, at: ago(minutes: 60 * 24 * 12), from: "sundaypaper",
                                                  text: "cheers for the Jubilee rip", outgoing: false),
                                unread: 0),
        ],
        rooms: [
            RoomSummary(name: "flac", members: 312, joined: true, unread: 4),
            RoomSummary(name: "indie heads", members: 58, joined: true, unread: 0),
            RoomSummary(name: "electronic", members: 1_204, joined: false, unread: 0),
            RoomSummary(name: "hip-hop", members: 2_210, joined: false, unread: 0),
            RoomSummary(name: "jazz", members: 512, joined: false, unread: 0),
            RoomSummary(name: "ambient", members: 388, joined: false, unread: 0),
            RoomSummary(name: "vinyl rips", members: 96, joined: false, unread: 0),
            RoomSummary(name: "classical", members: 141, joined: false, unread: 0),
        ])

    private static func line(_ id: Int64, _ minutesAgo: Int64, _ from: String, _ text: String) -> ChatMessage {
        ChatMessage(id: id, at: ago(minutes: minutesAgo), from: from, text: text, outgoing: from == "moonlit")
    }

    static let vinylghostThread: [ChatMessage] = [
        line(101, 60 * 26, "moonlit", "hey! saw you've got OK Computer as a 24/96 vinyl rip"),
        line(102, 60 * 26 - 1, "moonlit", "mind if I grab it? happy to share back, I've got most of Warp's catalogue"),
        line(103, 60 * 25, "vinylghost", "sure, slot's free"),
        line(104, 60 * 25 - 1, "vinylghost", "it's the 1997 UK pressing, cleaned up by hand. a couple of the quiet bits on Fitter Happier still have a little crackle"),
        line(105, 60 * 3, "moonlit", "came through perfectly, sounds incredible on Let Down"),
        line(106, 60 * 3 - 1, "moonlit", "do you have Kid A in the same quality?"),
        line(107, 9, "vinylghost", "only the 16-bit one for now, but I'm ripping the Kid A Mnesia box this weekend"),
        line(108, 8, "vinylghost", "the 24/96 rip is from the 2017 remaster btw"),
    ]

    static func conversation(with username: String) -> [ChatMessage] {
        switch username {
        case "vinylghost": vinylghostThread
        case "mariana":
            [line(201, 60 * 6, "mariana", "hi, I'm downloading Punisher from you, it's crawling a bit"),
             line(202, 60 * 6 - 2, "moonlit", "bumped you up the queue, should be quicker now"),
             line(203, 60 * 5, "moonlit", "thanks, got it all!")]
        default: []
        }
    }

    static func room(_ name: String) -> ChatRoom {
        let joined = chatOverview.rooms.first { $0.name == name }?.joined ?? false
        let members = [
            RoomPerson(username: "vinylghost", presence: .online, files: 51_330, avgSpeed: 4_800_000, country: "NL"),
            RoomPerson(username: "crate.digger", presence: .online, files: 22_014, avgSpeed: 1_200_000, country: "DE"),
            RoomPerson(username: "lowtide", presence: .away, files: 8_120, avgSpeed: 3_100_000, country: "GB"),
            RoomPerson(username: "hiss&pop", presence: .online, files: 3_902, avgSpeed: 1_700_000, country: "FR"),
            RoomPerson(username: "polarbear", presence: .offline, files: 640, avgSpeed: 220_000, country: "CA"),
            RoomPerson(username: "moonlit", presence: .online, files: 15_902, avgSpeed: 2_600_000, country: "GB"),
        ]
        guard joined else { return ChatRoom(name: name, joined: false, members: [], messages: []) }
        return ChatRoom(name: name, joined: true, members: members, messages: [
            line(301, 60 * 2, "crate.digger", "anyone found a clean rip of Music Has the Right to Children? mine has a skip in Roygbiv"),
            line(302, 60 * 2 - 3, "lowtide", "the 2004 Warp reissue is the one you want"),
            line(303, 60 * 2 - 4, "lowtide", "the original CD has that dropout baked in"),
            line(304, 60 * 2 - 6, "moonlit", "I've got the reissue in FLAC, grab it from me"),
            line(305, 40, "hiss&pop", "is 24/192 ever worth it or is it just bigger files"),
            line(306, 38, "vinylghost", "for vinyl rips 24/96 is plenty"),
            line(307, 37, "vinylghost", "192 mostly records the needle"),
            line(308, 12, "crate.digger", "got it, thanks moonlit, sounds perfect"),
        ])
    }

    // MARK: People

    static func peer(_ name: String) -> SoulseekUser {
        switch name.lowercased() {
        case "vinylghost":
            return SoulseekUser(
                username: name, exists: true, presence: .online, avgSpeed: 8_900_000, files: 48_211, folders: 3_120,
                country: "NL",
                profile: SoulseekProfile(
                    description: "Mostly vinyl rips and hi-res. Say hi if you share something good.",
                    hasPicture: false, queueSize: 0, slotsFree: true, totalUploads: 12_407))
        case "polarbear":
            return SoulseekUser(username: name, exists: true, presence: .offline, avgSpeed: 0, files: 640, folders: 52,
                                country: "CA", profile: nil)
        case "nobody", "nobody_here":
            return SoulseekUser(username: name, exists: false, presence: .offline, avgSpeed: 0, files: 0, folders: 0,
                                country: nil, profile: nil)
        default:
            return SoulseekUser(
                username: name, exists: true, presence: .away, avgSpeed: 1_400_000, files: 9_412, folders: 880,
                country: "DE",
                profile: SoulseekProfile(description: "", hasPicture: false, queueSize: 3, slotsFree: false, totalUploads: 211))
        }
    }

    /// A tidy library: one share root, artist folders, album folders tagged with their quality.
    static func shares(of username: String) -> ShareTree {
        let albums: [(DemoAlbum, String, String?)] = [
            (DemoCatalogue.okComputer, "[24-96 vinyl]", "FLAC 24/96"),
            (DemoCatalogue.kidA, "[FLAC]", "FLAC"),
            (DemoCatalogue.inRainbows, "[FLAC 24-44]", "FLAC 24/44.1"),
            (DemoCatalogue.untrue, "[FLAC]", "FLAC"),
            (DemoCatalogue.rounds, "[MP3 320]", "MP3 320"),
            (DemoCatalogue.desire, "[FLAC 24-96]", "FLAC 24/96"),
            (DemoCatalogue.beTheCowboy, "[FLAC]", "FLAC"),
            (DemoCatalogue.punisher, "[FLAC]", "FLAC"),
            (DemoCatalogue.sable, "[WEB]", "AAC 256"),
        ]
        var folders: [ShareFolder] = albums.map { album, tag, label in
            let lossless = label?.hasPrefix("FLAC") ?? false
            return ShareFolder(
                path: "@@vinyl\\\(album.artist)\\\(album.folderTitle) \(tag)", files: album.tracks.count + 2,
                audioFiles: album.tracks.count, bytes: Int64(album.tracks.count) * (lossless ? 38_000_000 : 9_000_000),
                qualityLabel: label, qualityRank: lossless ? 300 : 100)
        }
        // A two-disc album, and a folder of scans with no audio.
        let boc = DemoCatalogue.musicHasTheRight
        for disc in 1...2 {
            folders.append(ShareFolder(
                path: "@@vinyl\\\(boc.artist)\\\(boc.folderTitle)\\CD \(disc)", files: 9, audioFiles: 9 - disc,
                bytes: 310_000_000, qualityLabel: "FLAC", qualityRank: 300))
        }
        folders.append(ShareFolder(path: "@@vinyl\\Radiohead\\Artwork scans", files: 14, audioFiles: 0, bytes: 92_000_000,
                                   qualityLabel: nil, qualityRank: 0))
        return ShareTree(username: username, folders: folders, privateFolders: 2, savedAt: nil)
    }

    static func sharedFolder(user: String, path: String) -> Candidate {
        let name = SoulseekPath.album(ofFolder: path)
        let album = DemoCatalogue.best(for: "\(name.artist ?? "") \(name.album)")
        var copy = candidate(album, sharer: 0)
        copy.username = user
        copy.folder = path
        copy.id = "\(user)\u{1F}\(path)"
        return copy
    }

    // MARK: Uploads

    static let liveUploads: [SoulseekUpload] = [
        SoulseekUpload(id: 11, username: "k.jensen", filename: "@@music\\Burial\\2007 - Untrue\\02 Archangel.flac",
                       size: 41_000_000, bytes: 23_000_000, status: .transferring, queuedAt: ago(minutes: 3), speed: 1_300_000),
        SoulseekUpload(id: 12, username: "hiss&pop",
                       filename: "@@music\\Radiohead\\2000 - Kid A\\01 Everything in Its Right Place.flac",
                       size: 38_000_000, bytes: 31_500_000, status: .transferring, queuedAt: ago(minutes: 6), speed: 2_600_000),
        SoulseekUpload(id: 13, username: "crate.digger",
                       filename: "@@music\\Boards of Canada\\1998 - Music Has the Right to Children\\04 Telephasic Workshop.flac",
                       size: 44_000_000, bytes: 0, status: .connecting, queuedAt: ago(minutes: 1), speed: 0),
        SoulseekUpload(id: 14, username: "crate.digger",
                       filename: "@@music\\Boards of Canada\\1998 - Music Has the Right to Children\\05 Triangles & Rhombuses.flac",
                       size: 29_000_000, bytes: 0, status: .queued, queuedAt: ago(minutes: 1), speed: 0),
        SoulseekUpload(id: 15, username: "crate.digger",
                       filename: "@@music\\Boards of Canada\\1998 - Music Has the Right to Children\\06 Sixtyten.flac",
                       size: 52_000_000, bytes: 0, status: .queued, queuedAt: ago(minutes: 1), speed: 0),
        SoulseekUpload(id: 16, username: "polarbear", filename: "@@music\\Mitski\\2018 - Be the Cowboy\\01 Geyser.flac",
                       size: 24_000_000, bytes: 0, status: .queued, queuedAt: ago(minutes: 2), speed: 0),
    ]

    static func transferHistory(_ period: HistoryPeriod) -> TransferHistory {
        // A believable month: busy evenings, a quiet patch, a big weekend.
        var hours: [TransferHour] = []
        let start = now - Int64(period.days) * 86_400
        var seed: UInt64 = 0x5EED
        func next() -> Double {
            seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return Double(seed >> 33) / Double(1 << 31)
        }
        var hour = start - start % 3_600
        while hour < now {
            let day = (hour - start) / 86_400
            let evening = (hour / 3_600) % 24 >= 18
            let quiet = (12...15).contains(day % 30)
            let base = quiet ? 0.15 : (evening ? 1.6 : 0.6)
            let up = Int64(base * next() * 380_000_000)
            let down = Int64((quiet ? 0.1 : 0.45) * next() * 260_000_000)
            hours.append(TransferHour(hour: hour, uploadedBytes: up, downloadedBytes: down))
            hour += 3_600
        }
        let up = hours.reduce(0) { $0 + $1.uploadedBytes }
        let down = hours.reduce(0) { $0 + $1.downloadedBytes }
        let records: [UploadRecord] = (0..<24).map { i in
            let people = ["k.jensen", "hiss&pop", "crate.digger", "lowtide", "sundaypaper", "polarbear", "mariana"]
            let album = DemoCatalogue.all[i % DemoCatalogue.all.count]
            let track = album.tracks[i % album.tracks.count]
            let failed = i % 9 == 4
            return UploadRecord(
                username: people[i % people.count],
                filename: "@@music\\\(album.artist)\\\(album.folderTitle)\\\(String(format: "%02d", i % album.tracks.count + 1)) \(track).flac",
                size: 36_000_000, bytes: failed ? 12_000_000 : 36_000_000, status: failed ? .failed : .completed,
                reason: failed ? "they went offline" : nil, speed: 1_800_000, finishedAt: ago(minutes: Int64(14 + i * 47)))
        }
        return TransferHistory(
            since: period == .all ? nil : start, uploadedBytes: up, downloadedBytes: down,
            allTimeUploadedBytes: 1_930_000_000_000, allTimeDownloadedBytes: 412_000_000_000,
            filesSent: period == .week ? 312 : 1_284, people: period == .week ? 23 : 87, hours: hours,
            topPeople: [
                UploadPerson(username: "crate.digger", files: 212, bytes: 7_400_000_000, lastAt: ago(minutes: 1)),
                UploadPerson(username: "k.jensen", files: 148, bytes: 5_100_000_000, lastAt: ago(minutes: 3)),
                UploadPerson(username: "hiss&pop", files: 96, bytes: 3_300_000_000, lastAt: ago(minutes: 6)),
                UploadPerson(username: "lowtide", files: 61, bytes: 1_900_000_000, lastAt: ago(minutes: 60 * 9)),
                UploadPerson(username: "sundaypaper", files: 30, bytes: 860_000_000, lastAt: ago(minutes: 60 * 50)),
            ],
            topAlbums: [
                album(DemoCatalogue.musicHasTheRight, people: 14, files: 230),
                album(DemoCatalogue.okComputer, people: 11, files: 132),
                album(DemoCatalogue.untrue, people: 9, files: 117),
                album(DemoCatalogue.punisher, people: 6, files: 66),
            ],
            recent: records)
    }

    private static func album(_ album: DemoAlbum, people: Int, files: Int) -> UploadAlbum {
        UploadAlbum(folder: "@@music\\\(album.artist)\\\(album.folderTitle)", title: album.folderTitle, parent: album.artist,
                    files: files, bytes: Int64(files) * 34_000_000, people: people, lastAt: ago(minutes: 60 * 4))
    }
}
