import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// The tabs, in order, then Search as the round button. Review lives in Downloads (Ready to
/// check); Profile and settings open from the avatar in the top bar.
enum AppTab: String, Hashable, Sendable, CaseIterable {
    case explore, downloads, soulseek, search
}

/// Sheets over whichever tab is showing.
enum AppSheet: String, Identifiable, Sendable {
    /// The bell in the top bar.
    case inbox
    /// Profile and settings, from the avatar in the top bar.
    case profile
    var id: String { rawValue }
}

/// Where a web-UI path from a notification lands in the app.
enum Destination: Equatable, Sendable {
    case tab(AppTab)
    /// Downloads, at Ready to check.
    case review
    /// Requests to approve (or your own), pushed in Downloads.
    case requests
    /// Profile (the avatar sheet), at its top.
    case settings
    /// One settings section in Profile (`/settings/<section>`, the web's section names).
    case settingsSection(SettingsRoute)
    /// Upgrades, a page in Downloads (a better-copy alert's Get).
    case upgrades
    case wishlist
    case inbox
    case history
    /// New releases from followed artists, in the Search tab.
    case radar
    /// A part of the Soulseek tab, or a conversation, room or person in it.
    case soulseek(SoulseekLink)
    /// An artist's page, pushed in the stack in front (a concert alert).
    case artist(String)
    /// The Diary in Profile, or one album's page in it (by Navidrome id).
    case diary(String?)
    /// Identify, already listening (the Control Center control, widgets, shortcuts).
    case identify
    /// One Explore pick's page, by pick id.
    case pick(String)
    /// A catalogue album's page in Search.
    case album(AlbumHit)
    /// One song's page in Search.
    case song(SongRef)
    /// Search, searching for this.
    case search(String)
    /// Stats, in the Search tab.
    case stats
    /// Saved playlists in Profile, one of them, or what one is missing.
    case playlists(String?, missing: Bool)
    /// One Explore shelf's page, by shelf id.
    case shelf(String)

