import Foundation

// Library health on the phone: albums held twice, tags and covers to fix, what the library
// takes on disk, and the ListenBrainz link (web: library-health-panel.tsx, library-tags-panel.tsx,
// storage-panel.tsx, listenbrainz-link.tsx). Snake_case on the wire, `unknown` enum cases.

enum HealthKind: String, Decodable, Sendable {
    case splitAlbum = "split-album", duplicateTracks = "duplicate-tracks", mixedAlbum = "mixed-album"
    case duplicateAlbum = "duplicate-album", mixedQuality = "mixed-quality", unknown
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
    @Lossy var folders: [String]
    var files: Int
    var album: String?
    var albumArtist: String?
    @Lossy var copies: [HealthCopy]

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
struct LibraryHealthReport: Decodable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    @Lossy var findings: [HealthFinding]
    var trashDays: Int
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?

    var duplicates: [HealthFinding] { findings.filter { $0.kind == .duplicateAlbum } }
    var mixedQuality: [HealthFinding] { findings.filter { $0.kind == .mixedQuality } }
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
    @Lossy var changes: [TagChange]
}

struct LibraryTags: Decodable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    @Lossy var findings: [TagFinding]
    var unmatched: Int
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?
}

/// A check the server runs in the background: a request answers at once with the last result,
/// and `library` comes over the events stream when a newer one is ready.
protocol BackgroundCheck {
    var checking: Bool? { get }
    var checkedAt: Int64? { get }
    /// Why the last check failed; what's shown is from the one before, if any.
    var error: String? { get }
    var progress: CheckProgress? { get }
}

extension BackgroundCheck {
    /// Nothing checked yet, and the first check is still running.
    var firstCheckRunning: Bool { checkedAt == nil && checking == true }
}

/// How far a running check has got: `done` of `total` albums or tracks.
struct CheckProgress: Codable, Sendable, Equatable {
    var done: Int
    var total: Int
    var fraction: Double { total > 0 ? min(1, max(0, Double(done) / Double(total))) : 0 }
}

// MARK: - Split albums

