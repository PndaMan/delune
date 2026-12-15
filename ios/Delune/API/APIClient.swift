import Foundation

enum APIError: Error, Sendable, Equatable, LocalizedError {
    /// The token was refused (401): sign in again.
    case unauthorized
    case server(status: Int, code: String, message: String)
    case offline
    case transport(String)
    case decoding(String)
    case notDelune

    var errorDescription: String? {
        switch self {
        case .unauthorized: "Sign in to continue."
        case .server(_, _, let message): message
        case .offline: "Can't reach your server right now."
        case .transport(let message): message
        case .decoding: "The server answered with something this app doesn't understand. Update the app?"
        case .notDelune: "That address isn't a delune server."
        }
    }

    var code: String? {
        if case .server(_, let code, _) = self { return code }
        return nil
    }

    static func from(_ error: any Error) -> APIError {
        if let error = error as? APIError { return error }
        if let error = error as? URLError {
            switch error.code {
            case .notConnectedToInternet, .networkConnectionLost, .cannotConnectToHost, .cannotFindHost,
                .timedOut, .dnsLookupFailed, .internationalRoamingOff, .dataNotAllowed, .secureConnectionFailed:
                return .offline
            default:
                return .transport(error.localizedDescription)
            }
        }
        if error is DecodingError { return .decoding(String(describing: error)) }
        return .transport(error.localizedDescription)
    }
}

/// One server, one token. Immutable and Sendable: the app makes a new one when either changes.
struct APIClient: Sendable {
    let base: URL
    let token: String?
    let session: URLSession

    static let userAgent: String = {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        // The server names devices from the user agent; "iPhone" makes it list this one as such.
        return "DeluneApp/\(version) (iPhone; iOS)"
    }()

    static let sharedSession: URLSession = {
        let config = URLSessionConfiguration.default
        // Bearer tokens only: never let a cookie stand in for (or outlive) the Keychain token.
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.timeoutIntervalForRequest = 20
        config.waitsForConnectivity = false
        config.httpAdditionalHeaders = ["User-Agent": userAgent]
        config.urlCache = URLCache(memoryCapacity: 16 << 20, diskCapacity: 128 << 20)
        return URLSession(configuration: config)
    }()

    /// For the few calls the server takes minutes over.
    static let slowSession: URLSession = {
        let config = URLSessionConfiguration.default
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.timeoutIntervalForRequest = 120
        config.waitsForConnectivity = false
        config.httpAdditionalHeaders = ["User-Agent": userAgent]
        config.urlCache = nil
        return URLSession(configuration: config)
    }()

    init(base: URL, token: String?, session: URLSession = APIClient.sharedSession) {
        self.base = base
        self.token = token
        self.session = session
    }

