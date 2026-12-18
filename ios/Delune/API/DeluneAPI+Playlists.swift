import Foundation

// Saved playlists: a pasted playlist kept, with what's missing from the library and what's being
// done about each missing album (web: lib/playlists.ts).

// MARK: - Types

/// What's to be done about an album some of a saved playlist's songs are missing from.
enum MissingState: String, Codable, Sendable, CaseIterable {
    /// Nobody is getting it yet.
    case notStarted = "not-started"
    /// Free FLAC on the Internet Archive, fetched when someone taps Get.
    case freeFlac = "free-flac"
    /// Free or name-your-price on Bandcamp: only ever opened there.
    case bandcamp
    case looking
    /// Downloading, or being checked.
    case downloading
    /// Waiting in Review.
    case review
    /// Only lossy copies turned up. One is got only if someone picks it.
    case noFlac = "no-flac"
    /// No complete copy at one quality; someone can pick the closest.
    case noFullCopy = "no-full-copy"
    /// Nothing found yet. delune keeps looking.
    case notFound = "not-found"
    case unknown

    init(from decoder: any Decoder) throws {
        self = MissingState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    /// "Get all" gets it: never a lossy copy, never Bandcamp (server: `MissingState::in_get_all`).
    var inGetAll: Bool { self == .notStarted || self == .freeFlac }

    /// Where the Missing screen lists it.
    var group: MissingGroup {
        switch self {
        case .notStarted, .freeFlac, .bandcamp: .available
        case .looking, .downloading, .review, .unknown: .onTheWay
        case .noFlac, .noFullCopy, .notFound: .unavailable
        }
    }
}

/// The Missing screen's sections, in order.
enum MissingGroup: Int, Sendable, CaseIterable, Comparable {
    case available, onTheWay, unavailable

    var title: String {
        switch self {
        case .available: "Available"
        case .onTheWay: "On the way"
        case .unavailable: "Unavailable"
        }
    }

    static func < (a: MissingGroup, b: MissingGroup) -> Bool { a.rawValue < b.rawValue }
}

/// One song of a saved playlist, in the original's order.
struct SavedSong: Codable, Sendable, Equatable, Hashable {
    var title: String
    var artist: String?
    var durationSecs: Int?
    /// Its album in `SavedPlaylist.albums`, when one was found.
    var album: Int?
    var inLibrary: Bool
}

/// An album some of a saved playlist's songs are on.
struct SavedAlbum: Codable, Sendable, Equatable, Hashable {
    var artist: String
    var album: String
    var year: Int?
    var cover: String?
    var deezerId: Int64?
    /// The playlist's songs on it the library doesn't have.
    var missing: Int
    /// What's happening about them; nil when nothing is missing.
    var state: MissingState?
    /// The album hunt getting it, if any.
    var huntId: String?
    /// Downloaded so far, 0 to 100, while downloading.
    var progress: Int?
    /// The free copy's page, for Bandcamp and the Internet Archive.
    var freeUrl: String?
}

/// A pasted playlist someone kept: `GET /api/v1/playlists/saved/{id}`.
struct SavedPlaylist: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var owner: String
    var title: String
    /// Kebab-case (`spotify`, `deezer`...), kept as a string so new providers still decode.
    var provider: String?
    /// The link as last pasted.
    var url: String
    var createdAt: Int64
    var songs: [SavedSong]
    var albums: [SavedAlbum]
    /// Songs the library doesn't have.
    var missing: Int
    var navidromeId: String?
    /// That playlist in Navidrome's web app, when its address is set.
    var navidromeLink: String?
}

/// One of your saved playlists: `GET /api/v1/playlists/saved`.
struct SavedPlaylistSummary: Codable, Sendable, Equatable, Identifiable, Hashable {
    var id: String
    var title: String
    var provider: String?
    var songs: Int
    var missing: Int
    /// Up to four album covers, for a mosaic.
    var covers: [String]
    var createdAt: Int64
}

/// One section of the Missing screen.
struct MissingSection: Sendable, Equatable, Identifiable {
    var group: MissingGroup
    var items: [MissingItem]
    var id: MissingGroup { group }
}

/// A row on the Missing screen: an album with missing songs, or a song no album was found for.
enum MissingItem: Sendable, Equatable, Identifiable {
    /// The album's index in `SavedPlaylist.albums`.
    case album(Int, SavedAlbum)
    /// The song's index in `SavedPlaylist.songs`.
    case song(Int, SavedSong)

