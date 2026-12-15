import Foundation
import Testing

@testable import Delune

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try APIClient.decoder.decode(T.self, from: Data(json.utf8))
}

private func message(_ id: Int64, _ at: Int64, _ from: String, outgoing: Bool = false) -> ChatMessage {
    ChatMessage(id: id, at: at, from: from, text: "line \(id)", outgoing: outgoing)
}

@Suite struct SoulseekDecodingTests {
    @Test func chatEventsDecodeEveryKind() throws {
        let conversation = try decode(ChatUpdate.self, """
        {"type":"conversation","username":"vinylghost",
         "message":{"id":7,"at":1700000000,"from":"vinylghost","text":"hi","outgoing":false}}
        """)
        guard case .conversation(let who, let line) = conversation else { Issue.record("not a conversation"); return }
        #expect(who == "vinylghost")
        #expect(line.text == "hi")

        let room = try decode(ChatUpdate.self, #"{"type":"room","room":"flac","message":null}"#)
        #expect(room == .room("flac", message: nil))
        #expect(try decode(ChatUpdate.self, #"{"type":"rooms"}"#) == .rooms)
        #expect(try decode(ChatUpdate.self, #"{"type":"something-new"}"#) == .unknown)
    }

    @Test func roomsSharesAndHistoryDecode() throws {
        let room = try decode(ChatRoom.self, """
        {"name":"flac","joined":true,"members":[{"username":"lowtide","presence":"away","files":12,"avg_speed":3100,
         "country":null}],"messages":[]}
        """)
        #expect(room.members.first?.presence == .away)

        let tree = try decode(ShareTree.self, """
        {"username":"vinylghost","folders":[{"path":"@@vinyl\\\\Burial\\\\Untrue","files":15,"audio_files":13,
         "bytes":400000000,"quality_label":"FLAC","quality_rank":300}],"private_folders":2,"saved_at":null}
        """)
        #expect(tree.folders.first?.audioFiles == 13)
        #expect(tree.privateFolders == 2)

        let history = try decode(TransferHistory.self, """
        {"since":null,"uploaded_bytes":10,"downloaded_bytes":5,"all_time_uploaded_bytes":10,"all_time_downloaded_bytes":5,
         "files_sent":1,"people":1,"hours":[{"hour":3600,"uploaded_bytes":10,"downloaded_bytes":5}],
         "top_people":[{"username":"k.jensen","files":1,"bytes":10,"last_at":3600}],
         "top_albums":[{"folder":"@@m\\\\A\\\\B","title":"B","parent":"A","files":1,"bytes":10,"people":1,"last_at":3600}],
         "recent":[{"username":"k.jensen","filename":"@@m\\\\A\\\\B\\\\01 C.flac","size":10,"bytes":10,
                    "status":"completed","reason":null,"speed":1,"finished_at":3600}]}
        """)
        #expect(history.recent.first?.status == .completed)
        #expect(history.topAlbums.first?.parent == "A")
    }

    @Test func statsWithoutRelayCountStillDecode() throws {
        let stats = try decode(SoulseekStats.self, """
        {"shared_files":1,"shared_folders":1,"uploads_running":0,"uploads_waiting":0,"downloads_running":0,
         "downloaded_bytes":0,"uploaded_bytes":0,"uploads_completed":0}
        """)
        #expect(stats.distributedChildren == nil)
    }
}

@Suite struct ChatLayoutTests {
    @Test func linesFromOnePersonWithinFiveMinutesGroup() {
        let lines = ChatLayout.lines([
            message(1, 1_000, "vinylghost"),
            message(2, 1_100, "vinylghost"),
            message(3, 1_100 + 301, "vinylghost"),
            message(4, 1_500, "moonlit", outgoing: true),
        ], me: "moonlit")
        #expect(lines.map(\.startsGroup) == [true, false, true, true])
        #expect(lines.map(\.endsGroup) == [false, true, true, true])
        #expect(lines.map(\.mine) == [false, false, false, true])
    }

    @Test func aQuietQuarterHourGetsATime() {
        let lines = ChatLayout.lines([
            message(1, 0, "a"), message(2, 60, "a"), message(3, 60 + 15 * 60, "a"),
        ], me: nil)
        #expect(lines.map(\.timeAbove) == [true, false, true])
        // A time between lines always breaks the group.
        #expect(lines[1].endsGroup)
        #expect(lines[2].startsGroup)
    }

    @Test func ourRoomLinesAreOursWhateverTheCase() {
        let lines = ChatLayout.lines([message(1, 0, "Moonlit"), message(2, 10, "lowtide")], me: "moonlit")
        #expect(lines.map(\.mine) == [true, false])
    }

    @Test func clockReadsLikeTheWeb() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let now = Date(timeIntervalSince1970: 1_700_000_000)
        let long = Int64(now.timeIntervalSince1970) - 40 * 86_400
        // Weeks ago: the date, with no time.
        #expect(!ChatClock.short(long, now: now, calendar: calendar).contains(":"))
        #expect(ChatClock.separator(Int64(now.timeIntervalSince1970) - 60, now: now, calendar: calendar).hasPrefix("Today"))
    }
}

