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
        return try DemoFixtures.respond(to: request)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        let path = Self.trim(path)
        let events: [(delay: Duration, data: String)]
        if path == "/search" {
            events = DemoFixtures.searchEvents(for: query.first { $0.name == "q" }?.value ?? "")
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
