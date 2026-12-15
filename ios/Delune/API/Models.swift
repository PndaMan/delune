import Foundation

// Mirrors of delune-core's API types (crates/delune-core/src/api.rs, web/src/lib/api.generated.ts).
// Keys are snake_case on the wire; the decoder converts them. Enums carry an `unknown` case so a
// newer server never breaks decoding.

// MARK: - Session

struct Health: Codable, Sendable, Equatable {
    var name: String
    var version: String
    var status: String
}

enum AuthMode: String, Codable, Sendable {
    case navidrome, open, unknown
    init(from decoder: any Decoder) throws {
        self = AuthMode(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct Permissions: Codable, Sendable, Equatable {
    var search: Bool
    var download: Bool
    var skipApproval: Bool
    var manage: Bool
    var request: Bool
}

struct Me: Codable, Sendable, Equatable {
    var username: String
    var admin: Bool
    var permissions: Permissions
    var canImport: Bool
    var mode: AuthMode
    var avatar: Int?
    /// Only present when signing in with `token: true`.
    var token: String?
}

struct LoginRequest: Encodable, Sendable {
    var username: String
    var password: String
    var token: Bool = true
}

struct PairRequest: Encodable, Sendable {
    var code: String
    var device: String?
}

struct ServerError: Codable, Sendable, Equatable {
    var code: String
    var message: String
}

// MARK: - Search

enum Classification: Decodable, Sendable, Equatable {
    case empty
    case text(query: String)
    case link(provider: String, entity: String, id: String)
    case shortLink(provider: String)
    case unknown

    private enum Keys: String, CodingKey { case kind, query, provider, entity, id }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "empty": self = .empty
        case "text": self = .text(query: try c.decode(String.self, forKey: .query))
        case "link":
            self = .link(
                provider: try c.decode(String.self, forKey: .provider),
                entity: try c.decode(String.self, forKey: .entity),
                id: try c.decode(String.self, forKey: .id))
        case "short-link": self = .shortLink(provider: try c.decode(String.self, forKey: .provider))
        default: self = .unknown
        }
    }

    var isLink: Bool {
        switch self {
        case .link, .shortLink: true
        default: false
        }
    }
}

enum Codec: String, Codable, Sendable {
    case flac, alac, wav, aiff, mp3, aac, opus, vorbis, unknown
    init(from decoder: any Decoder) throws {
        self = Codec(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
    var isLossless: Bool { [.flac, .alac, .wav, .aiff].contains(self) }
}

struct Quality: Codable, Sendable, Equatable, Hashable {
    var codec: Codec
    var bitDepth: Int?
    var sampleRate: Int?
    var bitrateKbps: Int?
    var vbr: Bool
}

enum QualityTier: Int, Sendable, Comparable {
    case unknown, lossy, lossless, hiRes
    static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }

    init(_ quality: Quality?) {
        guard let quality else { self = .unknown; return }
        guard quality.codec.isLossless else { self = .lossy; return }
        self = (quality.bitDepth ?? 16) > 16 || (quality.sampleRate ?? 44_100) > 48_000 ? .hiRes : .lossless
    }
}

struct CandidateFile: Codable, Sendable, Equatable, Hashable {
    var path: String
    var name: String
    var size: Int64
    var audio: Bool
    var quality: Quality?
    var qualityLabel: String?
    var durationSecs: Double?
}

struct PeerHistory: Codable, Sendable, Equatable, Hashable {
    var filesDone: Int
    var filesFailed: Int
    var bytes: Int64
    var averageSpeed: Double
    var lastSeen: Int64
}

struct Candidate: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var username: String
    var folder: String
    var title: String
    var parent: String?
    var files: [CandidateFile]
    var audioFiles: Int
    var totalBytes: Int64
    var durationSecs: Double?
    var quality: Quality?
    var qualityLabel: String?
    var qualityRank: Int
    var mixedQuality: Bool
    var hasCover: Bool
    var freeSlot: Bool
    var avgSpeed: Double
    var queueLength: Int
    var peer: PeerHistory?

