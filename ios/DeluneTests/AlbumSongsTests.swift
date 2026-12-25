import Foundation
import Testing

@testable import Delune

/// What an album page offers for the songs the library lacks.
@MainActor
struct AlbumSongsTests {
    private static func album(_ states: [SongState], canGet: Bool = true, getting: SongsOnTheWay? = nil,
                              tracklist: TracklistState = .known) -> AlbumSongs {
        AlbumSongs(
            library: LibraryHolding(state: "in-library", album: "Tin Roof Weather", artist: "Pell Ottoway", tracks: []),
            tracklist: tracklist,
            songs: states.enumerated().map { AlbumSong(disc: 1, position: $0.offset + 1, title: "Song \($0.offset)", state: $0.element) },
            canGet: canGet, getting: getting)
    }

    @Test func getIsOnlyForWhatIsLeftToAskFor() {
        let some = Self.album([.have, .missing, .inReview, .notFound, .added])
        #expect(some.offer == .get(2))
        #expect(some.have == 2)
        #expect(!some.isWhole)
        #expect(Self.album([.have, .missing], canGet: false).offer == .none)
        #expect(Self.album([.have, .inReview]).offer == .none)
        #expect(Self.album([.have, .added]).isWhole)
    }

    @Test func theRingFillsWithTheSongOnItsWay() {
        var album = Self.album([.here, .getting, .waiting], getting: SongsOnTheWay(done: 1, of: 4))
        album.songs[1].percent = 50
        #expect(album.offer == .getting(SongsOnTheWay(done: 1, of: 4), progress: 0.375))
    }

    @Test func newerStatesFromTheServerStillRead() throws {
        let json = #"""
        {"library":{"state":"in-library","album":"A","artist":"B","year":null,"tracks":[],"quality_label":null,"quality":null,
          "navidrome_link":null},"tracklist":"guessed","can_get":true,"getting":null,
         "songs":[{"disc":1,"position":1,"title":"One","artist":null,"duration_secs":60,"deezer_id":null,"state":"in-review","percent":null},
                  {"disc":1,"position":2,"title":"Two","artist":null,"duration_secs":60,"deezer_id":7,"state":"on-the-moon","percent":null}]}
        """#
        let album = try APIClient.decoder.decode(AlbumSongs.self, from: Data(json.utf8))
        #expect(album.tracklist == .unknown)
        #expect(album.songs.map(\.state) == [.inReview, .unknown])
        #expect(album.offer == .none)
    }

    @Test func aRefusedPressGivesTheButtonBack() async {
        let model = AlbumSongsModel()
        await model.load { Self.album([.have, .missing]) }
        await #expect(throws: APIError.self) {
            try await model.get { _ in
                #expect(model.offer == .getting(SongsOnTheWay(done: 0, of: 1), progress: 0))
                throw APIError.server(status: 403, code: "quota", message: "You've had 5 new albums today.")
            }
        }
        #expect(model.offer == .get(1))
    }

    @Test func thePageLooksAgainOnlyWhileSomethingHappens() async {
        let model = AlbumSongsModel()
        await model.load { throw APIError.server(status: 404, code: APIError.outdatedServer, message: "") }
        #expect(model.owned == nil)
        #expect(model.nextLook == nil)
        await model.load { Self.album([.have], tracklist: .looking) }
        #expect(model.nextLook != nil)
        await model.load { Self.album([.have, .waiting], getting: SongsOnTheWay(done: 0, of: 1)) }
        #expect(model.nextLook != nil)
        await model.load { Self.album([.have, .notFound]) }
        #expect(model.nextLook == nil)
    }
}