    /// Maps a web-UI path (APNs `link`, inbox items) or a `delune://open/<path>` link (ntfy):
    /// `review` → Downloads (Ready to check), `requests` and `downloads?requests` → Requests, `downloads` → Downloads, `explore` →
    /// Explore, `soulseek` → the Soulseek tab, `settings/library` → Upgrades, `settings/<section>` →
    /// that section in Profile, other `settings` and `profile` → Profile, `wishlist` or `?wishlist` on
    /// any page → the wishlist, `history` → History in Downloads, `radar` → new releases, `notifications` → the inbox,
    /// `diary` → the Diary and `diary/<album id>` that album, `album/<artist>/<title>`,
    /// `song/<artist>/<title>`, `stats`, `playlists/<id>`, `shelf/<id>` and `/?q=` → those pages
    /// (the web's own routes, so a web link opens the same page here), anything else → Search.
    /// ios/DeluneTests/Fixtures/links.json is the table both apps are tested against.
    static func from(link: String?) -> Destination {
        guard var path = link?.trimmingCharacters(in: .whitespaces), !path.isEmpty else { return .tab(.search) }
        if path.lowercased().hasPrefix("delune:") {
            // delune://open/review: host "open", path "/review". delune:open/review: path "open/review".
            guard let components = URLComponents(string: path) else { return .tab(.search) }
            // Still escaped, so a "/" inside a name (AC%2FDC) stays one segment.
            var segments = components.percentEncodedPath.split(separator: "/").map(String.init)
            if let host = components.host, !host.isEmpty { segments.insert(host, at: 0) }
            guard segments.first?.lowercased() == "open" else { return .tab(.search) }
            path = "/" + segments.dropFirst().joined(separator: "/")
            if let query = components.percentEncodedQuery { path += "?" + query }
        } else if let url = URL(string: path), url.scheme != nil {
            // Full URLs (a server might send its public address) count by their path.
            let parts = URLComponents(url: url, resolvingAgainstBaseURL: false)
            path = (parts?.percentEncodedPath ?? url.path) + (url.query.map { "?" + $0 } ?? "")
        }
        if !path.hasPrefix("/") { path = "/" + path }
        let original = path
        path = path.lowercased()
        if matches(path, "/identify") { return .identify }
        // `?wishlist` opens the wishlist over whichever page the web link names (`/downloads?wishlist=true`).
        if URLComponents(string: original)?.queryItems?.contains(where: { $0.name == "wishlist" }) == true { return .wishlist }
        if let linked = linkedPage(original) { return linked }
        if matches(path, "/review") { return .review }
        if matches(path, "/requests") { return .requests }
        if matches(path, "/downloads") {
            let requests = URLComponents(string: original)?.queryItems?.contains { $0.name == "requests" } == true
            return requests ? .requests : .tab(.downloads)
        }
        if matches(path, "/explore") { return .tab(.explore) }
        if matches(path, "/soulseek") { return .soulseek(SoulseekLink.from(path: original) ?? .home) }
        if matches(path, "/settings/library") { return .upgrades }
        if path.hasPrefix("/settings/"), let section = bareSegments(original).dropFirst().first,
           let route = settingsSection(section) {
            return .settingsSection(route)
        }
        if matches(path, "/settings") || matches(path, "/profile") { return .settings }
        if matches(path, "/wishlist") { return .wishlist }
        if matches(path, "/history") { return .history }
        if matches(path, "/radar") { return .radar }
        if matches(path, "/stats") { return .stats }
        let segments = bareSegments(original)
        if matches(path, "/album"), segments.count >= 3 {
            return .album(AlbumHit(title: segments[2], artist: segments[1] == "-" ? "" : segments[1]))
        }
        if matches(path, "/song"), segments.count >= 3 {
            let album = URLComponents(string: original)?.queryItems?.first { $0.name == "album" }?.value
            let secs = URLComponents(string: original)?.queryItems?.first { $0.name == "secs" }?.value.flatMap(Double.init)
            return .song(SongRef(title: segments[2], artist: segments[1] == "-" ? nil : segments[1],
                                 album: album?.isEmpty == false ? album : nil, durationSecs: secs))
        }
        if matches(path, "/playlists") {
            let id = segments.count >= 2 ? segments[1] : nil
            return .playlists(id, missing: id != nil && segments.count >= 3 && segments[2].lowercased() == "missing")
        }
        if matches(path, "/shelf"), segments.count >= 2 { return .shelf(segments[1]) }
        if matches(path, "/artist") {
            if segments.count >= 2, !segments[1].trimmingCharacters(in: .whitespaces).isEmpty { return .artist(segments[1]) }
            return .tab(.explore)
        }
        if matches(path, "/notifications") || matches(path, "/inbox") { return .inbox }
        // Album ids keep their case.
        if matches(path, "/diary") { return .diary(DiaryLink.albumID(path: original)) }
        // The web UI opens the wishlist as `/?wishlist=true`.
        if path.contains("wishlist=") { return .wishlist }
        return .tab(.search)
    }

    /// `/explore?pick=<id>` and `/album?artist=<a>&title=<t>` (DeluneLink), keeping their case.
    private static func linkedPage(_ path: String) -> Destination? {
        guard let components = URLComponents(string: path) else { return nil }
        let items = components.queryItems ?? []
        func value(_ name: String) -> String? {
            items.first { $0.name == name }?.value.flatMap { $0.isEmpty ? nil : $0 }
        }
        switch components.path.lowercased() {
        case "/explore", "/explore/":
            return value("pick").map { .pick($0) }
        case "/album", "/album/":
            guard let title = value("title") else { return nil }
            return .album(AlbumHit(title: title, artist: value("artist") ?? ""))
        case "/", "":
            // A web search link; `?wishlist` over it opens the wishlist instead.
            guard value("wishlist") == nil, let query = value("q")?.trimmingCharacters(in: .whitespaces), !query.isEmpty
            else { return nil }
            return .search(query)
        default:
            return nil
        }
    }

