import Foundation

// Endpoints the web's search has that the app now uses too: a song's words, an album on
// Bandcamp, a SoundCloud track's free download, and fetching a link with the server's own
// program (web: music.ts, bandcamp.ts, soundcloud.ts, external.ts).

// MARK: - Types

/// `GET /api/v1/music/lyrics`: LRCLIB's words, timed (LRC) or plain.
struct Lyrics: Codable, Sendable, Equatable {
    var synced: String?
    var plain: String?
}

/// `GET /api/v1/bandcamp/release`: an album on Bandcamp, to buy there or fetch again.
struct BandcampOffer: Codable, Sendable, Equatable {
    var url: String
    var title: String
    var artist: String
    var price: Double?
    var currency: String?
    var nameYourPrice: Bool
    var owned: Bool
    /// The purchase id, when it's yours.
    var purchase: String?
}

/// `GET /api/v1/soundcloud/track`.
struct SoundcloudTrackDetail: Codable, Sendable, Equatable {
    var title: String
    var artist: String
    var url: String
    var artwork: String?
    var durationSecs: Double?
    var album: String?
    /// Where the artist gives it away, if they do.
    var freeDownload: String?
}

/// `GET /api/v1/external`: the outside downloader the server hands links to. The secret
/// never comes back; `secretSet` says there is one. Newer fields are optional for older servers.
struct ExternalSource: Codable, Sendable, Equatable {
    var enabled: Bool
    var program: String
    var arguments: [String]
    /// "command" or "webhook".
    var mode: String? = nil
    var checkArguments: [String]? = nil
    var webhookUrl: String? = nil
    var secretSet: Bool? = nil
    var name: String? = nil
    var customName: String? = nil
    var fallback: Bool? = nil
    var fallbackPerDay: Int? = nil

    var isWebhook: Bool { mode == "webhook" }
    /// What to call it: the server's name for it, or the program's file name. Never a path.
    var displayName: String {
        if let name, !name.isEmpty { return name }
        return program.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? program
    }
    /// Switched on and able to fetch.
    var ready: Bool { enabled && !(isWebhook ? webhookUrl ?? "" : program).isEmpty }
}

/// `PUT /api/v1/external`. `secret` nil keeps the saved one; "" removes it.
struct ExternalSourceUpdate: Encodable, Sendable {
    var enabled: Bool
    var mode: String
    var program: String
    var arguments: [String]
    var checkArguments: [String]
    var webhookUrl: String
    var secret: String?
    var name: String?
    var fallback: Bool
    var fallbackPerDay: Int?
}

/// `POST /api/v1/external/test`: one short line.
struct ExternalTest: Codable, Sendable, Equatable {
    var ok: Bool
    var line: String
}

private struct FetchLinkRequest: Encodable, Sendable {
    var url: String
    var title: String
    var artist: String?
    /// One song on Deezer: the server makes the song's link (never its album's).
    var deezerTrackId: Int64? = nil
    /// The library album that lacks it: it goes in there, whatever edition it names.
    var targetAlbum: TargetAlbum? = nil
}

private struct BandcampDownloadRequest: Encodable, Sendable {
    var format: String?
}

// MARK: - Endpoints

extension DeluneAPI {
    /// nil when LRCLIB has nothing for the song.
    func lyrics(artist: String?, title: String, durationSecs: Double?) async throws -> Lyrics? {
        var query = [URLQueryItem(name: "artist", value: artist ?? ""), URLQueryItem(name: "title", value: title)]
        if let durationSecs, durationSecs > 0 {
            query.append(URLQueryItem(name: "duration_secs", value: String(Int(durationSecs.rounded()))))
        }
        return try await Self.missingIsNil { try await get("/music/lyrics", query: query) }
    }

    /// nil when the album isn't on Bandcamp.
    func bandcampOffer(artist: String, album: String) async throws -> BandcampOffer? {
        try await Self.missingIsNil {
            try await get("/bandcamp/release", query: [
                URLQueryItem(name: "artist", value: artist), URLQueryItem(name: "album", value: album),
            ])
        }
    }

    /// Fetches a bought album's files from Bandcamp, as FLAC.
    func downloadPurchase(_ id: String) async throws -> DownloadJob {
        let path = id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? id
        return try await send("POST", "/bandcamp/purchases/\(path)/download", body: BandcampDownloadRequest(format: nil))
    }

