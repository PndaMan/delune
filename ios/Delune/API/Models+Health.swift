import Foundation

// Library health on the phone: albums held twice, tags and covers to fix, what the library
// takes on disk, and the ListenBrainz link (web: library-health-panel.tsx, library-tags-panel.tsx,
// storage-panel.tsx, listenbrainz-link.tsx). Snake_case on the wire, `unknown` enum cases.

enum HealthKind: String, Decodable, Sendable {
    case splitAlbum = "split-album", duplicateTracks = "duplicate-tracks", mixedAlbum = "mixed-album"
    case duplicateAlbum = "duplicate-album", unknown
    init(from decoder: any Decoder) throws {
        self = HealthKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// One copy of an album the library holds twice.
struct HealthCopy: Decodable, Sendable, Equatable, Identifiable {
    var folder: String
    var quality: Quality?
    var qualityLabel: String?
    var tracks: Int
    var bytes: Int64
    var id: String { folder }
    var tier: QualityTier { QualityTier(quality) }
}

struct HealthFinding: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var key: String
    var kind: HealthKind
    var folders: [String]
    var files: Int
    var album: String?
    var albumArtist: String?
    var copies: [HealthCopy]

    /// "Radiohead/Kid A (2000)" → ("Radiohead", "Kid A").
    private var fromFolder: (artist: String, album: String) {
        let parts = (folders.first ?? "").split(separator: "/", maxSplits: 1).map(String.init)
        let album = (parts.count > 1 ? parts[1] : parts.first ?? "")
            .replacingOccurrences(of: #"\s*[\(\[]\d{4}[\)\]]$"#, with: "", options: .regularExpression)
        return (parts.first ?? "", album)
    }

    var title: String { album ?? fromFolder.album }
    var artist: String { albumArtist ?? fromFolder.artist }
    /// What removing the other copies frees.
    var freed: Int64 { copies.dropFirst().reduce(0) { $0 + $1.bytes } }
}

/// `GET /library/health`, the parts the phone shows.
struct LibraryHealthReport: Decodable, Sendable, Equatable {
    var albums: Int
    var findings: [HealthFinding]
    var trashDays: Int

    var duplicates: [HealthFinding] { findings.filter { $0.kind == .duplicateAlbum } }
}

struct HealthFixed: Decodable, Sendable, Equatable {
    var moved: Int
    var trashed: Int
    var retagged: Int
    var batch: String
}

enum CoverProblem: String, Decodable, Sendable {
    case missing, small, unknown
    init(from decoder: any Decoder) throws {
        self = CoverProblem(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum TagField: String, Decodable, Sendable {
    case year, albumArtist = "album-artist", title, unknown
    init(from decoder: any Decoder) throws {
        self = TagField(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    var label: String {
        switch self {
        case .year: "Year"
        case .albumArtist: "Album artist"
        case .title, .unknown: ""
        }
    }
}

struct TagChange: Decodable, Sendable, Equatable, Identifiable {
    var field: TagField
    var file: String?
    var from: String?
    var to: String
    var id: String { "\(field.rawValue):\(file ?? "")" }
}

struct TagFinding: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var folder: String
    var artist: String
    var album: String
    var coverProblem: CoverProblem?
    var cover: String?
    var changes: [TagChange]
}

struct LibraryTags: Decodable, Sendable, Equatable {
    var albums: Int
    var findings: [TagFinding]
    var unmatched: Int
}

struct TagFixed: Decodable, Sendable, Equatable {
    var retagged: Int
    var cover: Bool
    var batch: String
}

struct PersonStorage: Decodable, Sendable, Equatable, Identifiable {
    var username: String
    var bytes: Int64
    var albums: Int
    var id: String { username }
}

struct AlbumSize: Decodable, Sendable, Equatable, Identifiable {
    var folder: String
    var artist: String
    var album: String
    var bytes: Int64
    var id: String { folder }
}

struct LibraryStorage: Decodable, Sendable, Equatable {
    var libraryBytes: Int64?
    var diskBytes: Int64?
    var diskFreeBytes: Int64?
    var people: [PersonStorage]
    var biggest: [AlbumSize]
    var measuredAt: Int64
}

struct ListenBrainzAccount: Decodable, Sendable, Equatable {
    var username: String?
}

private struct IdBody: Encodable, Sendable { var id: String }
private struct TokenBody: Encodable, Sendable { var token: String }

extension DeluneAPI {
    func libraryHealth() async throws -> LibraryHealthReport { try await get("/library/health") }

    func fixHealth(_ id: String) async throws -> HealthFixed {
        try await send("POST", "/library/health/fix", body: IdBody(id: id))
    }

    func libraryTags() async throws -> LibraryTags { try await get("/library/tags") }

    func fixTags(_ id: String) async throws -> TagFixed {
        try await send("POST", "/library/tags/fix", body: IdBody(id: id))
    }

    func libraryStorage() async throws -> LibraryStorage { try await get("/library/storage") }

    func listenBrainz() async throws -> ListenBrainzAccount { try await get("/session/listenbrainz") }

    func linkListenBrainz(_ token: String) async throws -> ListenBrainzAccount {
        try await send("PUT", "/session/listenbrainz", body: TokenBody(token: token))
    }

    func unlinkListenBrainz() async throws -> ListenBrainzAccount { try await send("DELETE", "/session/listenbrainz") }
}