    /// A web settings section by its path name; nil for one the iPhone shows at Profile's top.
    private static func settingsSection(_ name: String) -> SettingsRoute? {
        switch name.lowercased() {
        case "account": .account
        case "notifications": .notifications
        case "appearance": .appearance
        case "linked-accounts": .linkedAccounts
        // Bandcamp opens from Linked accounts now; its own page is still one tap in.
        case "bandcamp": .bandcamp
        case "imports": .library
        case "unplayed": .unplayed
        case "sharing": .sharing
        case "transfers": .transfers
        case "automation": .automation
        case "people": .people
        case "server": .server
        case "connections": .connections
        case "sources": .sources
        case "integrations": .integrations
        case "services": .services
        case "health": .health
        // The library check is the Library page now.
        case "library-check", "tidy": .libraryHub
        default: nil
        }
    }

    /// The path's parts, unescaped, without the query.
    private static func bareSegments(_ path: String) -> [String] {
        let bare = path.split(separator: "?", maxSplits: 1).first.map(String.init) ?? path
        return bare.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) }
            .filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
    }

    private static func matches(_ path: String, _ prefix: String) -> Bool {
        path == prefix || path.hasPrefix(prefix + "/") || path.hasPrefix(prefix + "?")
    }
}

/// Where in the Soulseek tab a web path points: `/soulseek/messages/<user>` opens that conversation,
/// `/soulseek/rooms/<room>` that room, `/soulseek/users/<user>` their shares,
/// `/soulseek/users/<user>?copy=<folder>` that shared album over their shares (as on the web), and
/// `/soulseek/messages`, `/rooms` or `/uploads` that part. Names keep their case.
enum SoulseekLink: Equatable, Sendable {
    /// Soulseek as it was.
    case home
    case section(SoulseekSection)
    case conversation(String)
    case room(String)
    case user(String)
    /// One shared folder (an album copy), pushed over its owner's shares.
    case copy(String, folder: String)

    /// nil for plain `/soulseek` (or anything it doesn't know): the tab as it was.
    static func from(path: String) -> SoulseekLink? {
        let bare = path.split(separator: "?", maxSplits: 1).first.map(String.init) ?? path
        let segments = bare.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) }
        guard segments.count >= 2, segments[0].lowercased() == "soulseek" else { return nil }
        let name = segments.count >= 3 ? segments[2].trimmingCharacters(in: .whitespaces) : ""
        switch segments[1].lowercased() {
        case "messages": return name.isEmpty ? .section(.messages) : .conversation(name)
        case "rooms": return name.isEmpty ? .section(.rooms) : .room(name)
        case "users":
            guard !name.isEmpty else { return .section(.people) }
            let folder = URLComponents(string: path)?.queryItems?.first { $0.name == "copy" }?.value
            if let folder, !folder.trimmingCharacters(in: .whitespaces).isEmpty { return .copy(name, folder: folder) }
            return .user(name)
        case "uploads": return .section(.uploads)
        default: return nil
        }
    }

    var section: SoulseekSection? {
        switch self {
        case .home: nil
        case .section(let section): section
        case .conversation: .messages
        case .room: .rooms
        case .user, .copy: .people
        }
    }

    /// The pages pushed for it, bottom first: a copy sits over its owner's shares, so back finds them.
    var routes: [SoulseekRoute] {
        switch self {
        case .home, .section: []
        case .conversation(let username): [.conversation(username)]
        case .room(let name): [.room(name)]
        case .user(let username): [.user(username)]
        case .copy(let username, let folder): [.user(username), .sharedCopy(username, folder: folder)]
        }
    }
}

/// The one place navigation is decided, so notifications (even at cold launch) can steer the UI.
@MainActor
@Observable
final class Router {
    @OnePerLaunch static var shared = Router()