    var tier: QualityTier { QualityTier(quality) }
    var audio: [CandidateFile] { files.filter(\.audio) }
}

struct ResolvedTrack: Codable, Sendable, Equatable, Hashable {
    var title: String
    var artist: String?
    var album: String?
    var durationSecs: Double?
}

struct ResolvedLink: Codable, Sendable, Equatable {
    var provider: String
    var kind: String
    var title: String
    var artist: String?
    var album: String?
    var year: Int?
    var tracks: [ResolvedTrack]
    var query: String

    var isPlaylist: Bool { kind == "playlist" }
}

enum SearchEvent: Decodable, Sendable {
    case resolved(ResolvedLink)
    case started(query: String, timeoutSecs: Int)
    case candidates([Candidate])
    case finished(peers: Int, candidates: Int)
    case failed(ServerError)
    case unknown

    private enum Keys: String, CodingKey { case type, link, query, timeoutSecs, items, peers, candidates, error }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .type) {
        case "resolved": self = .resolved(try c.decode(ResolvedLink.self, forKey: .link))
        case "started":
            self = .started(
                query: try c.decode(String.self, forKey: .query),
                timeoutSecs: try c.decodeIfPresent(Int.self, forKey: .timeoutSecs) ?? 20)
        case "candidates": self = .candidates(try c.decode([Candidate].self, forKey: .items))
        case "finished":
            self = .finished(
                peers: try c.decodeIfPresent(Int.self, forKey: .peers) ?? 0,
                candidates: try c.decodeIfPresent(Int.self, forKey: .candidates) ?? 0)
        case "failed": self = .failed(try c.decode(ServerError.self, forKey: .error))
        default: self = .unknown
        }
    }
}

/// Artwork for a release (`GET /api/v1/artwork`). URLs are server-relative.
struct Artwork: Codable, Sendable, Equatable {
    var artist: String
    var album: String
    var thumb: String
    var cover: String
}

// MARK: - Deezer catalogue (`/api/v1/music/*`)

struct ArtistHit: Codable, Sendable, Equatable, Hashable {
    var name: String
    var picture: String?
    var listeners: Int?
}

struct AlbumHit: Codable, Sendable, Equatable, Hashable, Identifiable {
    var title: String
    var artist: String
    var year: Int?
    var cover: String?
    var trackCount: Int?
    var id: String { "\(artist)\u{1F}\(title)" }
}

struct MusicSearch: Codable, Sendable, Equatable {
    var artists: [ArtistHit]
    var albums: [AlbumHit]
}

struct AlbumTrack: Codable, Sendable, Equatable, Hashable {
    var position: Int
    var title: String
    var artist: String?
    var durationSecs: Double?
}

struct LibraryMatch: Codable, Sendable, Equatable {
    var state: String
    var qualityLabel: String?
    var inLibrary: Bool { state == "in-library" }
}

struct AlbumInfo: Codable, Sendable, Equatable {
    var title: String
    var artist: String?
    var year: Int?
    var cover: String?
    var tracks: [AlbumTrack]
    var inLibrary: LibraryMatch?
}

// MARK: - Downloads

