import Foundation
import Testing

@testable import Delune

// MARK: - Search model logic

@Suite struct SearchLogicTests {
    @Test func aSongSearchNeverTargetsSomeoneElsesAlbum() {
        let albums = [AlbumHit(title: "Money", artist: "Someone Else"),
                      AlbumHit(title: "The Dark Side of the Moon", artist: "Pink Floyd")]
        #expect(SearchModel.namedAlbum(albums, words: "Pink Floyd Money", artist: "Pink Floyd") == nil)
        #expect(SearchModel.namedAlbum(albums, words: "pink floyd the dark side of the moon", artist: "Pink Floyd")?.title
            == "The Dark Side of the Moon")
        #expect(SearchModel.namedAlbum(albums, words: "money", artist: nil)?.artist == "Someone Else",
                "no artist named: any album the words name")
    }

    @Test func soulseekHasNothingWhenItCouldntBeAskedToo() {
        #expect(SearchModel.soulseekEmpty(.done, copies: 0))
        #expect(SearchModel.soulseekEmpty(.failed, copies: 0), "no Soulseek here: Fetch with is what's left")
        #expect(!SearchModel.soulseekEmpty(.running, copies: 0), "still asking")
        #expect(!SearchModel.soulseekEmpty(.done, copies: 2))
        #expect(!SearchModel.soulseekEmpty(.failed, copies: 2), "it failed after some answered")
    }

    @Test func recentSearchesAreNewestFirstWithoutRepeats() {
        var list: [String] = []
        for q in ["burial", "four tet", "Burial", "a", "b", "c", "d", "e"] {
            list = SearchModel.remembering(q, in: list)
        }
        #expect(list == ["e", "d", "c", "b", "a", "Burial"])
        #expect(list.count == 6)
    }

    @Test func textFilterKeepsAndExcludesWords() {
        let candidate = DemoFixtures.candidate(DemoCatalogue.okComputer, sharer: 0)
        #expect(SearchModel.matches(candidate, []))
        #expect(SearchModel.matches(candidate, ["radiohead"]))
        #expect(SearchModel.matches(candidate, ["vinylghost"]))
        #expect(!SearchModel.matches(candidate, ["-radiohead"]))
        #expect(!SearchModel.matches(candidate, ["kid"]))
    }

    @Test func songsMatchTheirTitleAndTheRestOfTheQuery() {
        let candidates = [DemoFixtures.candidate(DemoCatalogue.okComputer, sharer: 0),
                          DemoFixtures.candidate(DemoCatalogue.okComputer, sharer: 4)]
        let hits = SearchModel.trackHits(candidates, query: "radiohead karma police")
        #expect(hits.count == 2)
        let allKarma = hits.allSatisfy { $0.title == "Karma Police" }
        #expect(allKarma)
        // Lossless before lossy when both are ready.
        #expect(hits.first?.candidate.tier == .hiRes)
        // An album title alone isn't a song.
        #expect(SearchModel.trackHits(candidates, query: "radiohead ok computer").isEmpty)
    }

    @Test func narrowingKeepsOneSongAndThePictures() {
        let candidate = DemoFixtures.candidate(DemoCatalogue.untrue, sharer: 1)
        let song = candidate.audio[1]
        let narrowed = candidate.narrowed(to: song)
        #expect(narrowed.audioFiles == 1)
        #expect(narrowed.audio == [song])
        #expect(narrowed.files.contains { $0.name == "cover.jpg" })
        #expect(narrowed.totalBytes == song.size + 1_840_211)
    }

    @Test func catalogueAlbumsPutTheNamedArtistFirst() {
        let found = MusicSearch(
            artists: [ArtistHit(name: "Radiohead", picture: nil, listeners: 6_000_000)],
            albums: [AlbumHit(title: "Kid A Mnesia", artist: "Thom Yorke"), AlbumHit(title: "Kid A", artist: "Radiohead")])
        #expect(SearchModel.artist(found, for: "radiohead kid a")?.name == "Radiohead")
        #expect(SearchModel.albums(found, for: "radiohead kid a").first?.title == "Kid A")
        #expect(SearchModel.artist(found, for: "kid a") == nil)
    }
}

