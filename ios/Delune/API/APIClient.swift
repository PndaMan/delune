import Foundation

enum APIError: Error, Sendable, Equatable, LocalizedError {
    /// The token was refused (401): sign in again.
    case unauthorized
    case server(status: Int, code: String, message: String)
    case offline
    case transport(String)
    case decoding(String)
    case notDelune
    /// The task was cancelled (the screen went away, or a newer request replaced it). Not a failure
    /// to show anyone.
    case cancelled

    /// One short line a person can read. Never a Swift, HTTP or JSON description.
    var errorDescription: String? {
        switch self {
        case .unauthorized: "Sign in to continue."
        case .server(let status, let code, let message): Self.line(status: status, code: code, message: message)
        case .offline: "Can't reach your server."
        case .transport(let message): message
        case .decoding: "This needs a newer version of the app."
        case .notDelune: "That address isn't a delune server."
        case .cancelled: "Stopped."
        }
    }

    var code: String? {
        if case .server(_, let code, _) = self { return code }
        return nil
    }

    /// The kind of error for a problem report; never its message.
    var reportCode: String {
        switch self {
        case .server(_, let code, _): code
        case .decoding: "decoding"
        case .transport: "transport"
        case .unauthorized, .offline, .notDelune, .cancelled: String(describing: self)
        }
    }

    var isCancelled: Bool { self == .cancelled }

    /// Worth trying again as it is: the server couldn't be reached, was busy or broke. A refusal
    /// (no permission, over a limit, already going, an older server) gives the same answer again,
    /// so it only shows its reason, or the button that fixes it.
    var isTransient: Bool {
        switch self {
        case .offline, .transport: true
        case .server(let status, let code, _):
            code != Self.outdatedServer && (status == 408 || status == 429 || status >= 500 || status == 0)
        case .unauthorized, .decoding, .notDelune, .cancelled: false
        }
    }

    /// The server doesn't have this route: it's an older build.
    static let outdatedServer = "outdated-server"
    var needsNewerServer: Bool { code == Self.outdatedServer }
    /// What an older server's missing route says; it links to About › Server, which has the version.
    static let outdatedLine = "Needs a newer delune server."
    static func isOutdatedLine(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed == outdatedLine || trimmed == String(outdatedLine.dropLast())
    }

    /// Whether `error` is worth trying again as it is (`isTransient`).
    static func isTransient(_ error: any Error) -> Bool { from(error).isTransient }

    /// What to show for any error: `APIError.message(error)`.
    static func message(_ error: any Error) -> String {
        from(error).localizedDescription
    }

    /// The server's own words when it sent some; otherwise a line for the status.
    static func line(status: Int, code: String, message: String) -> String {
        switch code {
        // The server's text for these carries the Soulseek library's own error after a colon.
        case "soulseek-unavailable", "soulseek-offline": return "Soulseek isn't connected."
        case "soulseek-not-configured": return "Soulseek isn't set up."
        // A route this server doesn't have yet: an older build. Only updating it helps.
        case outdatedServer: return outdatedLine
        case "http": break
        default:
            let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty { return trimmed }
        }
        switch status {
        case 403: return "You don't have permission for that."
        case 404, 410: return "That isn't there any more."
        case 408, 429: return "Your server is busy. Try again in a moment."
        case 502, 503, 504: return "Can't reach your server."
        case 500...: return "Something went wrong on your server."
        default: return "That didn't work. Try again."
        }
    }