@Suite struct ShareTreeTests {
    private func folder(_ path: String, audio: Int = 10) -> ShareFolder {
        ShareFolder(path: path, files: audio, audioFiles: audio, bytes: 1, qualityLabel: "FLAC", qualityRank: 1)
    }

    private var folders: [ShareFolder] {
        [
            folder("@@music\\Radiohead\\Kid A"),
            folder("@@music\\Radiohead\\OK Computer"),
            folder("@@music\\Burial\\Untrue"),
            folder("@@music\\Boards of Canada\\Music Has the Right to Children\\CD 2"),
            folder("@@music\\Boards of Canada\\Music Has the Right to Children\\CD 1"),
        ]
    }

    @Test func buildsSortedNodesWithCounts() {
        let tree = ShareTreeIndex.build(folders)
        #expect(tree.count == 1)
        #expect(tree[0].count == 5)
        #expect(tree[0].children.map(\.name) == ["Boards of Canada", "Burial", "Radiohead"])
        let boc = tree[0].children[0].children[0]
        #expect(boc.folder == nil)
        #expect(boc.children.map(\.name) == ["CD 1", "CD 2"])
        #expect(boc.children[0].isAlbum)
    }

    @Test func opensSingleChildChains() {
        let tree = ShareTreeIndex.build(folders)
        #expect(ShareTreeIndex.initiallyOpen(tree) == ["@@music"])
        let rows = ShareTreeIndex.visibleRows(tree, open: ["@@music"], filter: "")
        #expect(rows.map(\.name) == ["@@music", "Boards of Canada", "Burial", "Radiohead"])
    }

    @Test func filteringOpensEveryBranchToAMatch() {
        let tree = ShareTreeIndex.build(folders)
        let rows = ShareTreeIndex.visibleRows(tree, open: [], filter: "computer")
        #expect(rows.map(\.name) == ["@@music", "Radiohead", "OK Computer"])
        #expect(ShareTreeIndex.visibleRows(tree, open: [], filter: "nothing like this").isEmpty)
    }

    @Test func pathsReadAsAlbums() {
        let disc = SoulseekPath.album(ofFolder: "@@music\\Boards of Canada\\1998 - Music Has the Right to Children\\CD 1")
        #expect(disc.album == "Music Has the Right to Children")
        #expect(disc.artist == "Boards of Canada")
        #expect(disc.disc == "CD 1")
        let file = SoulseekPath.album(ofFile: "@@music\\Burial\\2007 - Untrue [FLAC]\\02 Archangel.flac")
        #expect(file?.artist == "Burial")
        #expect(file?.album == "Untrue")
        #expect(SoulseekPath.trackTitle("@@music\\Burial\\Untrue\\02 Archangel.flac") == "Archangel")
        #expect(SoulseekPath.displayName("@@") == "Shares")
        #expect(SoulseekPath.context("@@music\\Burial\\Untrue") == "music Burial Untrue")
    }

    @Test func labelsColourByTier() {
        #expect(QualityTier(label: "FLAC 24/96") == .hiRes)
        #expect(QualityTier(label: "ALAC 16/192") == .hiRes)
        #expect(QualityTier(label: "FLAC") == .lossless)
        #expect(QualityTier(label: "MP3 320") == .lossy)
        #expect(QualityTier(label: nil) == .unknown)
    }
}

@Suite struct UploadsTests {
    @Test func ratioSaysWhereWeStand() {
        #expect(SeedRatio(up: 0, down: 0).standing == .none)
        #expect(SeedRatio(up: 5, down: 0).text == "∞")
        #expect(SeedRatio(up: 3, down: 2).standing == .generous)
        #expect(SeedRatio(up: 1, down: 2).standing == .fair)
        #expect(SeedRatio(up: 1, down: 4).standing == .taking)
    }

    @Test func hoursSumIntoDaysWithGapsFilled() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let now = Date(timeIntervalSince1970: 10 * 86_400 + 3_600)
        let hours = [
            TransferHour(hour: 10 * 86_400, uploadedBytes: 5, downloadedBytes: 1),
            TransferHour(hour: 10 * 86_400 + 1_800, uploadedBytes: 5, downloadedBytes: 1),
            TransferHour(hour: 8 * 86_400, uploadedBytes: 7, downloadedBytes: 0),
        ]
        let days = TransferDays.days(hours, count: 3, now: now, calendar: calendar)
        #expect(days.map(\.up) == [7, 0, 10])
        #expect(days.map(\.down) == [0, 0, 2])
    }

    @Test func recentPeopleKeepSixNewestWithoutRepeats() {
        var list: [String] = []
        for name in ["a", "b", "c", "d", "e", "f", "g"] { list = RecentPeople.adding(name, to: list) }
        #expect(list == ["g", "f", "e", "d", "c", "b"])
        #expect(RecentPeople.adding("C", to: list) == ["C", "g", "f", "e", "d", "b"])
    }
}