    var tab: AppTab = .explore {
        didSet { if tab != oldValue { ReportLog.shared.opened(screen: tab.rawValue) } }
    }
    /// The sheet showing over the tabs, if any.
    var sheet: AppSheet? = nil {
        didSet { if sheet != oldValue { ReportLog.shared.opened(screen: sheet?.rawValue ?? tab.rawValue) } }
    }
    /// Set by the Deezer album sheet's "Find on Soulseek"; the search screen picks it up.
    var pendingSearch: String? = nil
    /// Bumped whenever something sends people to Downloads, so it shows its hunts first.
    private(set) var huntsFocus = 0
    /// Bumped when something sends people to Ready to check, so Downloads shows it first.
    private(set) var reviewFocus = 0
    /// Bumped when the brand mark is tapped: Search goes back to its home, clearing the search.
    private(set) var searchReset = 0
    /// A page in the Search tab a link points at (new releases, an album, a song, Stats); the
    /// Search tab opens it and clears this.
    var pendingPath: [SearchRoute]? = nil
    /// A page to push over whatever the Search tab shows (an artist opened while it's in front);
    /// the Search tab pushes it and clears this.
    var pendingPush: SearchRoute? = nil
    /// A Soulseek link waiting for the Soulseek tab to open it.
    var pendingSoulseek: SoulseekLink? = nil
    /// A `delune://connect` link opened while already paired: offer to switch.
    var pendingServer: String? = nil
    /// Identify, over everything, while set.
    var identify: IdentifyRequest? = nil {
        didSet {
            if (identify == nil) != (oldValue == nil) {
                ReportLog.shared.opened(screen: identify == nil ? sheet?.rawValue ?? tab.rawValue : "identify")
            }
        }
    }

    /// A review link waiting for Downloads to open it: the album's check when it can tell which,
    /// the only one waiting, or Ready to check.
    private(set) var pendingReview = false
    /// The album the review link was about (an inbox item's), if known.
    private(set) var reviewAlbum: String?

    func open(link: String?, album: String? = nil) {
        let destination = Destination.from(link: link)
        go(destination)
        if destination == .review { reviewAlbum = album }
    }

    /// Downloads has opened the pending review link.
    func reviewOpened() {
        pendingReview = false
        reviewAlbum = nil
    }

    func go(_ destination: Destination) {
        // Anywhere else in the app is under Identify, so going there closes it.
        if destination != .identify { identify = nil }
        switch destination {
        case .tab(let tab):
            sheet = nil
            self.tab = tab
            if tab == .downloads { huntsFocus += 1 }
        case .review:
            sheet = nil
            tab = .downloads
            DownloadsNavigation.shared.path = NavigationPath()
            pendingReview = true
            reviewAlbum = nil
            reviewFocus += 1
        case .requests:
            sheet = nil
            identify = nil
            tab = .downloads
            DownloadsNavigation.shared.openHunt = nil
            DownloadsNavigation.shared.show(.requests)
        case .settings, .settingsSection, .playlists, .diary:
            // Profile's pages: the link names the whole stack, so back goes where a tap would have.
            SettingsNavigation.shared.path = NavigationPath(Self.profileStack(destination, me: AppModel.shared.me) ?? [])
            sheet = .profile
        case .wishlist, .upgrades:
            // Pages in Downloads, like History: they push there, never a sheet of their own.
            openInDownloads(destination == .wishlist ? .wishlist : .upgrades)
        case .inbox:
            sheet = .inbox
        case .history:
            // Content, so a page in Downloads (from its ⋯), not a sheet.
            openInDownloads(.history)
        case .radar:
            openInSearch(.radar)
        case .stats:
            openInSearch(.stats)
        case .song(let song):
            openInSearch(.song(song))
        case .search(let query):
            search(query)
        case .shelf(let id):
            sheet = nil
            identify = nil
            tab = .explore
            let title = ExploreModel.shared.shelves.first { $0.id == id }?.title ?? ""
            ExploreNavigation.shared.path = NavigationPath([ExploreRoute.shelf(id, title)])
        case .soulseek(let link):
            sheet = nil
            if let me = AppModel.shared.me, !me.permissions.soulseek {
                // A message notification, say, for someone Soulseek isn't on for: say so.
                tab = .downloads
                Toasts.shared.show("Soulseek isn't on for you")
                return
            }
            tab = .soulseek
            pendingSoulseek = link
            SoulseekNavigation.shared.path = NavigationPath()
        case .artist(let name):
            // Where you are, not in Explore: that tab may not be there, and you'd lose your place.
            push(.artist(name))
        case .identify:
            sheet = nil
            identify = IdentifyRequest(start: .listen)
        case .pick(let id):
            sheet = nil
            identify = nil
            tab = .explore
            ExploreNavigation.shared.path = NavigationPath([ExploreRoute.pickLink(id)])
        case .album(let album):
            openInSearch(.album(album))
        }
    }

