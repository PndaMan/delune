import Foundation

/// Everything the app asks a delune server. Screens only ever see `any DeluneAPI`, so the same code
/// runs against a real server (`APIClient`, HTTP) or the built-in demo (`DemoAPI`, fixtures).
///
/// Conformers implement three primitives. Every endpoint is a typed method in the extension below,
/// built on them, so adding an endpoint is one method here plus one fixture in `DemoFixtures`.
protocol DeluneAPI: Sendable {
    var base: URL { get }
    var token: String? { get }

    /// One request: `path` is under `/api/v1` (or starts with `/api/`). Returns the status and body.
    /// Throws `APIError.unauthorized` for 401 and `APIError.server` for any other non-2xx.
    /// `slow` allows up to two minutes for the answer.
    func exchange(_ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool) async throws
        -> (status: Int, data: Data)

    /// A Server-Sent Events stream, as each event's `data`. Cancelling the consumer closes it.
    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error>

    /// Bytes for an image address `resolve(_:)` produced.
    func imageData(_ url: URL) async throws -> Data
}

// MARK: - Building blocks

extension DeluneAPI {
    /// `base` + `/api/v1` + `path`. Accepts server-relative paths that already start with `/api/`.
    func url(_ path: String, query: [URLQueryItem] = []) -> URL {
        let root = base.absoluteString.hasSuffix("/") ? String(base.absoluteString.dropLast()) : base.absoluteString
        let full = path.hasPrefix("/api/") ? root + path : root + "/api/v1" + path
        guard var components = URLComponents(string: full) else { return base }
        if !query.isEmpty {
            components.queryItems = (components.queryItems ?? []) + query
            // `+` means space to many servers; encode it so "C++" survives.
            components.percentEncodedQuery = components.percentEncodedQuery?
                .replacingOccurrences(of: "+", with: "%2B")
        }
        return components.url ?? base
    }

    /// Resolves an image or link the server gave: absolute URLs pass through, `/api/...` joins the base.
    func resolve(_ address: String) -> URL? {
        if address.hasPrefix("http://") || address.hasPrefix("https://") { return URL(string: address) }
        if address.hasPrefix("/") { return url(address) }
        return nil
    }

    func isOwnServer(_ url: URL) -> Bool {
        url.host == base.host && url.port == base.port && url.scheme == base.scheme
    }

    private func encode(_ body: (any Encodable & Sendable)?) throws -> Data? {
        guard let body else { return nil }
        return try APIClient.encoder.encode(body)
    }

    private func decode<T: Decodable>(_ type: T.Type, _ data: Data) throws -> T {
        do {
            return try APIClient.decoder.decode(T.self, from: data)
        } catch {
            ReportLog.shared.unreadable(T.self, error)
            throw APIError.from(error)
        }
    }

    func get<T: Decodable & Sendable>(_ path: String, query: [URLQueryItem] = [], as type: T.Type = T.self) async throws -> T {
        let (_, data) = try await exchange("GET", path, query: query, body: nil, slow: false)
        return try decode(T.self, data)
    }

    func send<T: Decodable & Sendable>(
        _ method: String, _ path: String, body: (any Encodable & Sendable)? = nil, as type: T.Type = T.self
    ) async throws -> T {
        let (_, data) = try await exchange(method, path, query: [], body: try encode(body), slow: false)
        return try decode(T.self, data)
    }

    func call(_ method: String, _ path: String, body: (any Encodable & Sendable)? = nil) async throws {
        _ = try await exchange(method, path, query: [], body: try encode(body), slow: false)
    }

    /// An SSE stream decoded event by event; events that don't decode are skipped.
    private func decodedStream<T: Sendable>(
        _ path: String, query: [URLQueryItem], timeout: TimeInterval, map: @escaping @Sendable (String) -> T?
    ) -> AsyncThrowingStream<T, any Error> {
        let raw = eventStream(path, query: query, timeout: timeout)
        return AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    for try await data in raw {
                        if let value = map(data) { continuation.yield(value) }
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }
}

// MARK: - Session

extension DeluneAPI {
    func health() async throws -> Health { try await get("/health") }

