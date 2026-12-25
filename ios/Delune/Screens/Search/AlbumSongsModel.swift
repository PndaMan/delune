import Foundation
import Observation

// MARK: - What the server says

/// `GET /api/v1/library/album/songs`: a library album's whole tracklist, the songs it lacks included,
/// and how getting those is going.
struct AlbumSongs: Codable, Sendable, Equatable {
    /// The library's copy.
    var library: LibraryHolding
    var tracklist: TracklistState
    /// In order; only the library's own until `tracklist` is known.
    var songs: [AlbumSong]
    /// This person may get the missing ones, and there's somewhere to get them from.
    var canGet: Bool
    /// Missing songs on their way.
    var getting: SongsOnTheWay?
}

enum TracklistState: String, Codable, Sendable {
    case looking, known, unknown
    init(from decoder: any Decoder) throws {
        self = TracklistState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct AlbumSong: Codable, Sendable, Equatable, Hashable {
    var disc: Int
    var position: Int
    var title: String
    var artist: String?
    var durationSecs: Double?
    var deezerId: Int64?
    var state: SongState
    /// How much of it has come, when the server knows.
    var percent: Int?
}

enum SongState: String, Codable, Sendable {
    case have, missing, waiting, getting, here, added, inReview = "in-review", notFound = "not-found", unknown
    init(from decoder: any Decoder) throws {
        self = SongState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    /// In the album, or here and about to be.
    var isHere: Bool {
        switch self {
        case .have, .here, .added, .unknown: true
        case .missing, .waiting, .getting, .inReview, .notFound: false
        }
    }
}

extension SongState {
    /// Fetching it by hand makes sense: it isn't on its way already.
    var canBeFetched: Bool {
        switch self {
        case .have, .missing, .notFound, .unknown: true
        case .waiting, .getting, .here, .added, .inReview: false
        }
    }
}

struct SongsOnTheWay: Codable, Sendable, Equatable {
    var done: Int
    var of: Int
}

extension AlbumSongs {
    /// Songs in the library.
    var have: Int { songs.filter { [.have, .added, .unknown].contains($0.state) }.count }
    /// Every song is in the library, as far as anyone knows.
    var isWhole: Bool { have == songs.count }
    /// Songs Get would ask for.
    var toGet: Int { songs.filter { $0.state == .missing || $0.state == .notFound }.count }
    var seconds: Double { songs.compactMap(\.durationSecs).reduce(0, +) }

    /// What stands beside Play.
    enum Offer: Equatable {
        case none
        case get(Int)
        case getting(SongsOnTheWay, progress: Double)
    }

    var offer: Offer {
        if let getting, getting.of > 0 {
            // The song on its way counts for what has come of it.
            let part = songs.compactMap { $0.state == .getting ? $0.percent : nil }.reduce(0, +)
            return .getting(getting, progress: min(1, (Double(getting.done) + Double(part) / 100) / Double(getting.of)))
        }
        return canGet && toGet > 0 ? .get(toGet) : .none
    }
}

extension DeluneAPI {
    /// An older server answers 404: then nobody knows what's missing.
    func albumSongs(artist: String?, album: String) async throws -> AlbumSongs {
        var query = [URLQueryItem(name: "album", value: album)]
        if let artist { query.append(URLQueryItem(name: "artist", value: artist)) }
        return try await get("/library/album/songs", query: query)
    }

    /// Gets the songs a library album lacks; ones already on their way aren't asked for again.
    func getMissingSongs(_ album: TargetAlbum) async throws -> AlbumSongs {
        try await send("POST", "/library/album/missing", body: album)
    }
}

// MARK: - The page's copy of it

/// An album page's songs, kept up to date while something is happening to them.
@MainActor @Observable
final class AlbumSongsModel {
    private(set) var found: AlbumSongs?
    /// The server answered, if only that it can't say.
    private(set) var answered = false
    /// Asked for, and the server hasn't answered yet.
    private(set) var starting = false
    /// How long to wait before looking again; nil when nothing is happening.
    var nextLook: Duration? {
        guard let found else { return nil }
        if found.getting != nil { return .milliseconds(1500) }
        return found.tracklist == .looking && looks < 40 ? .milliseconds(750) : nil
    }
    @ObservationIgnored private var looks = 0

    /// The library's album, when it has it.
    var owned: AlbumSongs? { found.flatMap { $0.library.owned ? $0 : nil } }

    /// While Get's answer is on its way, the button already says it's going.
    var offer: AlbumSongs.Offer {
        guard let owned else { return .none }
        if starting, owned.getting == nil { return .getting(SongsOnTheWay(done: 0, of: owned.toGet), progress: 0) }
        return owned.offer
    }

    func load(_ ask: () async throws -> AlbumSongs) async {
        looks += 1
        let answer = try? await ask()
        guard !Task.isCancelled else { return }
        answered = true
        guard let answer, !starting else { return }
        if answer != found { found = answer }
    }

    /// Asks for the missing songs; throws the server's reason when it won't.
    func get(_ ask: (TargetAlbum) async throws -> AlbumSongs) async throws {
        guard !starting, let library = owned?.library, let album = library.album, let artist = library.artist else { return }
        starting = true
        defer { starting = false }
        found = try await ask(TargetAlbum(artist: artist, album: album))
    }
}