    static func from(_ error: any Error) -> APIError {
        if let error = error as? APIError { return error }
        if error is CancellationError { return .cancelled }
        if let error = error as? URLError {
            switch error.code {
            case .cancelled:
                return .cancelled
            case .notConnectedToInternet, .networkConnectionLost, .cannotConnectToHost, .cannotFindHost,
                .timedOut, .dnsLookupFailed, .internationalRoamingOff, .dataNotAllowed, .secureConnectionFailed:
                return .offline
            case .serverCertificateUntrusted, .serverCertificateHasBadDate, .serverCertificateNotYetValid,
                .serverCertificateHasUnknownRoot, .clientCertificateRejected, .clientCertificateRequired:
                return .transport("Your server's certificate isn't trusted.")
            case .appTransportSecurityRequiresSecureConnection:
                return .transport("Use an https address for your server.")
            default:
                return .transport("Couldn't talk to your server. Try again.")
            }
        }
        if error is DecodingError { return .decoding(String(describing: error)) }
        return .transport("Something went wrong. Try again.")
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
        #if !canImport(FoundationNetworking)
        config.waitsForConnectivity = false
        #endif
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
        #if !canImport(FoundationNetworking)
        config.waitsForConnectivity = false
        #endif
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

    /// `quiet`: problem reports only mention it if it fails.
    private func perform(
        _ request: URLRequest, session: URLSession? = nil, quiet: Bool = false
    ) async throws -> (Data, HTTPURLResponse) {
        let logged = began(request)
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await (session ?? self.session).data(for: request)
        } catch {
            ReportLog.shared.ended(logged, code: Self.reportCode(error), quiet: quiet)
            throw APIError.from(error)
        }
        ReportLog.shared.ended(logged, status: (response as? HTTPURLResponse)?.statusCode, quiet: quiet)
        guard let http = response as? HTTPURLResponse else { throw APIError.transport("Couldn't talk to your server. Try again.") }
        if http.statusCode == 401 { throw APIError.unauthorized }
        guard (200..<300).contains(http.statusCode) else { throw Self.failure(status: http.statusCode, data: data) }
        return (data, http)
    }

    /// Notes the request for problem reports: its method and its path's pattern, nothing else.
    private func began(_ request: URLRequest) -> Int {
        // Covers may come from another site; which one says nothing about delune.
        let path = request.url.flatMap { isOwnServer($0) ? $0.path(percentEncoded: true) : nil }
        return ReportLog.shared.began(request.httpMethod ?? "GET", path ?? "/")
    }

    /// Why nothing came back, as a code: `url-1001` is a timeout.
    static func reportCode(_ error: any Error) -> String {
        guard let error = error as? URLError else { return error is CancellationError ? "cancelled" : "transport" }
        return error.code == .cancelled ? "cancelled" : "url\(error.code.rawValue)"
    }

    static func failure(status: Int, data: Data) -> APIError {
        if let body = try? decoder.decode(ServerError.self, from: data) {
            return .server(status: status, code: body.code, message: body.message)
        }
        // `PUT /setup` refuses with its checks, one of which failed: its reason is the message.
        if status == 422, let checks = try? decoder.decode(SetupCheck.self, from: data), let why = checks.refusal {
            return .server(status: status, code: "check-failed", message: why)
        }
        // A bare 404 or 405 is a route this server doesn't have yet.
        if status == 404 || status == 405 { return .server(status: status, code: APIError.outdatedServer, message: "") }
        return .server(status: status, code: "http", message: "")
    }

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
}

// MARK: - DeluneAPI over HTTP

extension APIClient: DeluneAPI {
    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        var request = self.request(method, path, query: query, body: body)
        if slow { request.timeoutInterval = 120 }
        // The shared session gives up after 20 s without a byte; slow answers can take far longer.
        let (data, http) = try await perform(request, session: slow ? Self.slowSession : nil)
        return (http.statusCode, data)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        var built = self.request("GET", path, query: query)
        built.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        built.timeoutInterval = timeout
        let request = built
        let session = self.session
        let logged = began(request)
        return AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    let (bytes, response) = try await session.bytes(for: request)
                    ReportLog.shared.ended(logged, status: (response as? HTTPURLResponse)?.statusCode)
                    guard let http = response as? HTTPURLResponse else { throw APIError.transport("Couldn't talk to your server. Try again.") }
                    if http.statusCode == 401 { throw APIError.unauthorized }
                    guard http.statusCode == 200 else {
                        var body = Data()
                        for try await byte in bytes {
                            body.append(byte)
                            if body.count > 16_384 { break }
                        }
                        throw Self.failure(status: http.statusCode, data: body)
                    }
                    try await SSEParser.read(bytes) { data in continuation.yield(data) }
                    continuation.finish()
                } catch {
                    // Only if it never opened: a stream that closes later has been noted already.
                    ReportLog.shared.ended(logged, code: Self.reportCode(error))
                    continuation.finish(throwing: APIError.from(error))
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    /// Bytes for an image the server named. The token only goes to our own server, never a CDN.
    func imageData(_ url: URL) async throws -> Data {
        var request = URLRequest(url: url)
        if isOwnServer(url), let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        request.cachePolicy = .returnCacheDataElseLoad
        let (data, _) = try await perform(request, quiet: true)
        return data
    }
}

extension String {
    var pathEscaped: String {
        addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? self
    }
}