    /// The signed-in person; nil when the token is missing or no longer valid.
    func currentSession() async throws -> Me? {
        let (_, data) = try await exchange("GET", "/session", query: [], body: nil, slow: false)
        return try decode(Me?.self, data)
    }

    func signIn(username: String, password: String) async throws -> Me {
        try await send("POST", "/session", body: LoginRequest(username: username, password: password))
    }

    func signOut() async throws { try await call("DELETE", "/session") }

    /// `POST /api/v1/session/pair`: trade a one-time code from the server's QR for a session.
    /// 401 `pair-code-invalid` when it expired or was used, 429 `too-many-attempts`.
    func pair(code: String, device: String?) async throws -> Me {
        try await send("POST", "/session/pair", body: PairRequest(code: code, device: device.map { String($0.prefix(60)) }))
    }

    /// First-run setup state (admins finish it in the web app).
    func setup() async throws -> SetupStatus { try await get("/setup") }
}

// MARK: - Search and catalogue

extension DeluneAPI {
    func classify(_ q: String) async throws -> Classification {
        try await get("/classify", query: [URLQueryItem(name: "q", value: q)])
    }

    /// `exact`: search for the words as typed, without fixing typos.
    func musicSearch(_ q: String, exact: Bool = false) async throws -> MusicSearch {
        var query = [URLQueryItem(name: "q", value: q)]
        if exact { query.append(URLQueryItem(name: "exact", value: "true")) }
        return try await get("/music/search", query: query)
    }

    func album(artist: String?, title: String) async throws -> AlbumInfo {
        var query = [URLQueryItem(name: "album", value: title)]
        if let artist { query.insert(URLQueryItem(name: "artist", value: artist), at: 0) }
        return try await get("/music/album", query: query)
    }

    func artwork(artist: String?, album: String, context: String?) async throws -> Artwork? {
        var query = [URLQueryItem(name: "album", value: album)]
        if let artist { query.append(URLQueryItem(name: "artist", value: artist)) }
        if let context { query.append(URLQueryItem(name: "context", value: context)) }
        return try await get("/artwork", query: query)
    }

    /// `GET /api/v1/search` as decoded events. Cancelling the consuming task closes the
    /// connection, which cancels the search on the server.
    /// `exact`: search for the words as typed, without fixing typos.
    func search(_ q: String, exact: Bool = false) -> AsyncThrowingStream<SearchEvent, any Error> {
        var query = [URLQueryItem(name: "q", value: q)]
        if exact { query.append(URLQueryItem(name: "exact", value: "true")) }
        return decodedStream("/search", query: query, timeout: 120) { data in
            try? APIClient.decoder.decode(SearchEvent.self, from: Data(data.utf8))
        }
    }

    /// `GET /api/v1/events`: topic names (`downloads`, `progress`, `notifications`, ... or `all`).
    func events() -> AsyncThrowingStream<String, any Error> {
        // Keep-alive comments arrive every 15 s; anything much longer means the link is dead.
        eventStream("/events", query: [], timeout: 60)
    }

    /// New releases from followed artists.
    func radar() async throws -> [RadarRelease] { try await get("/radar") }

    /// Albums most recently added to the library.
    func recentlyAdded() async throws -> [RecentAlbum] { try await get("/library/recent") }

    /// The library in numbers.
    func libraryStats() async throws -> LibraryStats { try await get("/stats") }
}

// MARK: - Downloads, review, requests

extension DeluneAPI {
    func downloads() async throws -> [DownloadJob] { try await get("/downloads") }

    func startDownload(_ job: DownloadJobRequest) async throws -> DownloadJob {
        try await send("POST", "/downloads", body: job)
    }

    func stop(_ id: String) async throws { try await call("POST", "/downloads/\(id.pathEscaped)/stop") }
    func resume(_ id: String) async throws { try await call("POST", "/downloads/\(id.pathEscaped)/resume") }
    func prioritise(_ id: String) async throws { try await call("POST", "/downloads/\(id.pathEscaped)/prioritise") }

