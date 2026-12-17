import Foundation

/// A pretend delune server: every request is answered from `DemoFixtures`, covers are drawn by
/// `DemoCovers`, and nothing touches the network.
struct DemoAPI: DeluneAPI {
    let base = URL(string: "http://demo.delune.invalid")!
    let token: String? = "demo"

    /// A little latency, so loading states and animations look like they do for real.
    var latency: Duration = .milliseconds(120)

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        try await Task.sleep(for: latency)
        let request = DemoRequest(method: method, path: Self.trim(path), query: query, body: body)
        if let failure = DemoMode.screen?.failure {
            if let error = failure.error(method: method, path: request.path) { throw error }
            if case .empty = failure, method == "GET" { return Self.emptied(try DemoFixtures.respond(to: request)) }
            if case .soulseekDown = failure, method == "GET", request.path == "/soulseek" {
                return (200, Data(#"{"state":"reconnecting","username":"moonlit","message":"Reconnecting to Soulseek","public_ip":null,"listen_port":2234,"reachable":false,"port_mapping":{"state":"off","external_ip":null,"message":null}}"#.utf8))
            }
        }
        return try DemoFixtures.respond(to: request)
    }

    /// For `-demo-screen` empty cases: every list in the answer comes back with nothing in it.
    private static func emptied(_ answer: (status: Int, data: Data)) -> (status: Int, data: Data) {
        guard answer.data.first == UInt8(ascii: "[") else { return answer }
        return (answer.status, Data("[]".utf8))
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        let path = Self.trim(path)
        let events: [(delay: Duration, data: String)]
        let failure = DemoMode.screen?.failure
        if path == "/search", case .soulseekDown = failure {
            events = [(.milliseconds(300), #"{"type":"failed","error":{"code":"soulseek-unavailable","message":"Can't search right now: not logged in."}}"#)]
        } else if path == "/search", case .empty = failure {
            let q = query.first { $0.name == "q" }?.value ?? ""
            let quoted = (try? APIClient.encoder.encode(q)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
            events = [
                (.milliseconds(150), #"{"type":"started","query":\#(quoted),"timeout_secs":20}"#),
                (.milliseconds(900), #"{"type":"finished","peers":0,"candidates":0}"#),
            ]
        } else if case .offline = failure {
            return AsyncThrowingStream { $0.finish(throwing: APIError.offline) }
        } else if path == "/search" {
            events = DemoFixtures.searchEvents(
                for: query.first { $0.name == "q" }?.value ?? "",
                exact: query.contains { $0.name == "exact" && $0.value == "true" })
        } else {
            // `/events` and anything else: open and quiet until cancelled, like an idle server.
            events = []
        }
        let endsWhenDone = path == "/search"
        return AsyncThrowingStream { continuation in
            let task = Task {
                for event in events {
                    try? await Task.sleep(for: event.delay)
                    if Task.isCancelled { break }
                    continuation.yield(event.data)
                }
                if endsWhenDone {
                    continuation.finish()
                } else {
                    while !Task.isCancelled { try? await Task.sleep(for: .seconds(3600)) }
                    continuation.finish()
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    /// Every piece arrives whole.
    func sendPiece(_ path: String, query: [URLQueryItem], bytes: Data) async throws -> (status: Int, data: Data) {
        try await Task.sleep(for: latency)
        let offset = query.first { $0.name == "offset" }?.value.flatMap { Int64($0) } ?? 0
        return (200, try APIClient.encoder.encode(UploadReceived(received: offset + Int64(bytes.count))))
    }

    func imageData(_ url: URL) async throws -> Data {
        guard let data = DemoCovers.png(for: url) else {
            throw APIError.server(status: 404, code: "not-found", message: "No such image.")
        }
        return data
    }

    /// `/api/v1/downloads` → `/downloads`.
    private static func trim(_ path: String) -> String {
        path.hasPrefix("/api/v1") ? String(path.dropFirst("/api/v1".count)) : path
    }
}

/// One request, as the fixtures see it.
struct DemoRequest: Sendable {
    var method: String
    /// Without `/api/v1`, e.g. `/downloads/job-1/review`.
    var path: String
    var query: [URLQueryItem]
    var body: Data?

    func value(_ name: String) -> String? { query.first { $0.name == name }?.value }

    /// The path's segments, e.g. `["downloads", "job-1", "review"]`.
    var segments: [String] { path.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) } }
}
