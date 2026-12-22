import Foundation
import Testing

@testable import Delune

/// Never played and notification settings read what an older or partial server sends instead of
/// failing the whole screen.
@Suite struct TolerantSettingsTests {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try APIClient.decoder.decode(T.self, from: Data(json.utf8))
    }

    @Test func unplayedSkipsAnAlbumItCantRead() throws {
        let unplayed = try decode(UnplayedAlbums.self, """
        {"albums":[
          {"id":"u1","folder":"Prince/Sign","artist":"Prince","album":"Sign o' the Times","bytes":2900000000},
          {"id":2,"folder":null}
         ],"measured_at":1765972800}
        """)
        #expect(unplayed.albums.map(\.id) == ["u1"])
    }

    @Test func unplayedWithNothingInItIsEmpty() throws {
        #expect(try decode(UnplayedAlbums.self, "{}").albums.isEmpty)
        #expect(try decode(UnplayedAlbums.self, #"{"albums":null}"#).albums.isEmpty)
    }

    @Test func alertSettingsWithoutMutedMuteNothing() throws {
        let settings = try decode(AlertSettings.self, #"{"ntfy":"https://ntfy.sh/x","discord":null}"#)
        #expect(settings.muted.isEmpty)
        #expect(settings.ntfy == "https://ntfy.sh/x")
    }
}
