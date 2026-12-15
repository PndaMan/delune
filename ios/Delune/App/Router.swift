import Foundation
import Observation

enum AppTab: String, Hashable, Sendable {
    case search, downloads, review, inbox
}

/// Where a web-UI path from a notification lands in the app.
enum Destination: Equatable, Sendable {
    case tab(AppTab)
    case wishlist
    case settings

    /// Maps a web-UI path (APNs `link`, inbox items) or a `delune://open/<path>` link (ntfy):
    /// `review` → Review, `downloads` and `requests` → Downloads, `wishlist` → the wishlist,
    /// anything else → Search.
    static func from(link: String?) -> Destination {
        guard var path = link?.trimmingCharacters(in: .whitespaces), !path.isEmpty else { return .tab(.search) }
        if path.lowercased().hasPrefix("delune:") {
            // delune://open/review: host "open", path "/review". delune:open/review: path "open/review".
            guard let components = URLComponents(string: path) else { return .tab(.search) }
            var segments = components.path.split(separator: "/").map(String.init)
            if let host = components.host, !host.isEmpty { segments.insert(host, at: 0) }
            guard segments.first?.lowercased() == "open" else { return .tab(.search) }
            path = "/" + segments.dropFirst().joined(separator: "/")
            if let query = components.percentEncodedQuery { path += "?" + query }
        } else if let url = URL(string: path), url.scheme != nil {
            // Full URLs (a server might send its public address) count by their path.
            path = url.path + (url.query.map { "?" + $0 } ?? "")
        }
        path = path.lowercased()
        if !path.hasPrefix("/") { path = "/" + path }
        if matches(path, "/review") { return .tab(.review) }
        if matches(path, "/downloads") || matches(path, "/requests") { return .tab(.downloads) }
        if matches(path, "/wishlist") { return .wishlist }
        if matches(path, "/settings") { return .settings }
        // The web UI opens the wishlist as `/?wishlist=true`.
        if path.contains("wishlist=") { return .wishlist }
        return .tab(.search)
    }

    private static func matches(_ path: String, _ prefix: String) -> Bool {
        path == prefix || path.hasPrefix(prefix + "/") || path.hasPrefix(prefix + "?")
    }
}

/// The one place navigation is decided, so notifications (even at cold launch) can steer the UI.
@MainActor
@Observable
final class Router {
    static let shared = Router()

    var tab: AppTab = .search
    var showingWishlist = false
    var showingSettings = false
    /// Set by the Deezer album sheet's "Find on Soulseek"; the search screen picks it up.
    var pendingSearch: String? = nil
    /// Bumped whenever something sends people to Downloads, so it shows its hunts first.
    private(set) var huntsFocus = 0
    /// A `delune://connect` link opened while already paired: offer to switch.
    var pendingServer: String? = nil

    func open(link: String?) {
        go(Destination.from(link: link))
    }

    func go(_ destination: Destination) {
        showingSettings = false
        switch destination {
        case .tab(let tab):
            showingWishlist = false
            self.tab = tab
            if tab == .downloads { huntsFocus += 1 }
        case .wishlist:
            tab = .downloads
            showingWishlist = true
        case .settings:
            showingWishlist = false
            showingSettings = true
        }
    }

    func search(_ query: String) {
        pendingSearch = query
        showingWishlist = false
        tab = .search
    }
}
