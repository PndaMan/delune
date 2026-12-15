import Foundation

// The Soulseek tab's own shapes (spec C8-C15). The basics (status, stats, favourites, chat
// overview, uploads) live in Models+Library.swift.

/// Someone in a room (`RoomView.members`).
struct RoomPerson: Codable, Sendable, Identifiable, Equatable, Hashable {
    var username: String
    var presence: Presence
    var files: Int
    var avgSpeed: Double
    var country: String?
    var id: String { username }
}

/// `GET /api/v1/soulseek/chat/rooms/{room}`.
struct ChatRoom: Codable, Sendable, Equatable {
    var name: String
    var joined: Bool
    var members: [RoomPerson]
    var messages: [ChatMessage]
}

/// One event from `GET /api/v1/soulseek/chat/events`: what changed, so the right thing reloads.
enum ChatUpdate: Decodable, Sendable, Equatable {
    case conversation(username: String, message: ChatMessage)
    case room(String, message: ChatMessage?)
    case rooms
    case unknown

    private enum Keys: String, CodingKey { case type, username, message, room }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .type) {
        case "conversation":
            self = .conversation(username: try c.decode(String.self, forKey: .username),
                                 message: try c.decode(ChatMessage.self, forKey: .message))
        case "room":
            self = .room(try c.decode(String.self, forKey: .room),
                         message: try c.decodeIfPresent(ChatMessage.self, forKey: .message))
        case "rooms": self = .rooms
        default: self = .unknown
        }
    }
}

struct ChatText: Encodable, Sendable { var text: String }

/// One shared folder in someone's shares (`ShareTree.folders`). Paths are `\`-separated.
struct ShareFolder: Codable, Sendable, Equatable, Hashable {
    var path: String
    var files: Int
    var audioFiles: Int
    var bytes: Int64
    var qualityLabel: String?
    var qualityRank: Int
}

/// `GET /api/v1/soulseek/users/{u}/shares`.
struct ShareTree: Codable, Sendable, Equatable {
    var username: String
    var folders: [ShareFolder]
    var privateFolders: Int
    /// Set when this is delune's saved copy of a favourite's shares; a fresh one is coming.
    var savedAt: Int64?
}

// MARK: Uploads

enum HistoryPeriod: String, CaseIterable, Identifiable, Sendable {
    case week = "7d"
    case month = "30d"
    case all
    var id: String { rawValue }

    var label: String {
        switch self {
        case .week: "7 days"
        case .month: "30 days"
        case .all: "All time"
        }
    }

    /// How many days the chart covers.
    var days: Int {
        switch self {
        case .week: 7
        case .month: 30
        case .all: 90
        }
    }
}

struct TransferHour: Codable, Sendable, Equatable, Hashable {
    var hour: Int64
    var uploadedBytes: Int64
    var downloadedBytes: Int64
}

struct UploadPerson: Codable, Sendable, Equatable, Hashable, Identifiable {
    var username: String
    var files: Int
    var bytes: Int64
    var lastAt: Int64
    var id: String { username }
}

struct UploadAlbum: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// The shared folder, as peers see it.
    var folder: String
    var title: String
    var parent: String?
    var files: Int
    var bytes: Int64
    var people: Int
    var lastAt: Int64
    var id: String { folder }
}

struct UploadRecord: Codable, Sendable, Equatable, Hashable {
    var username: String
    var filename: String
    var size: Int64
    var bytes: Int64
    var status: UploadStatus
    var reason: String?
    var speed: Double
    var finishedAt: Int64
}

/// `GET /api/v1/soulseek/uploads/history?period=`.
struct TransferHistory: Codable, Sendable, Equatable {
    var since: Int64?
    var uploadedBytes: Int64
    var downloadedBytes: Int64
    var allTimeUploadedBytes: Int64
    var allTimeDownloadedBytes: Int64
    var filesSent: Int
    var people: Int
    var hours: [TransferHour]
    var topPeople: [UploadPerson]
    var topAlbums: [UploadAlbum]
    var recent: [UploadRecord]
}

/// The parts of `GET /api/v1/sharing` this tab reads. Blocking someone edits the raw settings
/// instead, so fields this app doesn't know survive the round trip.
struct SharingSummary: Codable, Sendable, Equatable {
    struct Settings: Codable, Sendable, Equatable {
        var enabled: Bool
        var banned: [String]
    }

    var settings: Settings
    var files: Int
    var folders: Int
}

// MARK: Reading paths

enum SoulseekPath {
    /// `@@music\Burial\Untrue\02 Archangel.flac` → ["@@music", "Burial", "Untrue", "02 Archangel.flac"].
    static func segments(_ path: String) -> [String] {
        path.split(whereSeparator: { $0 == "\\" || $0 == "/" }).map(String.init)
    }

    /// Hidden share roots like `@@abcde` mean nothing to people.
    static func displayName(_ segment: String) -> String {
        guard segment.hasPrefix("@@") else { return segment }
        let name = String(segment.dropFirst(2))
        return name.isEmpty ? "Shares" : name
    }

    /// "Archangel", from a shared file's full path.
    static func trackTitle(_ path: String) -> String {
        Format.trackTitle(segments(path).last ?? path)
    }

    /// The album a file is in, and the artist above it, from its path.
    static func album(ofFile path: String) -> (artist: String?, album: String)? {
        let parts = segments(path).dropLast()
        guard let folder = parts.last else { return nil }
        let parent = parts.dropLast().last.map(displayName)
        return (parent.flatMap { $0.hasPrefix("@@") ? nil : $0 }, Format.albumName(folder))
    }

    /// The album a folder is, and the artist above it. "CD 1" folders take their parent's name.
    static func album(ofFolder path: String) -> (artist: String?, album: String, disc: String?) {
        var parts = segments(path)
        guard let last = parts.popLast() else { return (nil, path, nil) }
        if isDisc(last), let album = parts.popLast() {
            return (parts.last.map(displayName), Format.albumName(album), last)
        }
        return (parts.last.map(displayName), Format.albumName(last), nil)
    }

    /// `CD 1`, `Disc 2`, `Digital Media 1`.
    static func isDisc(_ name: String) -> Bool {
        name.range(of: #"^(cd|disc|disk|digital media)\s*\d+$"#, options: [.regularExpression, .caseInsensitive]) != nil
    }

    /// What artwork lookups get as context: the path with spaces for separators.
    static func context(_ path: String) -> String {
        segments(path).map(displayName).joined(separator: " ")
    }
}
