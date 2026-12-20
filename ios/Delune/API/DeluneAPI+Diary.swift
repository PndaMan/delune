import Foundation

// The album diary: albums someone has played through, been given or logged, with their own
// album and song ratings, kept in Navidrome (api.rs, "DiarySource").

/// How an album got into someone's diary.
enum DiarySource: String, Codable, Sendable {
    /// It arrived in the library for them.
    case imported
    /// They played most of it through.
    case played
    /// They logged it themselves.
    case added
    case unknown

    init(from decoder: any Decoder) throws {
        self = DiarySource(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// One album logged in someone's diary.
struct DiaryEntry: Codable, Sendable, Equatable, Hashable, Identifiable {
    var id: String
    /// Navidrome's album id.
    var albumId: String
    var album: String
    var artist: String?
    var year: Int?
    /// Served by delune.
    var cover: String?
    /// Unix seconds.
    var loggedAt: Int64
    var source: DiarySource
    /// Their own album rating in Navidrome, 1 to 5.
    var rating: Int?
    /// With no rating: their song average, rounded, to offer. Never applied by itself.
    var suggested: Int?
    var note: String?
}

/// `GET /api/v1/diary`: your own diary, newest first.
struct Diary: Codable, Sendable, Equatable {
    var entries: [DiaryEntry]
    /// delune can read and set your Navidrome ratings. When not, signing in again usually fixes it.
    var canRate: Bool
    /// Ratings in the library's files follow yours (the library owner's).
    var fileSync: Bool
}

/// A song on a diary album, with your own rating.
struct DiarySong: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// Navidrome's song id.
    var id: String
    var title: String
    var track: Int?
    var disc: Int?
    var durationSecs: Int?
    var rating: Int?
}

/// `GET /api/v1/diary/albums/{id}`: an album with your ratings.
struct DiaryAlbum: Codable, Sendable, Equatable {
    /// Navidrome's album id.
    var id: String
    var album: String
    var artist: String?
    var year: Int?
    var cover: String?
    var rating: Int?
    /// With no rating: the song average, rounded. Offered, never applied.
    var suggested: Int?
    var songs: [DiarySong]
    /// The newest diary entry for it, if it's logged.
    var entry: DiaryEntry?
}

struct DiaryAdd: Encodable, Sendable {
    var albumId: String
    var note: String?
}

/// An empty note (null) removes it.
struct DiaryNote: Encodable, Sendable {
    var note: String?

    private enum CodingKeys: String, CodingKey { case note }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        if let note, !note.isEmpty { try c.encode(note, forKey: .note) } else { try c.encodeNil(forKey: .note) }
    }
}

struct RatingUpdate: Encodable, Sendable {
    var rating: Int
}

extension DeluneAPI {
    func diary() async throws -> Diary { try await get("/diary") }

    /// Log a library album by hand.
    func logAlbum(_ albumID: String, note: String? = nil) async throws -> DiaryEntry {
        try await send("POST", "/diary", body: DiaryAdd(albumId: albumID, note: note))
    }

    func setDiaryNote(_ entryID: String, note: String?) async throws -> DiaryEntry {
        try await send("PATCH", "/diary/\(entryID.pathEscaped)", body: DiaryNote(note: note))
    }

    func deleteDiaryEntry(_ entryID: String) async throws { try await call("DELETE", "/diary/\(entryID.pathEscaped)") }

    /// An album with your album and song ratings.
    func diaryAlbum(_ albumID: String) async throws -> DiaryAlbum {
        try await get("/diary/albums/\(albumID.pathEscaped)")
    }

    /// A library album found by its names. 404 `not-in-library` when the library doesn't have it.
    func diaryAlbum(artist: String?, album: String) async throws -> DiaryAlbum {
        var query = [URLQueryItem(name: "album", value: album)]
        if let artist, !artist.isEmpty { query.insert(URLQueryItem(name: "artist", value: artist), at: 0) }
        return try await get("/diary/album", query: query)
    }

    /// 1 to 5. 409 `cant-rate` when delune can't reach your Navidrome ratings.
    func rateAlbum(_ albumID: String, rating: Int) async throws -> DiaryAlbum {
        try await send("PUT", "/diary/albums/\(albumID.pathEscaped)/rating", body: RatingUpdate(rating: rating))
    }

    func rateSong(_ songID: String, rating: Int) async throws {
        try await call("PUT", "/diary/songs/\(songID.pathEscaped)/rating", body: RatingUpdate(rating: rating))
    }
}