enum JobStatus: String, Codable, Sendable {
    case queued, downloading, ready, failed, cancelled, imported, unknown
    init(from decoder: any Decoder) throws {
        self = JobStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum FileStatus: String, Codable, Sendable {
    case waiting, connecting, queued, starting, transferring, done, failed, cancelled, unknown
    init(from decoder: any Decoder) throws {
        self = FileStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum ReviewState: String, Codable, Sendable {
    case waiting, checking, ready, failed, unknown
    init(from decoder: any Decoder) throws {
        self = ReviewState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct JobFile: Codable, Sendable, Equatable, Hashable {
    var path: String
    var name: String
    var size: Int64
    var status: FileStatus
    var bytes: Int64
    var placeInQueue: Int?
    var error: String?
}

struct DownloadJob: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var username: String
    var folder: String
    var title: String
    var parent: String?
    var createdAt: Int64
    var status: JobStatus
    var files: [JobFile]
    var bytes: Int64
    var totalBytes: Int64
    var review: ReviewState
    var requestedBy: String?
    var importedTo: String?
    var importedAt: Int64?
    var priority: Int?
    var waitingForSlot: Int?
    var error: String?

    var progress: Double { totalBytes > 0 ? min(1, Double(bytes) / Double(totalBytes)) : 0 }
    var isRunning: Bool { status == .queued || status == .downloading }
    var isStopped: Bool { status == .failed || status == .cancelled }
}

struct RequestedFile: Codable, Sendable, Equatable {
    var path: String
    var size: Int64
}

struct DownloadJobRequest: Codable, Sendable, Equatable {
    var username: String
    var folder: String
    var title: String
    var parent: String?
    var files: [RequestedFile]

    init(candidate: Candidate, files: [CandidateFile]? = nil) {
        username = candidate.username
        folder = candidate.folder
        title = candidate.title
        parent = candidate.parent
        // Audio plus artwork, cue sheets and logs: everything a review might need.
        self.files = (files ?? candidate.files).map { RequestedFile(path: $0.path, size: $0.size) }
    }
}

struct NewRequest: Encodable, Sendable {
    var title: String
    var artist: String?
    var query: String
    var link: String?
    var download: DownloadJobRequest?
    var qualityLabel: String?
    var note: String?
}

// MARK: - Review

struct ReviewTrack: Codable, Sendable, Equatable, Hashable {
    var file: String
    var destination: String
    var title: String
    var artist: String
    var track: Int
    var disc: Int
    var quality: Quality?
    var qualityLabel: String?
    var durationSecs: Double?
    var cutoffHz: Int?
    var suspectTranscode: Bool
    var problem: String?
    var replaces: String?
    var skipped: Bool
}

struct ReviewReport: Codable, Sendable, Equatable {
    var albumArtist: String
    var album: String
    var year: Int?
    var tracks: [ReviewTrack]
    var cover: String?
    var warnings: [String]
    var conflicts: [String]
    var libraryDir: String?
    var blockedReason: String?
}

struct ImportResult: Codable, Sendable, Equatable {
    var imported: Int
    var folder: String
    var scanStarted: Bool
}

// MARK: - Wishlist

enum MinQuality: String, Codable, Sendable, CaseIterable, Identifiable {
    case any, lossless
    case hiRes = "hi-res"
    var id: String { rawValue }
    init(from decoder: any Decoder) throws {
        self = MinQuality(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .any
    }
    var label: String {
        switch self {
        case .any: "Any quality"
        case .lossless: "Lossless"
        case .hiRes: "Hi-res only"
        }
    }
}

struct WishlistRequest: Codable, Sendable, Equatable {
    var query: String
    var track: String?
    var playlist: String?
    var autoDownload: Bool = true
    var minQuality: MinQuality = .lossless
}

struct WishlistItem: Codable, Sendable, Identifiable, Equatable {
    var id: String
    var query: String
    var track: String?
    var playlist: String?
    var addedBy: String
    var addedAt: Int64
    var autoDownload: Bool
    var minQuality: MinQuality
    var paused: Bool
    var lastSearched: Int64?
    var lastMatches: Int
    var downloadId: String?
}

struct WishlistUpdate: Encodable, Sendable {
    var autoDownload: Bool?
    var minQuality: MinQuality?
    var paused: Bool?
}

struct Added: Codable, Sendable { var added: Int }

// MARK: - Notifications

struct InboxItem: Codable, Sendable, Identifiable, Equatable {
    var id: String
    /// Kebab-case, e.g. `review-ready`. Kept as a string so new kinds still decode.
    var kind: String
    var at: Int64
    var title: String
    var detail: String?
    /// A web-UI path such as `/review`.
    var link: String?
    var read: Bool
}

struct Inbox: Codable, Sendable, Equatable {
    var unread: Int
    var items: [InboxItem]
}

struct MarkRead: Encodable, Sendable { var ids: [String]? }

struct APNsStatus: Codable, Sendable, Equatable {
    var available: Bool
    var topic: String?
}

struct APNsRegistration: Encodable, Sendable {
    var token: String
    var environment: String
    var label: String
}
