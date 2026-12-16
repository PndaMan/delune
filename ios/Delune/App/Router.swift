import Foundation
import Observation

/// The tabs, in order. Soulseek shows only for people who manage delune.
enum AppTab: String, Hashable, Sendable, CaseIterable {
    case search, downloads, review, soulseek, settings
}

/// Sheets over whichever tab is showing.
enum AppSheet: String, Identifiable, Sendable {
    /// The bell in the top bar.
    case inbox
    case wishlist
    /// From the avatar menu.
    case history
    var id: String { rawValue }
}

/// Where a web-UI path from a notification lands in the app.
enum Destination: Equatable, Sendable {
    case tab(AppTab)
    case wishlist
    case inbox
    case history
    /// New releases from followed artists, in the Search tab.
    case radar
    /// A part of the Soulseek tab, or a conversation, room or person in it.
    case soulseek(SoulseekLink)

    /// Maps a web-UI path (APNs `link`, inbox items) or a `delune://open/<path>` link (ntfy):
    /// `review` → Review, `downloads` and `requests` → Downloads, `soulseek` → Soulseek,
    /// `settings` → Settings, `wishlist` → the wishlist, `history` → History, `radar` → new
    /// releases, `notifications` → the inbox, anything else → Search.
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
        if !path.hasPrefix("/") { path = "/" + path }
        let original = path
        path = path.lowercased()
        if matches(path, "/review") { return .tab(.review) }
        if matches(path, "/downloads") || matches(path, "/requests") { return .tab(.downloads) }
        if matches(path, "/soulseek") { return SoulseekLink.from(path: original).map { .soulseek($0) } ?? .tab(.soulseek) }
        if matches(path, "/settings") { return .tab(.settings) }
        if matches(path, "/wishlist") { return .wishlist }
        if matches(path, "/history") { return .history }
        if matches(path, "/radar") { return .radar }
        if matches(path, "/notifications") || matches(path, "/inbox") { return .inbox }
        // The web UI opens the wishlist as `/?wishlist=true`.
        if path.contains("wishlist=") { return .wishlist }
        return .tab(.search)
    }

    private static func matches(_ path: String, _ prefix: String) -> Bool {
        path == prefix || path.hasPrefix(prefix + "/") || path.hasPrefix(prefix + "?")
    }
}

/// Where in the Soulseek tab a web path points: `/soulseek/messages/<user>` opens that conversation,
/// `/soulseek/rooms/<room>` that room, `/soulseek/users/<user>` their shares, and
/// `/soulseek/messages`, `/rooms` or `/uploads` that part. Names keep their case.
enum SoulseekLink: Equatable, Sendable {
    case section(SoulseekSection)
    case conversation(String)
    case room(String)
    case user(String)

    /// nil for plain `/soulseek` (or anything it doesn't know): the tab as it was.
    static func from(path: String) -> SoulseekLink? {
        let bare = path.split(separator: "?", maxSplits: 1).first.map(String.init) ?? path
        let segments = bare.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) }
        guard segments.count >= 2, segments[0].lowercased() == "soulseek" else { return nil }
        let name = segments.count >= 3 ? segments[2].trimmingCharacters(in: .whitespaces) : ""
        switch segments[1].lowercased() {
        case "messages": return name.isEmpty ? .section(.messages) : .conversation(name)
        case "rooms": return name.isEmpty ? .section(.rooms) : .room(name)
        case "users": return name.isEmpty ? .section(.people) : .user(name)
        case "uploads": return .section(.uploads)
        default: return nil
        }
    }

    var section: SoulseekSection {
        switch self {
        case .section(let section): section
        case .conversation: .messages
        case .room: .rooms
        case .user: .people
        }
    }

    var route: SoulseekRoute? {
        switch self {
        case .section: nil
        case .conversation(let username): .conversation(username)
        case .room(let name): .room(name)
        case .user(let username): .user(username)
        }
    }
}

/// The one place navigation is decided, so notifications (even at cold launch) can steer the UI.
@MainActor
@Observable
final class Router {
    static let shared = Router()

    var tab: AppTab = .search
    /// The sheet showing over the tabs, if any.
    var sheet: AppSheet? = nil
    /// Set by the Deezer album sheet's "Find on Soulseek"; the search screen picks it up.
    var pendingSearch: String? = nil
    /// Bumped whenever something sends people to Downloads, so it shows its hunts first.
    private(set) var huntsFocus = 0
    /// Bumped when the brand mark is tapped: Search goes back to its home, clearing the search.
    private(set) var searchReset = 0
    /// Set when something points at new releases; the Search tab opens them and clears it.
    var pendingRadar = false
    /// A Soulseek link waiting for the Soulseek tab to open it.
    var pendingSoulseek: SoulseekLink? = nil
    /// A `delune://connect` link opened while already paired: offer to switch.
    var pendingServer: String? = nil

    var showingWishlist: Bool {
        get { sheet == .wishlist }
        set { sheet = newValue ? .wishlist : (sheet == .wishlist ? nil : sheet) }
    }

    func open(link: String?) {
        go(Destination.from(link: link))
    }

    func go(_ destination: Destination) {
        switch destination {
        case .tab(let tab):
            sheet = nil
            self.tab = tab
            if tab == .downloads { huntsFocus += 1 }
        case .wishlist:
            // The web opens it over Search.
            tab = .search
            sheet = .wishlist
        case .inbox:
            sheet = .inbox
        case .history:
            sheet = .history
        case .radar:
            sheet = nil
            tab = .search
            pendingRadar = true
        case .soulseek(let link):
            sheet = nil
            tab = .soulseek
            pendingSoulseek = link
        }
    }

    func present(_ sheet: AppSheet) {
        self.sheet = sheet
    }

    /// The brand mark: back to Search's home.
    func goHome() {
        sheet = nil
        tab = .search
        searchReset += 1
    }

    func search(_ query: String) {
        pendingSearch = query
        sheet = nil
        tab = .search
    }

    /// `-demo-screen <name>`: open that screen at launch (CI screenshots).
    func openDemoScreen(_ screen: DemoScreen) {
        switch screen {
        case .search, .components: go(.tab(.search))
        case .searchResults: search("radiohead ok computer")
        case .downloads: go(.tab(.downloads))
        case .review: go(.tab(.review))
        case .soulseek, .soulseekMessages, .soulseekConversation, .soulseekRooms, .soulseekRoom, .soulseekUploads, .soulseekUser: go(.tab(.soulseek))
        case .settings: go(.tab(.settings))
        case .appearance:
            go(.tab(.settings))
            SettingsNavigation.shared.path = [.appearance]
        case .inbox, .inboxEmpty: go(.inbox)
        case .wishlist: go(.wishlist)
        case .history: go(.history)
        case .searchHome, .searchTypeahead, .searchRunning, .releaseSheet, .album, .artist, .radar, .stats, .playlistImport: go(.tab(.search))
        case .downloadsEmpty, .reviewEmpty, .requests, .profileMenu, .signIn, .pairing,
             .reviewDetail, .reviewDeleted, .downloadSheet: openLibraryDemoScreen(screen)
        case .downloadsOffline: go(.tab(.downloads))
        case .historyEmpty: go(.history)
        case .wishlistFailed: go(.wishlist)
        case .soulseekOffline: go(.tab(.soulseek))
        case .searchNothing: search(DemoFixtures.demoNothingQuery)
        case .searchFailed: search("radiohead ok computer")
        case .statsForbidden, .radarEmpty, .artistFailed: go(.tab(.search))
        }
    }
}