    /// The Profile pages a link opens, bottom first: nil when it isn't one of Profile's. A section
    /// someone can't use would only say no, so it opens Profile's top instead.
    nonisolated static func profileStack(_ destination: Destination, me: Me?) -> [SettingsRoute]? {
        switch destination {
        case .settings: return []
        case .settingsSection(let route): return route.allowed(for: me) ? route.stack : []
        case .playlists(let id, let missing):
            guard let id else { return [.playlists] }
            return missing ? [.playlists, .playlist(id), .playlistMissing(id)] : [.playlists, .playlist(id)]
        case .diary(let albumID): return [.diary] + (albumID.map { [.diaryAlbum($0)] } ?? [])
        default: return nil
        }
    }

    /// One of Downloads' own pages, alone over its list.
    private func openInDownloads(_ route: DownloadsRoute) {
        sheet = nil
        identify = nil
        tab = .downloads
        DownloadsNavigation.shared.openHunt = nil
        DownloadsNavigation.shared.show(route)
    }

    /// One page in the Search tab, over its home.
    func openInSearch(_ route: SearchRoute) {
        sheet = nil
        identify = nil
        tab = .search
        pendingPath = [route]
    }

    /// The stack a push lands in: Profile's while it's up, else the tab in front. The inbox closes
    /// first, so the page shows in the tab.
    enum Stack: Equatable, Sendable {
        case profile
        case tab(AppTab)
    }

    /// Where `push` would land now. A tab someone doesn't have (Explore without search or ask,
    /// Soulseek without its permission) counts as Downloads, the tab the app shows them instead.
    nonisolated static func frontStack(tab: AppTab, sheet: AppSheet?, canExplore: Bool, canSoulseek: Bool) -> Stack {
        if sheet == .profile { return .profile }
        switch tab {
        case .explore where !canExplore, .soulseek where !canSoulseek: return .tab(.downloads)
        default: return .tab(tab)
        }
    }

    var frontStack: Stack {
        Self.frontStack(tab: tab, sheet: sheet, canExplore: AppModel.shared.canExplore,
                        canSoulseek: AppModel.shared.canSoulseek)
    }

    /// One Search page pushed over where you are, so back returns there (Apple Music's artist
    /// link from anywhere). Every one of these stacks shows Search's pages.
    func push(_ route: SearchRoute) {
        identify = nil
        let stack = frontStack
        if stack != .profile { sheet = nil }
        switch stack {
        case .profile: SettingsNavigation.shared.path.append(route)
        case .tab(let tab):
            self.tab = tab
            switch tab {
            case .explore: ExploreNavigation.shared.path.append(route)
            case .downloads: DownloadsNavigation.shared.path.append(route)
            case .soulseek: SoulseekNavigation.shared.path.append(route)
            case .search: pendingPush = route
            }
        }
    }

    /// A past identify's result, over everything.
    func showIdentified(_ song: IdentifiedSong) {
        identify = IdentifyRequest(start: .result(song))
    }

