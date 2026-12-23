import Foundation

// Explore: album suggestions built from what each person plays (api.rs, "Explore").

/// Where someone's Explore has got to.
enum ExploreStatus: String, Codable, Sendable {
    /// Picks are ready.
    case ready
    /// Picks are being worked out; any earlier ones still show.
    case building
    /// delune can't see this person's plays yet. Only older servers send this: newer ones build
    /// from the library instead.
    case needsPlays = "needs-plays"
    /// delune's key to this person's plays is gone; signing in again makes a new one. Picks from
    /// the library still come with it.
    case needsSignIn = "needs-sign-in"
    /// The library is empty, or nothing new turned up.
    case notEnough = "not-enough"
    case unknown

    init(from decoder: any Decoder) throws {
        self = ExploreStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum ExploreRowKind: String, Codable, Sendable {
    /// "Because you play {album}".
    case because
    /// More by artists the person already plays.
    case moreFrom = "more-from"
    case unknown

    init(from decoder: any Decoder) throws {
        self = ExploreRowKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// Where a pick is, once someone acted on it.
enum PickState: String, Codable, Sendable {
    /// A hunt for it is going.
    case getting
    /// Asked for, waiting on someone who may approve.
    case requested
    case unknown

    init(from decoder: any Decoder) throws {
        self = PickState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// One of someone's most played albums, which their picks are built from.
struct Seed: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// The album's id in Navidrome.
    var key: String
    var artist: String
    var album: String
    var plays: Int
    /// Served by delune.
    var cover: String?
    /// Asked not to shape their picks.
    var leftOut: Bool

    var id: String { key }
}

/// An album suggested to someone. Never one the library has.
struct Pick: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// Like `deezer:302127`.
    var id: String
    var artist: String
    var album: String
    var year: Int?
    /// The album's cover, served by delune.
    var cover: String?
    var deezerAlbum: Int64?
    /// Titles of the albums that led here, most telling first.
    var because: [String]
    var tracks: Int?
    var durationSecs: Int?
    var state: PickState?
}

extension Pick {
    /// The album by name, so the pick routes find it even once the server has forgotten its id.
    var hint: [URLQueryItem] {
        [URLQueryItem(name: "artist", value: artist), URLQueryItem(name: "album", value: album)]
            + (year.map { [URLQueryItem(name: "year", value: String($0))] } ?? [])
    }

    /// The album page's hit for it.
    var albumHit: AlbumHit { AlbumHit(title: album, artist: artist, year: year, cover: cover) }
}

struct ExploreRow: Codable, Sendable, Equatable {
    var kind: ExploreRowKind
    /// The album a `because` row is about.
    var seed: Seed?
    var picks: [Pick]
}

/// `GET /api/v1/explore`
struct Explore: Codable, Sendable, Equatable {
    var status: ExploreStatus
    /// Unix seconds; 0 before the first build.
    var generatedAt: Int64
    var hero: Pick?
    var rows: [ExploreRow]
    var seeds: [Seed]
    /// Built from the library (starred, best rated, newest) because your plays can't be seen or
    /// are too few. Missing from older servers.
    var fromLibrary: Bool? = nil
    /// Why it's built from the library, like `navidrome-too-old`. For diagnosis only.
    var reason: String? = nil
    /// The step that failed and what Navidrome said, like `ping-failed: ...`.
    var reasonDetail: String? = nil
    /// Unix seconds of the last try at making a key.
    var reasonAt: Int64? = nil
    /// Albums out lately from artists you follow or play, newest first. Ids like `release:302127`
    /// work with the pick routes. Missing from older servers.
    var newReleases: [Pick]? = nil
    /// Upcoming concerts near `concertCity`, soonest first.
    var concerts: [Concert]? = nil
    var concertCity: String? = nil
    /// More shelves, strongest first. Missing from older servers.
    var shelves: [ExploreShelf]? = nil
}

/// What a shelf on Explore is.
enum ShelfKind: String, Codable, Sendable {
    case because, similar
    case soundsLike = "sounds-like"
    case genre, decade, rediscover, friends, popular
    case justAdded = "just-added"
    case chart
    case unknown

    init(from decoder: any Decoder) throws {
        self = ShelfKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// An album on a shelf: one the library has (play it), or one it doesn't (get it).
struct ShelfItem: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// `deezer:302127` when the library doesn't have it (the pick routes take it), else `library:{id}`.
    var id: String
    var artist: String
    var album: String
    var year: Int?
    var cover: String?
    var deezerAlbum: Int64?
    /// Navidrome's id, when the library has it.
    var libraryAlbum: String?
    /// Where it plays in Navidrome.
    var navidromeLink: String?
    /// On Friends: who is playing it.
    var by: String? = nil
    var state: PickState?

    var inLibrary: Bool { libraryAlbum != nil }

    /// As a pick, for Get best copy and the album page.
    var pick: Pick {
        Pick(id: id, artist: artist, album: album, year: year, cover: cover, deezerAlbum: deezerAlbum, because: [],
             tracks: nil, durationSecs: nil, state: state)
    }
}

/// A shelf on Explore with its first albums. Its page keeps going.
struct ExploreShelf: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var kind: ShelfKind
    var title: String
    var items: [ShelfItem]
}

/// `GET /api/v1/explore/shelf/{id}`: a page of a shelf; `next` goes back as the cursor.
struct ShelfPage: Codable, Sendable, Equatable {
    var id: String
    var kind: ShelfKind
    var title: String
    var items: [ShelfItem]
    var next: String?
}

struct PickSong: Codable, Sendable, Equatable, Hashable {
    var title: String
    var durationSecs: Int?
}

/// `GET /api/v1/explore/picks/{id}`
struct PickDetail: Codable, Sendable, Equatable {
    var pick: Pick
    var songs: [PickSong]
}

/// `POST /api/v1/explore/picks/{id}/get`: the hunt it started, or the request filed for someone
/// who can't download.
struct PickGot: Codable, Sendable, Equatable {
    var hunt: Hunt?
    var request: MusicRequest?
}

struct SeedUpdate: Codable, Sendable, Equatable {
    var leftOut: Bool
}

extension DeluneAPI {
    /// Your own picks. 403 without search or request.
    func explore() async throws -> Explore { try await get("/explore") }

    /// Build your picks again. 429 `too-soon` within ten minutes of the last time; older servers
    /// answer 409 when they can't see your plays.
    func refreshExplore() async throws { try await call("POST", "/explore/refresh") }

    /// One pick with its songs. 404 when it's no longer one of yours, 502 when Deezer can't be asked.
    func pick(_ id: String) async throws -> PickDetail { try await get("/explore/picks/\(id.pathEscaped)") }

    /// Get best copy (or, without download, ask for it). 403 over quota, 409 already in the library.
    /// `again`: get it even though the library already has it (409 `in-library` otherwise).
    func getPick(_ id: String, again: Bool = false, hint: Pick? = nil) async throws -> PickGot {
        let query = (again ? [URLQueryItem(name: "again", value: "true")] : []) + (hint?.hint ?? [])
        let (_, data) = try await exchange("POST", "/explore/picks/\(id.pathEscaped)/get", query: query, body: nil, slow: false)
        do { return try APIClient.decoder.decode(PickGot.self, from: data) } catch { throw APIError.from(error) }
    }

    /// Not for me: never again, and fewer like it.
    func dismissPick(_ id: String, hint: Pick? = nil) async throws {
        _ = try await exchange("POST", "/explore/picks/\(id.pathEscaped)/dismiss", query: hint?.hint ?? [], body: nil, slow: false)
    }

    func undismissPick(_ id: String) async throws { try await call("POST", "/explore/picks/\(id.pathEscaped)/undismiss") }

    /// A page of one of your shelves; `cursor` is the last page's `next`. 404 when it isn't yours.
    func shelf(_ id: String, cursor: String?) async throws -> ShelfPage {
        try await get("/explore/shelf/\(id.pathEscaped)", query: cursor.map { [URLQueryItem(name: "cursor", value: $0)] } ?? [])
    }

    /// Leave one of your albums out of your picks, or put it back.
    func setSeed(_ key: String, leftOut: Bool) async throws -> Seed {
        try await send("PUT", "/explore/seeds/\(key.pathEscaped)", body: SeedUpdate(leftOut: leftOut))
    }
}