    func anotherSource(_ id: String) async throws -> DownloadJob {
        try await send("POST", "/downloads/\(id.pathEscaped)/another-source")
    }

    func removeDownload(_ id: String) async throws {
        do { try await call("DELETE", "/downloads/\(id.pathEscaped)") } catch APIError.server(status: 404, code: _, message: _) {}
    }

    /// nil while the server is still checking the files (202).
    func review(_ id: String) async throws -> ReviewReport? {
        let (status, data) = try await exchange("GET", "/downloads/\(id.pathEscaped)/review", query: [], body: nil, slow: false)
        if status == 202 { return nil }
        return try decode(ReviewReport.self, data)
    }

    func importRelease(_ id: String) async throws -> ImportResult {
        try await send("POST", "/downloads/\(id.pathEscaped)/import")
    }

    /// Bytes per second by job id, measured on the server. Read without key conversion: the keys are ids.
    func downloadSpeeds() async throws -> [String: Double] {
        let (_, data) = try await exchange("GET", "/downloads/speeds", query: [], body: nil, slow: false)
        let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] ?? [:]
        return object.compactMapValues { ($0 as? NSNumber)?.doubleValue }
    }

    /// Requests you made, or everyone's if you manage delune.
    func requests() async throws -> [MusicRequest] { try await get("/requests") }

    func createRequest(_ request: NewRequest) async throws {
        try await call("POST", "/requests", body: request)
    }
}

// MARK: - Album hunts and playlists

extension DeluneAPI {
    /// Yours, or everyone's if you manage delune.
    func hunts() async throws -> [Hunt] { try await get("/hunts") }

    /// 201 when it started, 200 with the one already going for that album. 403 without search and
    /// download, 409 `too-many-hunts`, 400 `no-album`.
    func startHunt(_ hunt: HuntRequest) async throws -> Hunt {
        try await send("POST", "/hunts", body: hunt)
    }

    /// At most 200 at once (400 `too-many-albums`).
    func startHunts(_ hunts: [HuntRequest]) async throws -> HuntBatch {
        try await send("POST", "/hunts/batch", body: hunts)
    }

    /// Make a pasted playlist into a Navidrome playlist; the same link again updates the same one.
    /// Slow for long playlists: each song is looked up in the library. 503 `no-navidrome`.
    func makeNavidromePlaylist(url: String) async throws -> NavidromePlaylist {
        let (_, data) = try await exchange(
            "POST", "/playlists/navidrome", query: [], body: try encode(NavidromePlaylistRequest(url: url)), slow: true)
        return try decode(NavidromePlaylist.self, data)
    }

    func setPreferences(_ preferences: Preferences) async throws -> Preferences {
        try await send("PUT", "/session/preferences", body: preferences)
    }

    /// Stops it; a copy downloading is thrown away, one in Review stays. Gone already is fine.
    func stopHunt(_ id: String) async throws {
        do { try await call("DELETE", "/hunts/\(id.pathEscaped)") } catch APIError.server(status: 404, code: _, message: _) {}
    }

    /// 409 `already-downloading` or `download-failed`, 404 `no-such-copy`.
    func pickCopy(_ id: String, candidateID: String) async throws -> Hunt {
        try await send("POST", "/hunts/\(id.pathEscaped)/pick", body: HuntPick(candidateId: candidateID))
    }

    /// Get the free copy on offer: 409 `no-free-copy`, `open-it-there` or `already-downloading`;
    /// 403 for anyone but whoever asked for it or an admin.
    func getFree(_ id: String) async throws -> Hunt {
        try await send("POST", "/hunts/\(id.pathEscaped)/free")
    }

    /// Not now: that source isn't offered for this album again.
    func declineFree(_ id: String) async throws -> Hunt {
        try await send("DELETE", "/hunts/\(id.pathEscaped)/free")
    }

    /// Search again now. 409 `busy` while it's already searching or downloading.
    func retryHunt(_ id: String) async throws -> Hunt {
        try await send("POST", "/hunts/\(id.pathEscaped)/retry")
    }

