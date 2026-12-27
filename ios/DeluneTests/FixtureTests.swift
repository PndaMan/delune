import Foundation
import Testing

@testable import Delune

/// What the server sends the library screens, written by the server's own test
/// (`the_library_screens_answers_match_the_iphone_fixtures`, which fails when the shape moves),
/// decoded with the app's models. A shape the app can't read fails here, not on someone's phone.
@Suite struct FixtureTests {
    private static let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appending(path: "Fixtures")

    private func decode<T: Decodable>(_ type: T.Type, _ name: String) throws -> T {
        let data = try Data(contentsOf: Self.folder.appending(path: name))
        return try APIClient.decoder.decode(T.self, from: data)
    }

    /// Settings → Integrations: the login never comes back, only that one is saved.
    @Test func integrationsRead() throws {
        let list = try decode([Integration].self, "integrations.json")
        #expect(list.map(\.provider) == ["deezer", "qobuz", "tidal", "youtube-music"])
        let deezer = try #require(list.first)
        #expect(deezer.credentialSet && deezer.inUse && deezer.position == 1)
        #expect(IntegrationText.state(deezer).hasPrefix("Connected as "))
        #expect(list.first { $0.provider == "tidal" }?.credentialKind == "sign-in")
        #expect(list.first { $0.provider == "youtube-music" }?.credentialKind == "lines")
    }

    @Test func duplicatesRead() throws {
        let health = try decode(LibraryHealthReport.self, "library-health.json")
        #expect(health.checkedAt != nil)
        #expect(!health.firstCheckRunning)
        let kidA = try #require(health.duplicates.first)
        #expect(kidA.title == "Kid A")
        #expect(kidA.copies.count == 2)
        #expect(kidA.copies.allSatisfy { $0.tracks == 2 })

        #expect(health.partial.isEmpty)
    }

    @Test func theLightsRead() throws {
        let checks = try decode(LibraryChecks.self, "library-checks.json")
        #expect(checks.lights.count == 4)
        #expect(!checks.checking)
        #expect(checks.duplicates?.found == 1)
        #expect(checks.duplicates?.checkedAt != nil)
        #expect(checks.tags?.error != nil, "the server's test has no Deezer to ask")
        #expect(checks.fixable.count == 2)
        #expect(checks.libraryBytes != nil)
    }

    @Test func tagsAndCoversRead() throws {
        let tags = try decode(LibraryTags.self, "library-tags.json")
        #expect(tags.checkedAt != nil)
        #expect(tags.albums > 0)
    }

    @Test func splitAlbumsRead() throws {
        let splits = try decode(LibrarySplits.self, "library-splits.json")
        let found = try #require(splits.findings.first { $0.album == "Wish You Were Here 50 [Explicit]" })
        #expect(found.pieces == 3)
        #expect(found.differs.contains(.releaseId))
        #expect(!found.changes.isEmpty)
        #expect(found.spellings.isEmpty)
        // Spelt two ways: no fix of its own shown, one per name.
        let spelt = try #require(splits.findings.first { !$0.spellings.isEmpty })
        #expect(spelt.spellings.count == 2)
        #expect(spelt.changes.isEmpty)
        #expect(spelt.plans.map(\.spelling) == spelt.spellings)
        #expect(spelt.plans.allSatisfy { $0.into != nil && !$0.changes.isEmpty })
        // Its title names both until one is picked, then the one picked.
        #expect(spelt.title(picked: nil) == spelt.album)
        #expect(spelt.spellings.allSatisfy { spelt.album.contains($0) })
        for name in spelt.spellings { #expect(spelt.title(picked: name) == name) }
    }

    @Test func storageReads() throws {
        let storage = try decode(LibraryStorage.self, "library-storage.json")
        #expect(!storage.people.isEmpty)
        #expect(storage.libraryBytes != nil, "an admin sees the totals")
    }

    @Test func theServersCommitIsOptional() throws {
        let older = try APIClient.decoder.decode(Health.self, from: Data(#"{"name":"delune","version":"0.3.0","status":"ok"}"#.utf8))
        #expect(Format.version(older.version, commit: older.commit) == "0.3.0")
        let json = #"{"checked_at":1,"version":"0.3.0","commit":"564744c5af0c37d1258c48e2e49f4a2c22b7ab6d","checks":[]}"#
        let newer = try APIClient.decoder.decode(Diagnostics.self, from: Data(json.utf8))
        #expect(Format.version(newer.version, commit: newer.commit) == "0.3.0 (564744c)")
    }

    /// One finding a newer server shapes differently leaves that finding out, not the screen.
    @Test func oneUnreadableFindingDoesntSinkTheList() throws {
        let json = """
        {"albums": 2, "tracks": 3, "findings": [
          {"id": "a", "key": "k", "kind": "duplicate-album", "folders": ["A/B"], "files": 2,
           "copies": [{"folder": "A/B", "quality": null, "quality_label": null, "tracks": 2, "bytes": 10}]},
          {"id": "b", "kind": "something-new"}
        ], "trash_days": 30, "checking": false, "checked_at": 1}
        """
        let health = try APIClient.decoder.decode(LibraryHealthReport.self, from: Data(json.utf8))
        #expect(health.findings.map(\.id) == ["a"])

        let noList = try APIClient.decoder.decode(LibraryTags.self, from: Data(#"{"albums": 0, "unmatched": 0}"#.utf8))
        #expect(noList.findings.isEmpty)
    }
}
