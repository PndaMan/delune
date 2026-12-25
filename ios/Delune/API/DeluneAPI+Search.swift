import Foundation

// Endpoints and types the Search tab adds: artists, what the library holds of a release,
// following artists and albums, and recounting the library (web: music.ts, library.ts, follows).

// MARK: - Types

/// One release on an artist's Deezer page.
struct ArtistAlbum: Codable, Sendable, Equatable, Hashable {
    var title: String
    var year: Int?
    var cover: String?
    /// `album`, `ep` or `single`.
    var kind: String
    var inLibrary: Bool
}

/// An album the library has by an artist.
struct LibraryAlbum: Codable, Sendable, Equatable, Hashable {
    var title: String
    var year: Int?
    var trackCount: Int?
}

/// `GET /api/v1/music/artist?name=`.
struct ArtistInfo: Codable, Sendable, Equatable {
    var name: String
    var picture: String?
    var listeners: Int?
    var albums: [ArtistAlbum]
    var inLibrary: [LibraryAlbum]
}

struct LibraryTrack: Codable, Sendable, Equatable, Hashable {
    var title: String
    var track: Int?
    var disc: Int?
}

/// `GET /api/v1/library/album`: what the library already holds of a release.
struct LibraryHolding: Codable, Sendable, Equatable {
    /// `unknown`, `not-in-library` or `in-library`.
    var state: String
    var album: String?
    var artist: String?
    var year: Int?
    var tracks: [LibraryTrack]
    var qualityLabel: String?
    /// The library copy's quality (its weakest track), to compare with a copy to download.
    var quality: Quality? = nil
    /// The album's page in Navidrome's web app, where it plays.
    var navidromeLink: String? = nil

    var owned: Bool { state == "in-library" }
}

/// An artist someone follows: their new albums and EPs go on the wishlist.
struct Follow: Codable, Sendable, Equatable, Hashable {
    var artist: String
    var deezerId: Int64
    var picture: String?
    /// Who followed them; only they (or someone who may delete) can unfollow.
    var addedBy: String? = nil
}

/// An album kept complete: missing tracks, and any added later, go on the wishlist.
struct AlbumFollow: Codable, Sendable, Equatable, Hashable {
    /// The album's Deezer id.
    var id: Int64
    var artist: String
    var title: String
    var cover: String?
}

private struct FollowArtistRequest: Encodable, Sendable { var artist: String }
private struct FollowAlbumRequest: Encodable, Sendable { var artist: String; var album: String }

// MARK: - Endpoints

extension DeluneAPI {
    func artist(_ name: String) async throws -> ArtistInfo {
        try await get("/music/artist", query: [URLQueryItem(name: "name", value: name)])
    }

    func libraryAlbum(artist: String?, album: String, context: String?) async throws -> LibraryHolding {
        var query = [URLQueryItem(name: "album", value: album)]
        if let artist { query.append(URLQueryItem(name: "artist", value: artist)) }
        if let context { query.append(URLQueryItem(name: "context", value: context)) }
        return try await get("/library/album", query: query)
    }

    /// `fresh` counts everything again instead of using the last count.
    func libraryStats(fresh: Bool) async throws -> LibraryStats {
        try await get("/stats", query: fresh ? [URLQueryItem(name: "fresh", value: "true")] : [])
    }

    func follows() async throws -> [Follow] { try await get("/follows") }

    func follow(artist: String) async throws -> Follow {
        try await send("POST", "/follows", body: FollowArtistRequest(artist: artist))
    }

    func unfollow(_ follow: Follow) async throws {
        try await call("DELETE", "/follows/\(follow.deezerId)")
    }

    func albumFollows() async throws -> [AlbumFollow] { try await get("/follows/albums") }

    func followAlbum(artist: String, album: String) async throws -> AlbumFollow {
        try await send("POST", "/follows/albums", body: FollowAlbumRequest(artist: artist, album: album))
    }

    func unfollowAlbum(_ follow: AlbumFollow) async throws {
        try await call("DELETE", "/follows/albums/\(follow.id)")
    }
}