    // Configured once, then only read.
    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }()

    static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        return encoder
    }()

    // MARK: Building requests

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

    func request(_ method: String, _ path: String, query: [URLQueryItem] = [], body: Data? = nil) -> URLRequest {
        var request = URLRequest(url: url(path, query: query))
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        return request
    }

    // MARK: Sending

    private func perform(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch {
            throw APIError.from(error)
        }
        guard let http = response as? HTTPURLResponse else { throw APIError.transport("No HTTP response") }
        if http.statusCode == 401 { throw APIError.unauthorized }
        guard (200..<300).contains(http.statusCode) else { throw Self.failure(status: http.statusCode, data: data) }
        return (data, http)
    }

    static func failure(status: Int, data: Data) -> APIError {
        if let body = try? decoder.decode(ServerError.self, from: data) {
            return .server(status: status, code: body.code, message: body.message)
        }
        return .server(status: status, code: "http", message: "The server answered \(status).")
    }

    private static func encode(_ body: (any Encodable & Sendable)?) throws -> Data? {
        guard let body else { return nil }
        return try encoder.encode(body)
    }

    private func decode<T: Decodable>(_ type: T.Type, _ data: Data) throws -> T {
        do { return try Self.decoder.decode(T.self, from: data) } catch { throw APIError.from(error) }
    }

    func get<T: Decodable & Sendable>(_ path: String, query: [URLQueryItem] = [], as type: T.Type = T.self) async throws -> T {
        let (data, _) = try await perform(request("GET", path, query: query))
        return try decode(T.self, data)
    }

    func send<T: Decodable & Sendable>(
        _ method: String, _ path: String, body: (any Encodable & Sendable)? = nil, as type: T.Type = T.self
    ) async throws -> T {
        let encoded = try Self.encode(body)
        let (data, _) = try await perform(request(method, path, body: encoded))
        return try decode(T.self, data)
    }

    func call(_ method: String, _ path: String, body: (any Encodable & Sendable)? = nil) async throws {
        let encoded = try Self.encode(body)
        _ = try await perform(request(method, path, body: encoded))
    }

    // MARK: Session

    /// Where delune answers for `base` (after redirects, so the bearer header isn't dropped by a
    /// scheme change later), or nil when something else answers.
    static func probe(_ base: URL, timeout: TimeInterval = 4) async -> (URL, Health)? {
        let client = APIClient(base: base, token: nil)
        var request = client.request("GET", "/health")
        request.timeoutInterval = timeout
        guard let result = try? await sharedSession.data(for: request),
              let http = result.1 as? HTTPURLResponse, http.statusCode == 200,
              let health = try? decoder.decode(Health.self, from: result.0), health.name == "delune"
        else { return nil }
        let landed = http.url?.absoluteString ?? request.url?.absoluteString ?? base.absoluteString
        let root = landed.components(separatedBy: "/api/v1/health").first ?? base.absoluteString
        return (URL(string: root.hasSuffix("/") ? String(root.dropLast()) : root) ?? base, health)
    }

    func health() async throws -> Health { try await get("/health") }

    /// The signed-in person; nil when the token is missing or no longer valid.
    func currentSession() async throws -> Me? {
        let (data, _) = try await perform(request("GET", "/session"))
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

    // MARK: Search

    func classify(_ q: String) async throws -> Classification {
        try await get("/classify", query: [URLQueryItem(name: "q", value: q)])
    }

    func musicSearch(_ q: String) async throws -> MusicSearch {
        try await get("/music/search", query: [URLQueryItem(name: "q", value: q)])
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
    func search(_ q: String) -> AsyncThrowingStream<SearchEvent, any Error> {
        var request = self.request("GET", "/search", query: [URLQueryItem(name: "q", value: q)])
        request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 120
        return stream(request) { data in try? Self.decoder.decode(SearchEvent.self, from: Data(data.utf8)) }
    }

    /// `GET /api/v1/events`: topic names (`downloads`, `progress`, `notifications`, ... or `all`).
    func events() -> AsyncThrowingStream<String, any Error> {
        var request = self.request("GET", "/events")
        request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        // Keep-alive comments arrive every 15 s; anything much longer means the link is dead.
        request.timeoutInterval = 60
        return stream(request) { $0 }
    }

    private func stream<T: Sendable>(
        _ request: URLRequest, map: @escaping @Sendable (String) -> T?
    ) -> AsyncThrowingStream<T, any Error> {
        let session = self.session
        return AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    let (bytes, response) = try await session.bytes(for: request)
                    guard let http = response as? HTTPURLResponse else { throw APIError.transport("No HTTP response") }
                    if http.statusCode == 401 { throw APIError.unauthorized }
                    guard http.statusCode == 200 else {
                        var body = Data()
                        for try await byte in bytes {
                            body.append(byte)
                            if body.count > 16_384 { break }
                        }
                        throw Self.failure(status: http.statusCode, data: body)
                    }
                    try await SSEParser.read(bytes) { data in
                        if let value = map(data) { continuation.yield(value) }
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: APIError.from(error))
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    // MARK: Downloads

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
        let (data, http) = try await perform(request("GET", "/downloads/\(id.pathEscaped)/review"))
        if http.statusCode == 202 { return nil }
        return try decode(ReviewReport.self, data)
    }

    func importRelease(_ id: String) async throws -> ImportResult {
        try await send("POST", "/downloads/\(id.pathEscaped)/import")
    }

    func createRequest(_ request: NewRequest) async throws {
        try await call("POST", "/requests", body: request)
    }

    // MARK: Album hunts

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
        let body = try Self.encode(NavidromePlaylistRequest(url: url))
        var request = self.request("POST", "/playlists/navidrome", body: body)
        request.timeoutInterval = 120
        let slow = APIClient(base: base, token: token, session: Self.slowSession)
        let (data, _) = try await slow.perform(request)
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

    /// Search again now. 409 `busy` while it's already searching or downloading.
    func retryHunt(_ id: String) async throws -> Hunt {
        try await send("POST", "/hunts/\(id.pathEscaped)/retry")
    }

    /// A playlist as the albums its songs are on. Slow: the server looks each song up, so this
    /// waits up to two minutes.
    func playlistAlbums(url: String) async throws -> PlaylistAlbums {
        var request = self.request("GET", "/playlists/albums", query: [URLQueryItem(name: "url", value: url)])
        request.timeoutInterval = 120
        // The shared session gives up after 20 s without a byte; this answer can take far longer.
        let slow = APIClient(base: base, token: token, session: Self.slowSession)
        let (data, _) = try await slow.perform(request)
        return try decode(PlaylistAlbums.self, data)
    }

    // MARK: Wishlist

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

    // MARK: Notifications

    func notifications(since: Int64? = nil) async throws -> Inbox {
        try await get("/notifications", query: since.map { [URLQueryItem(name: "since", value: String($0))] } ?? [])
    }

    private struct Digest: Codable, Sendable { var weekly: Bool }

    /// Whether the quieter notifications come once a week instead.
    func weeklyDigest() async throws -> Bool { try await get("/notifications/digest", as: Digest.self).weekly }

    func setWeeklyDigest(_ weekly: Bool) async throws {
        try await call("PUT", "/notifications/digest", body: Digest(weekly: weekly))
    }

    /// Bytes per second by job id, measured on the server. Read without key conversion: the keys are ids.
    func downloadSpeeds() async throws -> [String: Double] {
        let (data, _) = try await perform(request("GET", "/downloads/speeds"))
        let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] ?? [:]
        return object.compactMapValues { ($0 as? NSNumber)?.doubleValue }
    }

    /// Everything when `ids` is nil.
    func markRead(_ ids: [String]?) async throws -> Inbox {
        try await send("POST", "/notifications/read", body: MarkRead(ids: ids))
    }

    func clearNotifications() async throws { try await call("DELETE", "/notifications") }

    func apnsStatus() async throws -> APNsStatus { try await get("/notifications/apns") }

    func registerAPNs(_ registration: APNsRegistration) async throws {
        try await call("POST", "/notifications/apns", body: registration)
    }

    func unregisterAPNs(token: String) async throws {
        try await call("DELETE", "/notifications/apns/\(token.pathEscaped)")
    }

    // MARK: Images

    /// Bytes for an image the server named. The token only goes to our own server, never a CDN.
    func imageData(_ url: URL) async throws -> Data {
        var request = URLRequest(url: url)
        if isOwnServer(url), let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        request.cachePolicy = .returnCacheDataElseLoad
        let (data, _) = try await perform(request)
        return data
    }
}

extension String {
    var pathEscaped: String {
        addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? self
    }
}