// MARK: - Formatting

@Suite struct SearchFormatTests {
    @Test func qualityInWords() {
        #expect(SearchFormat.quality(Quality(codec: .flac, bitDepth: 24, sampleRate: 96_000, bitrateKbps: nil, vbr: false)) == "24 bit, 96 kHz")
        #expect(SearchFormat.quality(Quality(codec: .flac, bitDepth: 16, sampleRate: 44_100, bitrateKbps: nil, vbr: false)) == "16 bit, 44.1 kHz")
        #expect(SearchFormat.quality(Quality(codec: .mp3, bitDepth: nil, sampleRate: nil, bitrateKbps: 245, vbr: true)) == "245 kbps, variable")
        #expect(SearchFormat.quality(nil) == "Quality not reported")
    }

    @Test func lengths() {
        #expect(SearchFormat.length(35 * 60) == "35 min")
        #expect(SearchFormat.length(64 * 60) == "1 h 04 min")
        #expect(SearchFormat.length(nil) == "None")
    }

    @Test func releaseDaysReadNaturally() {
        let now = Date()
        func day(_ offset: Int) -> String {
            let formatter = DateFormatter()
            formatter.calendar = Calendar(identifier: .gregorian)
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.dateFormat = "yyyy-MM-dd"
            return formatter.string(from: Calendar.current.date(byAdding: .day, value: offset, to: now)!)
        }
        #expect(SearchFormat.releaseDay(day(0), now: now) == "Out today")
        #expect(SearchFormat.releaseDay(day(1), now: now) == "Out tomorrow")
        #expect(SearchFormat.releaseDay(day(4), now: now) == "Out in 4 days")
        #expect(SearchFormat.releaseDay(day(-1), now: now) == "Yesterday")
        #expect(SearchFormat.releaseDay(day(-3), now: now) == "3 days ago")
        #expect(SearchFormat.kind("ep") == "EP")
        #expect(SearchFormat.kind("album") == "Album")
    }

    @Test func listeningTime() {
        #expect(SearchFormat.listening(40 * 60) == "40 minutes")
        #expect(SearchFormat.listening(52 * 3600) == "52 hours")
        #expect(SearchFormat.listening(12 * 86_400) == "12 days")
    }

    #if canImport(SwiftUI)
    @Test func monthLabels() {
        #expect(StatsView.monthLabel("2026-09") == "Sep")
        #expect(StatsView.monthLabel("odd") == "odd")
    }
    #endif

    #if canImport(SwiftUI)
    @Test func radarGroupsByWhenItCameOut() {
        let groups = RadarView.grouped(DemoFixtures.searchRadar)
        let titles = groups.map { $0.title }
        let soonAreUpcoming = groups[0].releases.allSatisfy { $0.upcoming }
        #expect(titles == ["Coming soon", "This week", "This month", "Earlier"])
        #expect(soonAreUpcoming)
        #expect(groups[0].releases.first?.title == "Three Drums")
    }
    #endif
}

// MARK: - Decoding and the demo

