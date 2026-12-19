import Foundation

/// `delune://open/...` links the widgets, the Control Center control and shortcuts open. The app
/// reads them in `Destination.from(link:)`.
enum DeluneLink {
    /// Straight into listening.
    static let identify = make("identify")
    static let downloads = make("downloads")
    static let review = make("review")
    static let explore = make("explore")

    /// One Explore pick's page.
    static func pick(_ id: String) -> URL { make("explore", query: [URLQueryItem(name: "pick", value: id)]) }

    /// A catalogue album's page in Search.
    static func album(artist: String?, title: String) -> URL {
        var query = [URLQueryItem(name: "title", value: title)]
        if let artist, !artist.isEmpty { query.insert(URLQueryItem(name: "artist", value: artist), at: 0) }
        return make("album", query: query)
    }

    private static func make(_ path: String, query: [URLQueryItem] = []) -> URL {
        var components = URLComponents()
        components.scheme = "delune"
        components.host = "open"
        components.path = "/" + path
        if !query.isEmpty { components.queryItems = query }
        // Built from constants and escaped query items, so this can't fail.
        return components.url ?? URL(fileURLWithPath: "/")
    }
}

/// Widget and control kinds. The app reloads these when it writes a new snapshot.
enum WidgetKind {
    static let downloads = "delune.downloads"
    static let pick = "delune.pick"
    static let recent = "delune.recent"
    static let identify = "delune.identify"
    static let identifyControl = "delune.identify.control"

    /// The ones that draw from the snapshot.
    static let fed = [downloads, pick, recent]
}