    /// One download's check, pushed in Downloads over whatever it showed, so back returns there.
    /// A check is a Downloads page, so a sheet over the tabs closes for it; nothing else does.
    func openReview(_ jobID: String) {
        identify = nil
        sheet = nil
        HuntSheets.shared.open = nil
        let downloads = DownloadsNavigation.shared
        downloads.openHunt = nil
        tab = .downloads
        reviewOpened()
        downloads.path.append(DownloadsRoute.review(jobID))
    }

    /// The avatar: Profile as it was left, so a swipe down never throws your place away.
    func openProfile() {
        identify = nil
        sheet = .profile
    }

    /// A saved playlist, in Profile.
    func openPlaylist(_ id: String) {
        SettingsNavigation.shared.path = NavigationPath([SettingsRoute.playlists, SettingsRoute.playlist(id)])
        sheet = .profile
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
        identify = nil
        tab = .search
    }

    #if canImport(SwiftUI)
    /// `-demo-screen <name>`: open that screen at launch (CI screenshots).
    func openDemoScreen(_ screen: DemoScreen) {
        switch screen {
        case .search, .components, .coverStates: go(.tab(.search))
        case .searchResults: search("radiohead ok computer")
        case .downloads: go(.tab(.downloads))
        case .review: go(.review)
        case .soulseek, .soulseekMessages, .soulseekConversation, .soulseekRooms, .soulseekRoom, .soulseekUploads, .soulseekUser:
            go(.soulseek(.home))
        case .settings, .profile, .profileExplore: go(.settings)
        case .appearance:
            go(.settings)
            SettingsNavigation.shared.path = NavigationPath([SettingsRoute.appearance])
        case .upgrades: go(.upgrades)
        case .concertCity:
            go(.settings)
            SettingsNavigation.shared.path = NavigationPath([SettingsRoute.concerts])
        case .artistConcerts: go(.artist("Burial"))
        case .playlists, .playlist, .playlistMissing:
            go(.settings)
            let id = DemoFixtures.savedPlaylistID
            let routes: [SettingsRoute] = switch screen {
            case .playlists: [.playlists]
            case .playlist: [.playlists, .playlist(id)]
            default: [.playlists, .playlist(id), .playlistMissing(id)]
            }
            SettingsNavigation.shared.path = NavigationPath(routes)
        case .explore, .exploreNeedsPlays, .exploreNeedsSignIn, .exploreLibrary, .exploreEmpty, .exploreOutdated, .pick, .pickDismissed, .exploreShelf: go(.tab(.explore))
        case .inbox, .inboxEmpty: go(.inbox)
        case .wishlist: go(.wishlist)
        case .history: go(.history)
        case .searchOwned, .searchOwnedAll, .searchHome, .searchTypeahead, .searchRunning, .searchCleared, .releaseSheet, .releaseRepeat, .album, .albumOwned, .albumAsk, .albumGaps, .albumGetting, .albumAdded, .albumStuck, .albumLooking, .albumGapsListener, .albumOlder, .albumFailed, .albumLong, .albumGapsLargest, .artist, .artistFollowing, .radar, .stats, .playlistImport: go(.tab(.search))
        case .downloadsEmpty, .reviewEmpty, .requests, .signIn, .pairing,
             .reviewDetail, .reviewDeleted, .downloadSheet, .downloadRunning, .downloadFailed, .huntFree, .downloadsListener, .huntListener, .addMusic, .addMusicFailed,
             .addMusicCopyFailed, .signInExpired: openLibraryDemoScreen(screen)
        case .playlistImportListener: search(DemoFixtures.demoPlaylistLink)
        case .downloadsOffline: go(.tab(.downloads))
        case .historyEmpty: go(.history)
        case .wishlistFailed: go(.wishlist)
        case .soulseekOffline: go(.soulseek(.home))
        case .searchNothing: search(DemoFixtures.demoNothingQuery)
        case .searchListener: search("radiohead ok computer")
        case .searchFetchWith: search(DemoFixtures.demoFetchQuery)
        case .albumHuntSheet, .albumDownloading: go(.tab(.search))
        case .searchFixed: search(DemoFixtures.demoTypoQuery)
        case .searchFailed: search("radiohead ok computer")
        case .statsForbidden, .radarEmpty, .artistFailed: go(.tab(.search))
        case .song, .hiddenPeople, .linkBandcamp, .linkSoundcloud: go(.tab(.search))
        case .people, .person, .personReadOnly, .memberDefaults, .invite, .inviteDone, .resetPassword, .serverSettings,
             .serverSettingsLocked, .serverSettingsReadOnly, .accountSources, .devices:
            openPeopleDemoScreen(screen)
        case .libraryHub, .libraryHubReading, .libraryHubClear, .libraryHubFailed, .libraryHubFixing, .libraryHubBroken,
             .libraryHubOlder, .libraryHubMember, .libraryHubLargeText, .libraryDuplicates, .libraryMixedQuality, .libraryTags, .libraryStorage, .librarySplits, .librarySplit,
             .librarySplitGuests, .librarySplitSpelt, .librarySplitSpeltPicked, .libraryUnplayed, .libraryDuplicatesPartial,
             .libraryFixing:
            go(.settings)
            if screen == .libraryFixing { LibraryJobs.shared.pretend(["dup-kid-a"]) }
            if screen == .libraryHubFixing { LibraryJobs.shared.pretend([LibraryChecksModel.fixAllID], CheckProgress(done: 5, total: 12)) }
            let route: [SettingsRoute] = switch screen {
            case .libraryDuplicates, .libraryDuplicatesPartial, .libraryFixing: [.libraryHub, .duplicates]
            case .libraryMixedQuality: [.libraryHub, .mixedQuality]
            case .libraryTags: [.libraryHub, .tags]
            case .libraryStorage: [.libraryHub, .storage]
            case .librarySplits: [.libraryHub, .splitAlbums]
            case .librarySplit: [.libraryHub, .splitAlbums, .splitAlbum("wywh")]
            case .librarySplitGuests: [.libraryHub, .splitAlbums, .splitAlbum("donda")]
            case .librarySplitSpelt, .librarySplitSpeltPicked: [.libraryHub, .splitAlbums, .splitAlbum("glass-orchard")]
            case .libraryUnplayed: [.libraryHub, .unplayed]
            default: [.libraryHub]
            }
            SettingsNavigation.shared.path = NavigationPath(route)
        case .diary, .diaryAlbum: openDiaryDemoScreen(screen)
        case .fileNaming, .transferSettings, .sharingSettings, .follows, .bandcamp, .readyToCheck, .importedAlbum,
             .reviewPlaying, .reviewSpectrogram:
            openRound3DemoScreen(screen)
        case .identify, .identifyMatch, .identifyOwned, .identifyNone, .identifyFailed:
            go(.tab(.search))
            go(.identify)
        case .searchIdentified, .widgets, .widgetsNew: go(.tab(.search))
        case .services:
            go(.settings)
            SettingsNavigation.shared.path = NavigationPath([SettingsRoute.services])
        case .integrations:
            go(.settings)
            SettingsNavigation.shared.path = NavigationPath([SettingsRoute.integrations])
        case .accountLinked, .otherSources, .healthOffline:
            go(.settings)
            let route: SettingsRoute = switch screen {
            case .accountLinked: .linkedAccounts
            case .otherSources: .sources
            default: .health
            }
            SettingsNavigation.shared.path = NavigationPath([route])
        case .messageFailed: go(.soulseek(.conversation("vinylghost")))
        // The page itself opens Pair a phone, Report a problem, the token page or the note (they aren't routes).
        case .pairPhone, .reportProblem: go(.settings)
        case .listenBrainzToken: go(.settingsSection(.linkedAccounts))
        case .diaryNote: openDiaryDemoScreen(screen)
        case .artistInDownloads:
            go(.tab(.downloads))
            go(.artist("Burial"))
        }
    }
    #endif
}
