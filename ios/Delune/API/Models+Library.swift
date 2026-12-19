import Foundation

// More mirrors of delune-core's API types (web/src/lib/api.generated.ts): requests, the library,
// setup and Soulseek. Same rules as Models.swift: snake_case on the wire, `unknown` enum cases.

// MARK: - Setup

struct SetupStatus: Codable, Sendable, Equatable {
    var needed: Bool
    var libraryDir: String?
    var soulseekUsername: String?
    var navidromeUrl: String?
}

// MARK: - Requests

enum RequestStatus: String, Codable, Sendable {
    case pending, declined, searching, downloading, review, available, failed, unknown
    init(from decoder: any Decoder) throws {
        self = RequestStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// Someone asked for an album (`GET /api/v1/requests`).
struct MusicRequest: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var requestedBy: String
    var requestedAt: Int64
    var title: String
    var artist: String?
    var query: String
    var link: String?
    var qualityLabel: String?
    var note: String?
    var status: RequestStatus
    var decidedBy: String?
    var decidedAt: Int64?
    /// Why it was declined.
    var reason: String?
    var downloadId: String?
    var wishlistId: String?
    /// The album's cover: always set by the server (looked up when the requester had none).
    var cover: String? = nil
}

// MARK: - Library

/// A release from an artist someone follows (`GET /api/v1/radar`).
struct RadarRelease: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: Int64
    var artist: String
    var title: String
    /// `album`, `ep` or `single`.
    var kind: String
    /// `YYYY-MM-DD`.
    var releaseDate: String
    var upcoming: Bool
    var cover: String?
    var inLibrary: Bool
    var wished: Bool
    var downloading: Bool
}

/// An album recently added to the library (`GET /api/v1/library/recent`).
struct RecentAlbum: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var title: String
    var artist: String?
    var year: Int?
    var cover: String?
    var addedAt: Int64?
}

struct StatShare: Codable, Sendable, Equatable, Hashable {
    var label: String
    var count: Int
    var bytes: Int64
    /// For qualities: `hires`, `lossless` or `lossy`.
    var tier: String?
}

/// `GET /api/v1/stats`.
struct LibraryStats: Codable, Sendable, Equatable {
    var computedAt: Int64
    var albums: Int
    var songs: Int
    var artists: Int
    var bytes: Int64
    var seconds: Int64
    var qualities: [StatShare]
    var topArtists: [StatShare]
    var decades: [StatShare]
    var genres: [StatShare]
    /// Albums delune imported, by month ("2026-09"), oldest first.
    var imports: [StatShare]? = nil
    /// Who imported the most, through delune.
    var importers: [StatShare]? = nil
    /// The Soulseek users delune downloaded most from; `count` is files.
    var topPeers: [StatShare]? = nil
    /// Albums with any hi-res song; nil from older servers.
    var hiresAlbums: Int? = nil
    /// Navidrome's version, for people with server settings; nil otherwise.
    var navidromeVersion: String? = nil
}

// MARK: - Soulseek

enum SoulseekState: String, Codable, Sendable {
    case notConfigured = "not-configured"
    case connecting, online, reconnecting, stopped, unknown
    init(from decoder: any Decoder) throws {
        self = SoulseekState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// `GET /api/v1/soulseek`.
struct SoulseekStatus: Codable, Sendable, Equatable {
    var state: SoulseekState
    var username: String?
    /// Plain words for anything other than `online`.
    var message: String?
    var publicIp: String?
    var listenPort: Int?
    var reachable: Bool

    /// What the avatar's status dot and the profile menu say.
    var summary: String {
        switch state {
        case .online: username.map { "Connected as \($0)" } ?? "Connected"
        case .connecting: "Connecting"
        case .reconnecting: message ?? "Reconnecting"
        case .stopped: message ?? "Stopped"
        case .notConfigured: "Not set up"
        case .unknown: "Checking"
        }
    }
}

/// `GET /api/v1/soulseek/stats`.
struct SoulseekStats: Codable, Sendable, Equatable {
    var sharedFiles: Int
    var sharedFolders: Int
    var uploadsRunning: Int
    var uploadsWaiting: Int
    var downloadsRunning: Int
    var downloadedBytes: Int64
    var uploadedBytes: Int64
    var uploadsCompleted: Int
    /// Clients our searches are relayed to; nil from older servers.
    var distributedChildren: Int?
}

enum Presence: String, Codable, Sendable {
    case online, away, offline, unknown
    init(from decoder: any Decoder) throws {
        self = Presence(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct FavouriteUser: Codable, Sendable, Identifiable, Equatable, Hashable {
    var username: String
    var since: Int64
    var savedAt: Int64?
    var folders: Int
    var files: Int
    var id: String { username }
}

struct SoulseekProfile: Codable, Sendable, Equatable, Hashable {
    var description: String
    var hasPicture: Bool
    var queueSize: Int
    var slotsFree: Bool
    var totalUploads: Int
}

/// `GET /api/v1/soulseek/users/{name}`.
struct SoulseekUser: Codable, Sendable, Equatable, Hashable {
    var username: String
    var exists: Bool
    var presence: Presence
    var avgSpeed: Double
    var files: Int
    var folders: Int
    var country: String?
    var profile: SoulseekProfile?
}

struct ChatMessage: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: Int64
    var at: Int64
    var from: String
    var text: String
    var outgoing: Bool
}

struct ConversationSummary: Codable, Sendable, Identifiable, Equatable, Hashable {
    var username: String
    var last: ChatMessage?
    var unread: Int
    var id: String { username }
}

struct RoomSummary: Codable, Sendable, Identifiable, Equatable, Hashable {
    var name: String
    var members: Int
    var joined: Bool
    var unread: Int
    var id: String { name }
}

/// `GET /api/v1/soulseek/chat`.
struct ChatOverview: Codable, Sendable, Equatable {
    var conversations: [ConversationSummary]
    var rooms: [RoomSummary]
}

enum UploadStatus: String, Codable, Sendable {
    case queued, connecting, transferring, completed, failed, cancelled, unknown
    init(from decoder: any Decoder) throws {
        self = UploadStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// Someone downloading from us (`GET /api/v1/soulseek/uploads`).
struct SoulseekUpload: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: Int64
    var username: String
    var filename: String
    var size: Int64
    var bytes: Int64
    var status: UploadStatus
    var reason: String?
    var queuedAt: Int64
    /// Bytes per second.
    var speed: Double
}