/// An album-level tag the Split albums check compares.
enum AlbumTag: String, Decodable, Sendable {
    case album, albumArtist = "album-artist", albumArtistSort = "album-artist-sort", date
    case releaseDate = "release-date", originalDate = "original-date", year, releaseId = "release-id"
    case releaseGroupId = "release-group-id", releaseArtistId = "release-artist-id", releaseType = "release-type"
    case version, label, catalog, discTotal = "disc-total", advisory, unknown
    init(from decoder: any Decoder) throws {
        self = AlbumTag(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    var label: String {
        switch self {
        case .album: "Album"
        case .albumArtist: "Album artist"
        case .albumArtistSort: "Album artist sort"
        case .date: "Date"
        case .releaseDate: "Release date"
        case .originalDate: "Original date"
        case .year: "Year"
        case .releaseId: "Release id"
        case .releaseGroupId: "Release group id"
        case .releaseArtistId: "Album artist id"
        case .releaseType: "Release type"
        case .version: "Edition"
        case .label: "Label"
        case .catalog: "Catalogue number"
        case .discTotal: "Discs"
        case .advisory: "Explicit"
        case .unknown: "Other"
        }
    }
}

enum SplitBlocked: String, Decodable, Sendable {
    case otherAlbum = "other-album", copies, tooBig = "too-big", unknown
    init(from decoder: any Decoder) throws {
        self = SplitBlocked(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    var reason: String {
        switch self {
        case .otherAlbum: "Another album's tracks are in here. Library check sorts it."
        case .copies: "Some tracks are here twice. Duplicates sorts it."
        case .tooBig: "Too many tracks to fix at once."
        case .unknown: "Can't be fixed here."
        }
    }
}

struct SplitTagChange: Decodable, Sendable, Equatable, Identifiable {
    var tag: AlbumTag
    var from: [String]
    var to: [String]
    var id: String { tag.rawValue }
}

struct SplitFileChange: Decodable, Sendable, Equatable, Identifiable {
    var file: String
    @Lossy var changes: [SplitTagChange]
    var id: String { file }
    var name: String { file.split(separator: "/").last.map(String.init) ?? file }
}

struct SplitFinding: Decodable, Sendable, Equatable, Identifiable, Hashable {
    var id: String
    var artist: String
    var album: String
    var folders: [String]
    var tracks: Int
    var pieces: Int
    @Lossy var differs: [AlbumTag]
    var blocked: SplitBlocked?
    @Lossy var changes: [SplitFileChange]

    static func == (a: Self, b: Self) -> Bool { a.id == b.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
    var differsText: String { differs.map(\.label).joined(separator: ", ") }
}

struct LibrarySplits: Decodable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    var tracks: Int
    @Lossy var findings: [SplitFinding]
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?
}

struct SplitFixed: Decodable, Sendable, Equatable {
    var retagged: Int
    var batch: String
    var backup: String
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
    @Lossy var people: [PersonStorage]
    @Lossy var biggest: [AlbumSize]
    var measuredAt: Int64
}

/// An album nobody has played (`GET /library/unplayed`).
struct UnplayedAlbum: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var folder: String
    var artist: String
    var album: String
    var bytes: Int64
    var addedAt: Int64?
    var cover: String?
    var owner: String?
}

struct UnplayedAlbums: Decodable, Sendable, Equatable {
    /// One album this app can't read is left out instead of failing the screen.
    @Lossy var albums: [UnplayedAlbum]
    var measuredAt: Int64?
}

struct UnplayedRemoved: Decodable, Sendable, Equatable {
    var batch: String
}

struct ListenBrainzAccount: Decodable, Sendable, Equatable {
    var username: String?
}

private struct IdBody: Encodable, Sendable { var id: String }
private struct ConfirmBody: Encodable, Sendable { var id: String; var confirm: Bool }
private struct TokenBody: Encodable, Sendable { var token: String }

extension DeluneAPI {
    /// Library checks answer from the server's last result, but a first check may take a while:
    /// these get the slow allowance.
    private func slow<T: Decodable & Sendable>(_ method: String, _ path: String, body: Data? = nil) async throws -> T {
        let (_, data) = try await exchange(method, path, query: [], body: body, slow: true)
        do { return try APIClient.decoder.decode(T.self, from: data) } catch { throw APIError.from(error) }
    }

    /// `again`: start a fresh check now, instead of when the last one is old.
    func libraryHealth(again: Bool = false) async throws -> LibraryHealthReport {
        try await slow(again ? "POST" : "GET", again ? "/library/health/check" : "/library/health")
    }

    func fixHealth(_ id: String) async throws -> HealthFixed {
        try await send("POST", "/library/health/fix", body: IdBody(id: id))
    }

    func libraryTags(again: Bool = false) async throws -> LibraryTags {
        try await slow(again ? "POST" : "GET", again ? "/library/tags/check" : "/library/tags")
    }

    func librarySplits(again: Bool = false) async throws -> LibrarySplits {
        try await slow(again ? "POST" : "GET", again ? "/library/splits/check" : "/library/splits")
    }

    /// Admins only: rewrites the tracks' album tags exactly as the dry run showed.
    func fixSplit(_ id: String) async throws -> SplitFixed {
        try await send("POST", "/library/splits/fix", body: ConfirmBody(id: id, confirm: true))
    }

    func fixTags(_ id: String) async throws -> TagFixed {
        try await send("POST", "/library/tags/fix", body: IdBody(id: id))
    }

    /// A first measure walks the whole library.
    func libraryStorage() async throws -> LibraryStorage { try await slow("GET", "/library/storage") }

    func unplayedAlbums() async throws -> UnplayedAlbums { try await slow("GET", "/library/unplayed") }

    /// Moves the album to the library's trash; the batch puts it back.
    func removeUnplayed(_ id: String) async throws -> UnplayedRemoved {
        try await send("DELETE", "/library/unplayed/\(Self.pathPart(id))")
    }

    func undoUnplayed(_ batch: String) async throws -> TrashRestored {
        try await send("POST", "/library/unplayed/undo/\(Self.pathPart(batch))")
    }

    private static func pathPart(_ id: String) -> String {
        id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? id
    }

    func listenBrainz() async throws -> ListenBrainzAccount { try await get("/session/listenbrainz") }

    func linkListenBrainz(_ token: String) async throws -> ListenBrainzAccount {
        try await send("PUT", "/session/listenbrainz", body: TokenBody(token: token))
    }

    func unlinkListenBrainz() async throws -> ListenBrainzAccount { try await send("DELETE", "/session/listenbrainz") }
}
