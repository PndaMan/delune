import Foundation

/// `delune://open/...` links the widgets, the Control Center control and shortcuts open. The app
/// reads them in `Destination.from(link:)`.
enum DeluneLink {
    /// Straight into listening.
    static let identify = make("identify")
    static let downloads = make("downloads")
    static let review = make("review")
    static let explore = make("explore")
    /// New and upcoming releases from followed artists.
    static let radar = make("radar")
    /// Library › Upgrades (the web's `/settings/library`).
    static let upgrades = make("settings/library")

    /// One Explore pick's page.
    static func pick(_ id: String) -> URL { make("explore", query: [URLQueryItem(name: "pick", value: id)]) }

    /// A catalogue album's page in Search: the web's own path (`/album/<artist>/<title>`, "-" for
    /// no artist), so the same link opens the album's page on the web too.
    static func album(artist: String?, title: String) -> URL {
        let artist = artist?.trimmingCharacters(in: .whitespaces).isEmpty == false ? artist! : "-"
        var components = URLComponents()
        components.scheme = "delune"
        components.host = "open"
        components.percentEncodedPath = "/album/" + segment(artist) + "/" + segment(title)
        return components.url ?? make("album")
    }

    /// One path segment, with "/" escaped too.
    private static func segment(_ text: String) -> String {
        var allowed = CharacterSet.urlPathAllowed
        allowed.remove(charactersIn: "/?#")
        return text.addingPercentEncoding(withAllowedCharacters: allowed) ?? text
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
    static let followed = "delune.followed"
    static let week = "delune.week"
    static let upgrades = "delune.upgrades"

    /// The ones that draw from the snapshot.
    static let fed = [downloads, pick, recent, followed, week, upgrades]
}
