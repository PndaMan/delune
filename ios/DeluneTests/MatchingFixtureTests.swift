import Foundation
import Testing

@testable import Delune

/// The shared table every matcher agrees on (fixtures/matching/tracks.json): the server's, the
/// web's `ownership` and `LibraryCopy.missing` here. Regenerate with `bun scripts/matching-fixtures.ts`.
@Suite struct MatchingFixtureTests {
    struct TrackCase: Decodable {
        var id: String; var library: String; var file: String; var owned: Bool
        /// The library album when it isn't the table's (a compilation).
        var artist: String?; var album: String?
    }
    struct FolderCase: Decodable { var id: String; var library: [String]; var files: [String]; var missing: [String] }
    struct Table: Decodable { var artist: String; var album: String; var cases: [TrackCase]; var folders: [FolderCase] }

    static let table: Table = {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appending(path: "../../fixtures/matching/tracks.json")
        // A table that can't be read fails every case below rather than passing none.
        guard let data = try? Data(contentsOf: url), let table = try? JSONDecoder().decode(Table.self, from: data)
        else { return Table(artist: "", album: "", cases: [], folders: []) }
        return table
    }()

    private func holding(_ titles: [String], artist: String? = nil, album: String? = nil) -> LibraryHolding {
        LibraryHolding(state: "in-library", album: album ?? Self.table.album, artist: artist ?? Self.table.artist,
                       tracks: titles.enumerated().map { LibraryTrack(title: $1, track: $0 + 1, disc: nil) })
    }

    private func file(_ name: String) -> CandidateFile {
        CandidateFile(path: "Velvet Harbor\\Glass Hours\\\(name)", name: name, size: 1, audio: true)
    }

    @Test func theTableIsThere() {
        #expect(Self.table.cases.count > 1000)
        #expect(!Self.table.folders.isEmpty)
    }

    @Test func aSharedFileAgainstALibrarySong() {
        var wrong: [String] = []
        for c in Self.table.cases where !c.file.hasSuffix(".jpg") {
            let missing = LibraryCopy.missing([file(c.file)], in: holding([c.library], artist: c.artist, album: c.album))
            if missing.isEmpty != c.owned { wrong.append("\(c.id): \(c.file) against \(c.library)") }
        }
        #expect(wrong.isEmpty, "\(wrong.count) wrong: \(wrong.prefix(20).joined(separator: "; "))")
    }

    @Test func aFolderAgainstALibraryAlbum() {
        for c in Self.table.folders {
            let missing = LibraryCopy.missing(c.files.map(file), in: holding(c.library)).map(\.name)
            #expect(missing.sorted() == c.missing.sorted(), "\(c.id)")
        }
    }
}
