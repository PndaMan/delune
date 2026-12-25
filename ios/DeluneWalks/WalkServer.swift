import Foundation

/// The throwaway server the app is walked against (ios/walks/server.py), asked directly: what a page should
/// show, and whether what the app did really happened.
struct WalkServer: Sendable {
    let base: URL
    let token: String
    let navidrome: URL
    /// Who asks Navidrome, as the query its Subsonic API takes.
    let listener: String
    /// Albums library.py gave no year, no cover, a tiny one, numbers for titles or no album artist.
    let untagged: Int

    /// How the server behaves: each is the same delune behind its own port (ios/walks/proxy.py).
    enum Mood: String {
        case well = "WALK_BASE_URL"
        case slow = "WALK_SLOW_URL"
        case failing = "WALK_FAILING_URL"
        case older = "WALK_OLDER_URL"
    }

    struct Missing: Error, CustomStringConvertible {
        let description: String
    }

    init(_ mood: Mood = .well) throws {
        func value(_ name: String) throws -> String {
            guard let value = ProcessInfo.processInfo.environment[name], !value.isEmpty else {
                throw Missing(description: "\(name) isn't set: start the server with ios/walks/server.py")
            }
            return value
        }
        func address(_ name: String) throws -> URL {
            guard let url = URL(string: try value(name)) else { throw Missing(description: "\(name) isn't an address") }
            return url
        }
        base = try address(mood.rawValue)
        token = try value("WALK_TOKEN")
        navidrome = try address("WALK_NAVIDROME_URL")
        listener = try value("WALK_NAVIDROME_TOKEN")
        untagged = Int(try value("WALK_UNTAGGED")) ?? 0
    }

    private func json(_ request: URLRequest) async throws -> Any {
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else {
            throw Missing(description: "\(request.url?.path ?? "") answered \(status)")
        }
        return try JSONSerialization.jsonObject(with: data, options: .fragmentsAllowed)
    }

    /// `GET /api/v1<path>`.
    func get(_ path: String) async throws -> Any {
        guard let url = URL(string: base.absoluteString + "/api/v1" + path) else { throw Missing(description: path) }
        var request = URLRequest(url: url, timeoutInterval: 120)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return try await json(request)
    }

    /// The names in `list` at `path`, by their `field`, in the server's order.
    func names(_ path: String, _ list: String, _ field: String, kinds: Set<String> = []) async throws -> [String] {
        let rows = (try await get(path) as? [String: Any])?[list] as? [[String: Any]] ?? []
        return rows.filter { kinds.isEmpty || kinds.contains($0["kind"] as? String ?? "") }.compactMap { $0[field] as? String }
    }

    /// How many are in `list` at `path`.
    func count(_ path: String, _ list: String, kinds: Set<String> = []) async throws -> Int {
        let rows = (try await get(path) as? [String: Any])?[list] as? [[String: Any]] ?? []
        return rows.filter { kinds.isEmpty || kinds.contains($0["kind"] as? String ?? "") }.count
    }

    struct Download: Sendable {
        let title: String
        let status: String
    }

    func downloads() async throws -> [Download] {
        (try await get("/downloads") as? [[String: Any]] ?? []).map {
            Download(title: $0["title"] as? String ?? "", status: $0["status"] as? String ?? "")
        }
    }

    struct Album: Sendable, CustomStringConvertible {
        let artist: String
        let year: Int
        let songs: Int
        var description: String { "\(artist), \(year), \(songs) songs" }
    }

    /// The albums Navidrome shows under exactly this name: what someone's player will list.
    func navidromeAlbums(named name: String) async throws -> [Album] {
        var parts = URLComponents(url: navidrome.appending(path: "rest/search3"), resolvingAgainstBaseURL: false)
        parts?.percentEncodedQuery = listener
        parts?.queryItems?.append(contentsOf: [URLQueryItem(name: "query", value: name), URLQueryItem(name: "albumCount", value: "50")])
        guard let url = parts?.url else { throw Missing(description: "search3") }
        let answer = (try await json(URLRequest(url: url)) as? [String: Any])?["subsonic-response"] as? [String: Any]
        let albums = (answer?["searchResult3"] as? [String: Any])?["album"] as? [[String: Any]] ?? []
        return albums.filter { $0["name"] as? String == name }.map {
            Album(artist: $0["artist"] as? String ?? "", year: $0["year"] as? Int ?? 0, songs: $0["songCount"] as? Int ?? 0)
        }
    }
}