    /// Fetch it with the server's outside downloader now; once per hunt, the picks on offer kept.
    /// 403 without the settings permission; 409 `no-command`, `tried`, `busy` or `not-on-deezer`;
    /// 429 `over-limit` for today.
    func fetchExternal(_ id: String) async throws -> Hunt {
        try await send("POST", "/hunts/\(id.pathEscaped)/external")
    }

    /// A playlist as the albums its songs are on. Slow: the server looks each song up, so this
    /// waits up to two minutes.
    func playlistAlbums(url: String) async throws -> PlaylistAlbums {
        let (_, data) = try await exchange(
            "GET", "/playlists/albums", query: [URLQueryItem(name: "url", value: url)], body: nil, slow: true)
        return try decode(PlaylistAlbums.self, data)
    }
}

// MARK: - Wishlist

extension DeluneAPI {
    func wishlist() async throws -> [WishlistItem] { try await get("/wishlist") }

    func addToWishlist(_ item: WishlistRequest) async throws -> WishlistItem {
        try await send("POST", "/wishlist", body: item)
    }

    func addToWishlist(_ items: [WishlistRequest]) async throws -> Int {
        let added: Added = try await send("POST", "/wishlist/batch", body: items)
        return added.added
    }

    func updateWishlist(_ id: String, _ update: WishlistUpdate) async throws -> WishlistItem {
        try await send("PATCH", "/wishlist/\(id.pathEscaped)", body: update)
    }

    func removeFromWishlist(_ id: String) async throws {
        try await call("DELETE", "/wishlist/\(id.pathEscaped)")
    }
}

// MARK: - Notifications

private struct Digest: Codable, Sendable { var weekly: Bool }

extension DeluneAPI {
    func notifications(since: Int64? = nil) async throws -> Inbox {
        try await get("/notifications", query: since.map { [URLQueryItem(name: "since", value: String($0))] } ?? [])
    }

    /// Whether the quieter notifications come once a week instead.
    func weeklyDigest() async throws -> Bool { try await get("/notifications/digest", as: Digest.self).weekly }

    func setWeeklyDigest(_ weekly: Bool) async throws {
        try await call("PUT", "/notifications/digest", body: Digest(weekly: weekly))
    }

    /// Everything when `ids` is nil.
    func markRead(_ ids: [String]?) async throws -> Inbox {
        try await send("POST", "/notifications/read", body: MarkRead(ids: ids))
    }

    func clearNotifications() async throws { try await call("DELETE", "/notifications") }

    /// `DELETE /api/v1/notifications/{id}`: one notification, gone; answers with what's left.
    func deleteNotification(_ id: String) async throws -> Inbox {
        try await send("DELETE", "/notifications/\(id.pathEscaped)")
    }

    func apnsStatus() async throws -> APNsStatus { try await get("/notifications/apns") }

    func registerAPNs(_ registration: APNsRegistration) async throws {
        try await call("POST", "/notifications/apns", body: registration)
    }

    func unregisterAPNs(token: String) async throws {
        try await call("DELETE", "/notifications/apns/\(token.pathEscaped)")
    }
}

// MARK: - Soulseek (admins)

extension DeluneAPI {
    /// Connection state, for the avatar's status dot.
    func soulseekStatus() async throws -> SoulseekStatus { try await get("/soulseek") }

    func soulseekStats() async throws -> SoulseekStats { try await get("/soulseek/stats") }

    func favourites() async throws -> [FavouriteUser] { try await get("/soulseek/favourites") }

    /// Private conversations and rooms.
    func chat() async throws -> ChatOverview { try await get("/soulseek/chat") }

    func soulseekUser(_ username: String) async throws -> SoulseekUser {
        try await get("/soulseek/users/\(username.pathEscaped)")
    }

    func uploads() async throws -> [SoulseekUpload] { try await get("/soulseek/uploads") }
}

// MARK: - Images

extension DeluneAPI {
    /// A person's profile picture, when they have one (`Me.avatar` is its version).
    func avatarAddress(for username: String, version: Int?) -> String? {
        version.map { "/api/v1/avatars/\(username.pathEscaped)?v=\($0)" }
    }
}