@Suite struct SearchEndpointTests {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try APIClient.decoder.decode(T.self, from: Data(json.utf8))
    }

    @Test func artistDecodes() throws {
        let artist = try decode(ArtistInfo.self, """
        {"name":"Burial","picture":null,"listeners":412000,
         "albums":[{"title":"Untrue","year":2007,"cover":null,"kind":"album","in_library":true}],
         "in_library":[{"id":"al-1","title":"Untrue","year":2007,"track_count":13}]}
        """)
        #expect(artist.albums.first?.inLibrary == true)
        #expect(artist.inLibrary.first?.trackCount == 13)
    }

    @Test func libraryHoldingAndFollowsDecode() throws {
        let holding = try decode(LibraryHolding.self, """
        {"state":"in-library","album":"Rounds","artist":"Four Tet","year":2003,
         "tracks":[{"title":"Hands","track":1,"disc":1}],"quality_label":"FLAC"}
        """)
        #expect(holding.owned)
        #expect(holding.tracks.count == 1)
        let follow = try decode(Follow.self, #"{"artist":"Bon Iver","deezer_id":1190,"picture":null,"added_by":"aidan","since":1,"last_checked":null,"seen":[]}"#)
        #expect(follow.deezerId == 1190)
        let album = try decode(AlbumFollow.self, #"{"id":302127,"artist":"Burial","title":"Untrue","cover":null,"added_by":"aidan","since":1,"last_checked":null,"tracks":13,"queued":[]}"#)
        #expect(album.id == 302_127)
    }

    let api = DemoAPI(latency: .zero)

    @Test func demoAnswersTheSearchTab() async throws {
        let artist = try await api.artist("Radiohead")
        #expect(artist.albums.contains { $0.kind == "single" })
        #expect(!artist.inLibrary.isEmpty)
        #expect(try await api.libraryAlbum(artist: "Radiohead", album: "Kid A", context: nil).owned)
        #expect(try await !api.libraryAlbum(artist: "Radiohead", album: "OK Computer", context: nil).owned)
        #expect(try await !api.follows().isEmpty)
        #expect(try await api.follow(artist: "Burial").artist == "Burial")
        #expect(try await api.libraryStats(fresh: true).imports?.count == 12)
        #expect(try await api.classify(DemoFixtures.demoPlaylistLink).isLink)
    }

    @Test func pastedPlaylistResolvesToAPlaylist() async throws {
        var link: ResolvedLink?
        for try await event in api.search(DemoFixtures.demoPlaylistLink) {
            if case .resolved(let resolved) = event { link = resolved }
        }
        #expect(link?.isPlaylist == true)
    }
}

@MainActor @Suite struct SearchFieldTests {
    @Test func clearingTheFieldGoesBackToSearchHome() {
        let model = SearchModel()
        model.submit("radiohead ok computer")
        #expect(model.status != .idle)
        model.text = ""
        #expect(model.status == .idle)
        #expect(model.query == nil)
        #expect(model.candidates.isEmpty)
        #expect(!model.isTyping)
    }
}

// MARK: - Search before typing

@Suite struct SearchHomeTests {
    @Test func openedItemsAreNewestFirstWithoutRepeats() {
        var list: [OpenedItem] = []
        list = RecentlyOpened.recording(.album("OK Computer", artist: "Radiohead", cover: "a"), in: list)
        list = RecentlyOpened.recording(.artist("Burial", picture: nil), in: list)
        list = RecentlyOpened.recording(.album("ok computer", artist: "radiohead", cover: nil), in: list)
        #expect(list.map(\.title) == ["ok computer", "Burial"])
        // Opened again without a cover: the one it had stays.
        #expect(list.first?.cover == "a")
        for n in 0..<20 { list = RecentlyOpened.recording(.artist("Artist \(n)", picture: nil), in: list) }
        #expect(list.count == RecentlyOpened.limit)
    }

    @Test func albumAndArtistOfTheSameNameAreDifferent() {
        let list = RecentlyOpened.recording(.album("Burial", artist: "Burial", cover: nil),
                                            in: [.artist("Burial", picture: nil)])
        #expect(list.count == 2)
    }

    @Test func libraryIsOneAlbumCount() {
        var stats = DemoFixtures.stats
        #expect(LibraryFacts.headline(stats) == "\(SearchFormat.count(stats.albums)) albums")
        stats.songs = 0
        #expect(LibraryFacts.headline(stats) == nil)
        #expect(LibraryFacts.month(Date(timeIntervalSince1970: 1_796_000_000)).count == 7)
    }

    #if canImport(SwiftUI)
    @Test func statsBarsAreSharesOfTheBiggest() {
        #expect(StatsView.share(5, of: 10) == 0.5)
        #expect(StatsView.share(10, of: 10) == 1)
        #expect(StatsView.share(12, of: 10) == 1)
        #expect(StatsView.share(3, of: 0) == 0)
    }
    #endif

    #if canImport(SwiftUI)
    @Test func soulseekShowsOnSearchOnlyWhenDown() {
        #expect(SearchHome.isDown(.stopped))
        #expect(SearchHome.isDown(.notConfigured))
        #expect(!SearchHome.isDown(.online))
        #expect(!SearchHome.isDown(.connecting))
    }
    #endif
}
