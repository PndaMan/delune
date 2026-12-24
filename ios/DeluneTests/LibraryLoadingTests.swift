import Foundation
import Testing

@testable import Delune

/// The library's screens never sit on loading: a check that's running says how far it has got, a
/// failed one says why, and an album row opens that album.
@Suite struct LibraryLoadingTests {
    private func tags(_ json: String) throws -> LibraryTags {
        try APIClient.decoder.decode(LibraryTags.self, from: Data(json.utf8))
    }

    @Test func loadingOnlyLastsUntilTheFirstAnswer() throws {
        #expect(CheckPhase.of(LibraryTags?.none, error: nil) == .loading)
        #expect(CheckPhase.of(LibraryTags?.none, error: "Can't reach your server.") == .failed("Can't reach your server."))
    }

    @Test func aFirstCheckShowsHowFarItHasGot() throws {
        let running = try tags(#"{"albums": 0, "unmatched": 0, "findings": [], "checking": true, "progress": {"done": 1200, "total": 5000}}"#)
        #expect(CheckPhase.of(running, error: nil) == .checking(CheckProgress(done: 1200, total: 5000)))
        #expect(running.progress?.fraction == 0.24)
    }

    @Test func aFailedFirstCheckSaysWhyWithTryAgain() throws {
        let failed = try tags(#"{"albums": 0, "unmatched": 0, "findings": [], "checking": false, "error": "Can't read the music folder."}"#)
        #expect(CheckPhase.of(failed, error: nil) == .failed("Can't read the music folder."))
    }

    @Test func aFailedLaterCheckKeepsTheLastResults() throws {
        let older = try tags(#"{"albums": 3, "unmatched": 0, "findings": [], "checking": false, "checked_at": 10, "error": "The check took too long."}"#)
        #expect(CheckPhase.of(older, error: nil) == .ready(failed: "The check took too long."))
        let checkingAgain = try tags(#"{"albums": 3, "unmatched": 0, "findings": [], "checking": true, "checked_at": 10}"#)
        #expect(CheckPhase.of(checkingAgain, error: nil) == .ready(failed: nil), "the last results while it checks again")
    }

    @Test func anOlderServerWithoutTheNewFieldsStillReads() throws {
        let old = try tags(#"{"albums": 3, "unmatched": 0, "findings": []}"#)
        #expect(CheckPhase.of(old, error: nil) == .ready(failed: nil))
    }

    #if canImport(SwiftUI)
    @Test func theHubCountsOnlyAFinishedCheck() throws {
        let running = try tags(#"{"albums": 0, "unmatched": 0, "findings": [], "checking": true}"#)
        #expect(LibraryHubSettings.count(running) { $0.findings.count } == nil)
        let done = try tags(#"{"albums": 1, "unmatched": 0, "findings": [], "checking": false, "checked_at": 1}"#)
        #expect(LibraryHubSettings.count(done) { $0.findings.count } == "0")
    }
    #endif

    // MARK: - Album rows

    private func album(_ route: SearchRoute) -> AlbumHit? {
        if case .album(let hit) = route { return hit }
        return nil
    }

    @Test func everyKindOfRowOpensItsAlbum() throws {
        let decode = APIClient.decoder
        let duplicate = try decode.decode(HealthFinding.self, from: Data(#"""
        {"id": "a", "key": "k", "kind": "duplicate-album", "folders": ["Radiohead/Kid A (2000)", "Radiohead/Kid A"],
         "files": 2, "copies": []}
        """#.utf8))
        #expect(album(duplicate.albumRoute).map { [$0.artist, $0.title] } == ["Radiohead", "Kid A"], "from the folder")

        let mixed = try decode.decode(HealthFinding.self, from: Data(#"""
        {"id": "m", "key": "k", "kind": "mixed-quality", "folders": ["Mitski/2016 - Puberty 2"], "files": 1,
         "album": "Puberty 2", "album_artist": "Mitski", "copies": []}
        """#.utf8))
        #expect(album(mixed.albumRoute).map { [$0.artist, $0.title] } == ["Mitski", "Puberty 2"])

        let tagged = try decode.decode(TagFinding.self, from: Data(#"""
        {"id": "t", "folder": "Burial/Untrue", "artist": "Burial", "album": "Untrue", "cover": null,
         "cover_problem": null, "changes": []}
        """#.utf8))
        #expect(album(tagged.albumRoute).map { [$0.artist, $0.title] } == ["Burial", "Untrue"])

        let unplayed = try decode.decode(UnplayedAlbum.self, from: Data(#"""
        {"id": "u", "folder": "Four Tet/Rounds", "artist": "Four Tet", "album": "Rounds", "bytes": 10}
        """#.utf8))
        #expect(album(unplayed.albumRoute).map { [$0.artist, $0.title] } == ["Four Tet", "Rounds"])

        let biggest = try decode.decode(AlbumSize.self, from: Data(#"""
        {"folder": "Pink Floyd/Animals", "artist": "Pink Floyd", "album": "Animals", "bytes": 10}
        """#.utf8))
        #expect(album(biggest.albumRoute).map { [$0.artist, $0.title] } == ["Pink Floyd", "Animals"])

        let checked = try decode.decode(HealthFinding.self, from: Data(#"""
        {"id": "c", "key": "k", "kind": "duplicate-tracks", "folders": ["Björk/Homogenic"], "duplicates": [], "files": 3,
         "retag": 3, "strays": []}
        """#.utf8))
        #expect(album(checked.albumRoute).map { [$0.artist, $0.title] } == ["Björk", "Homogenic"])

        let named = try decode.decode(HealthFinding.self, from: Data(#"""
        {"id": "c", "key": "k", "kind": "duplicate-album", "folders": ["Various/OST"], "duplicates": [], "files": 3,
         "album": "Drive", "album_artist": "Cliff Martinez", "retag": 3, "strays": []}
        """#.utf8))
        #expect(album(named.albumRoute).map { [$0.artist, $0.title] } == ["Cliff Martinez", "Drive"], "the tags win")
    }

    @Test func theFixturesRowsOpenTheirAlbums() throws {
        let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appending(path: "Fixtures")
        let splits = try APIClient.decoder.decode(
            LibrarySplits.self, from: Data(contentsOf: folder.appending(path: "library-splits.json")))
        let found = try #require(splits.findings.first)
        #expect(album(found.albumRoute)?.title == "Wish You Were Here 50 [Explicit]")
        let storage = try APIClient.decoder.decode(
            LibraryStorage.self, from: Data(contentsOf: folder.appending(path: "library-storage.json")))
        #expect(storage.biggest.allSatisfy { album($0.albumRoute)?.title == $0.album })
    }
}