    var id: String {
        switch self {
        case .album(let index, _): "album-\(index)"
        case .song(let index, _): "song-\(index)"
        }
    }
}

extension SavedPlaylist {
    /// "Spotify playlist, 42 songs".
    var facts: String {
        let songs = Format.plural(songs.count, "song")
        guard let provider else { return songs }
        return "\(ProviderName.of(provider)) playlist, \(songs)"
    }

    /// Up to four covers of its albums, for the mosaic.
    var covers: [String] {
        var seen = Set<String>()
        return Array(albums.compactMap(\.cover).filter { seen.insert($0).inserted }.prefix(4))
    }

    func album(of song: SavedSong) -> SavedAlbum? {
        guard let index = song.album, albums.indices.contains(index) else { return nil }
        return albums[index]
    }

    /// The Missing screen's sections: albums by what can be done about them, then songs whose
    /// album wasn't found under Unavailable. Empty sections are left out.
    func missingGroups() -> [MissingSection] {
        var byGroup: [MissingGroup: [MissingItem]] = [:]
        for (index, album) in albums.enumerated() where album.missing > 0 {
            let state = album.state ?? .notStarted
            byGroup[state.group, default: []].append(.album(index, album))
        }
        for (index, song) in songs.enumerated() where song.album == nil && !song.inLibrary {
            byGroup[.unavailable, default: []].append(.song(index, song))
        }
        return MissingGroup.allCases.compactMap { group in
            guard let items = byGroup[group], !items.isEmpty else { return nil }
            return MissingSection(group: group, items: items)
        }
    }

    /// The albums "Get all" gets: only ones nobody's getting yet and free FLAC, never Bandcamp
    /// or a lossy copy.
    var getAllAlbums: [Int] {
        albums.indices.filter { albums[$0].missing > 0 && (albums[$0].state ?? .notStarted).inGetAll }
    }

    /// "Title, Artist" a line, for sharing what's missing.
    var missingList: String {
        songs.filter { !$0.inLibrary }
            .map { [$0.title, $0.artist].compactMap { $0 }.joined(separator: ", ") }
            .joined(separator: "\n")
    }
}

/// `POST /api/v1/playlists/saved`: keep a pasted playlist with the albums its songs are on.
struct SavePlaylistRequest: Encodable, Sendable {
    var url: String
    var albums: [PlaylistAlbum]
}

/// `POST /api/v1/playlists/saved/{id}/get`: indexes into `albums`; empty gets what "Get all" covers.
struct SavedPlaylistGet: Encodable, Sendable {
    var albums: [Int]
}

// MARK: - Endpoints

extension DeluneAPI {
    func savedPlaylists() async throws -> [SavedPlaylistSummary] { try await get("/playlists/saved") }

    func savedPlaylist(_ id: String) async throws -> SavedPlaylist {
        try await get("/playlists/saved/\(Self.segment(id))")
    }

    /// Slow for long playlists: the server looks each song up in the library.
    func savePlaylist(url: String, albums: [PlaylistAlbum]) async throws -> SavedPlaylist {
        let body = try APIClient.encoder.encode(SavePlaylistRequest(url: url, albums: albums))
        let (_, data) = try await exchange("POST", "/playlists/saved", query: [], body: body, slow: true)
        do { return try APIClient.decoder.decode(SavedPlaylist.self, from: data) } catch { throw APIError.from(error) }
    }

    /// Takes it out of delune; `navidrome` removes the Navidrome playlist made from it too.
    func removeSavedPlaylist(_ id: String, navidrome: Bool) async throws {
        _ = try await exchange(
            "DELETE", "/playlists/saved/\(Self.segment(id))",
            query: [URLQueryItem(name: "navidrome", value: navidrome ? "true" : "false")], body: nil, slow: false)
    }

    /// Get these missing albums (indexes into `albums`); empty gets everything "Get all" covers.
    func getSavedPlaylistAlbums(_ id: String, albums: [Int]) async throws -> SavedPlaylist {
        try await send("POST", "/playlists/saved/\(Self.segment(id))/get", body: SavedPlaylistGet(albums: albums))
    }

    private static func segment(_ id: String) -> String {
        id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? id
    }
}