    /// nil when SoundCloud doesn't know the track.
    func soundcloudTrack(url: String) async throws -> SoundcloudTrackDetail? {
        guard let path = SoundcloudPath.of(url) else { return nil }
        return try await Self.missingIsNil { try await get("/soundcloud/track", query: [URLQueryItem(name: "path", value: path)]) }
    }

    func externalSource() async throws -> ExternalSource {
        try await get("/external")
    }

    func saveExternalSource(_ update: ExternalSourceUpdate) async throws -> ExternalSource {
        try await send("PUT", "/external", body: update)
    }

    /// Tries the saved downloader without fetching anything.
    func testExternalSource() async throws -> ExternalTest {
        try await send("POST", "/external/test")
    }

    /// Runs the server's program for a link; what it fetches waits in review.
    func fetchWithCommand(url: String, title: String, artist: String?) async throws -> DownloadJob {
        try await send("POST", "/external/fetch", body: FetchLinkRequest(url: url, title: title, artist: artist))
    }

    /// The server's program fetches one song, by its Deezer id; what it gets waits in review.
    func fetchTrack(deezerId: Int64, title: String, artist: String?, joins: TargetAlbum? = nil) async throws -> DownloadJob {
        try await send("POST", "/external/fetch",
                       body: FetchLinkRequest(url: "", title: title, artist: artist, deezerTrackId: deezerId, targetAlbum: joins))
    }

    /// A 404 is an answer ("not there"), not a failure.
    fileprivate static func missingIsNil<T: Sendable>(_ request: () async throws -> T) async throws -> T? {
        do {
            return try await request()
        } catch APIError.server(let status, let code, _) where status == 404 && code != APIError.outdatedServer {
            // Not found is an answer; a server too old to have the route is an error.
            return nil
        }
    }
}

// MARK: - Helpers

/// `https://soundcloud.com/flume/never-be-like-you` → `flume/never-be-like-you` (web: useSoundcloudTrack).
enum SoundcloudPath {
    static func of(_ url: String) -> String? {
        guard let components = URLComponents(string: url.trimmingCharacters(in: .whitespacesAndNewlines)),
              let host = components.host?.lowercased(),
              ["soundcloud.com", "www.soundcloud.com", "m.soundcloud.com"].contains(host) else { return nil }
        let path = components.path.split(separator: "/").joined(separator: "/")
        return path.isEmpty ? nil : path
    }
}

/// A song's words as lines, then verses (web: plainFrom, verses).
enum LyricsText {
    /// Plain words when there are some, else the timed ones without their `[00:12.34]` stamps.
    static func lines(_ lyrics: Lyrics) -> [String] {
        let text = lyrics.plain ?? lyrics.synced ?? ""
        return text.components(separatedBy: "\n").map { line in
            var words = Substring(line)
            if let range = line.range(of: #"^\[\d+:\d+(\.\d+)?\]\s*"#, options: .regularExpression) {
                words = line[range.upperBound...]
            }
            while let last = words.last, last.isWhitespace { words.removeLast() }
            return String(words)
        }
    }

    /// Blank lines end one verse and start the next.
    static func verses(_ lines: [String]) -> [[String]] {
        var found: [[String]] = [[]]
        for line in lines {
            if !line.trimmingCharacters(in: .whitespaces).isEmpty {
                found[found.count - 1].append(line)
            } else if !found[found.count - 1].isEmpty {
                found.append([])
            }
        }
        return found.filter { !$0.isEmpty }
    }
}

/// "£7", "$5 or more", "Name your price" (web: BandcampOfferLine).
enum BandcampPrice {
    static func text(_ offer: BandcampOffer) -> String? {
        guard let price = offer.price else { return nil }
        if offer.nameYourPrice {
            return price > 0 ? "\(format(price, offer.currency)) or more" : "Name your price"
        }
        return format(price, offer.currency)
    }

    static func format(_ price: Double, _ currency: String?) -> String {
        guard let currency, !currency.isEmpty else {
            return price.rounded() == price ? String(Int(price)) : String(format: "%.2f", price)
        }
        return price.formatted(.currency(code: currency).precision(.fractionLength(price.rounded() == price ? 0 : 2)))
    }
}
