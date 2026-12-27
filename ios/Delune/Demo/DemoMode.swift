import Foundation

/// The built-in demo: launch with `-demo` (or `DELUNE_DEMO=1`) and the app runs against `DemoAPI`'s
/// fixtures instead of a server, with no network and nothing saved. `-demo-screen <name>` opens a
/// screen straight away, which is how CI takes its screenshots.
enum DemoMode {
    #if DEBUG
    /// CI draws every screen in one process (`StillsTests`), so debug builds let it hand over the next
    /// launch's arguments, and shorten the demo's waits. Set only between screens.
    nonisolated(unsafe) static var arguments = ProcessInfo.processInfo.arguments
    nonisolated(unsafe) static var pace = 1.0
    static var isOn: Bool { arguments.contains("-demo") || environmentSaysSo }
    #else
    static let arguments = ProcessInfo.processInfo.arguments
    static let pace = 1.0
    static let isOn = arguments.contains("-demo") || environmentSaysSo
    #endif

    private static let environmentSaysSo: Bool = {
        let environment = ProcessInfo.processInfo.environment
        return environment["DELUNE_DEMO"] == "1"
            // Xcode previews get the demo too, so components show real-looking covers.
            || environment["XCODE_RUNNING_FOR_PREVIEWS"] == "1"
    }()

    /// `-demo-appearance light` (or `dark`) forces Blue hour (or Night) so CI can photograph both;
    /// without it the demo follows the phone.
    static var appearance: AppearanceChoice {
        guard let name = argument(after: "-demo-appearance") else { return .standard }
        switch name {
        case "light": return AppearanceChoice(theme: .blueHour, accent: .moon)
        case "dark": return AppearanceChoice(theme: .night, accent: .moon)
        default: return ThemeChoice(rawValue: name).map { AppearanceChoice(theme: $0, accent: .moon) } ?? .standard
        }
    }

    /// The screen named after `-demo-screen`, if any. The hunt sheet's states (`huntSheets`) open
    /// the way `hunt-free` does.
    static var screen: DemoScreen? {
        guard isOn, let name = argument(after: "-demo-screen") else { return nil }
        if let screen = DemoScreen(rawValue: name) { return screen }
        if huntSheets[name] != nil { return .huntFree }
        return StatusOptions.parse(name) == nil ? nil : .statusOption
    }

    /// The status sheet option and state `-demo-screen sheet-<option>-<state>` draws (`StatusOptions`).
    static var statusOption: (option: StatusOptions.Option, state: StatusOptions.State)? {
        argument(after: "-demo-screen").flatMap(StatusOptions.parse)
    }

    /// Whether `StillsTests` draws the screen at the largest accessibility text size.
    static var largestText: Bool { screen == .libraryHubLargeText }

    /// The hunt whose sheet `-demo-screen` opens over Downloads, for the hunt sheet's states.
    static var huntSheet: String? { argument(after: "-demo-screen").flatMap { huntSheets[$0] } }

    /// `-demo-screen` names for the hunt sheet in one state each, and the demo hunt it shows: copies
    /// to pick from, the downloader's miss, a download under way, copies tried for many reasons, and
    /// a tap the server refused.
    static let huntSheets = [
        "hunt-found": "hunt-desire", "hunt-missed": "hunt-sable", "hunt-running": "hunt-ok-computer",
        "hunt-tried": "hunt-untrue", "hunt-refused": "hunt-refused",
    ]

    private static func argument(after flag: String) -> String? {
        guard let i = arguments.firstIndex(of: flag), i + 1 < arguments.count else { return nil }
        return arguments[i + 1]
    }

    // MARK: Waiting

    /// What the demo is still waiting to do: a pretend answer on its way, or the tap a screen makes
    /// for its own picture. A picture is ready once this has been quiet for a moment.
    static let waits = DemoWaits()

    /// `Task.sleep` for the demo's own steps, counted in `waits`.
    static func pause(_ time: Duration) async throws {
        waits.begin()
        defer { waits.end() }
        try await Task.sleep(for: time * pace)
    }

    /// Waits for what a step needs (loaded data, mostly), four seconds at most.
    @MainActor
    static func wait(until ready: () -> Bool) async {
        for _ in 0..<40 where !ready() { try? await pause(.milliseconds(100)) }
    }
}

/// How many demo steps are under way, and when that last changed.
final class DemoWaits: @unchecked Sendable {
    private let lock = NSLock()
    private var underWay = 0
    private var changed = ContinuousClock.now

    func begin() { lock.withLock { underWay += 1; changed = .now } }
    func end() { lock.withLock { underWay -= 1; changed = .now } }

    /// Nothing under way, and nothing started or ended for `time`.
    func quiet(for time: Duration) -> Bool { lock.withLock { underWay == 0 && changed.duration(to: .now) >= time } }
}

/// Screens CI photographs (`StillsTests`, and SCREENS in `.github/workflows/ios.yml`).
/// To add one: add a case, handle it in `Router.openDemoScreen(_:)`, and list it in the workflow and
/// `ios/screens.json`. A step the screen takes by itself waits with `DemoMode.pause`, not `Task.sleep`.
enum DemoScreen: String, CaseIterable, Sendable {
    case search
    case searchResults = "search-results"
    case downloads
    case review
    case soulseek
    case soulseekMessages = "soulseek-messages", soulseekConversation = "soulseek-conversation", soulseekRooms = "soulseek-rooms", soulseekRoom = "soulseek-room", soulseekUploads = "soulseek-uploads", soulseekUser = "soulseek-user"
    case settings
    case inbox
    case inboxEmpty = "inbox-empty"
    case wishlist
    case history
    case components
    case searchFixed = "search-fixed"
    case coverStates = "cover-states"
    case searchHome = "search-home", searchTypeahead = "search-typeahead", searchRunning = "search-running", searchCleared = "search-cleared", releaseSheet = "release-sheet", searchOwned = "search-results-owned", searchOwnedAll = "search-owned-all", releaseRepeat = "release-repeat", album, albumOwned = "album-owned", albumAsk = "album-ask", artist, radar, stats, playlistImport = "playlist-import"
    // A library album with songs missing (DemoFixtures+AlbumSongs.swift): before, during and after Get; what's
    // left when one is in Review and one wasn't found; before the tracklist is known; someone who can't download;
    // an older server, a broken one; long titles, and the largest text.
    case albumGaps = "album-gaps", albumGetting = "album-getting", albumAdded = "album-added", albumStuck = "album-stuck",
         albumLooking = "album-looking", albumGapsListener = "album-gaps-listener", albumOlder = "album-older",
         albumFailed = "album-failed", albumLong = "album-long", albumGapsLargest = "album-gaps-largest"
    case downloadsEmpty = "downloads-empty", reviewEmpty = "review-empty", requests, profile, signIn = "sign-in", pairing
    case explore, exploreNeedsPlays = "explore-needs-plays", exploreNeedsSignIn = "explore-needs-sign-in",
         exploreLibrary = "explore-library", exploreEmpty = "explore-empty", exploreOutdated = "explore-outdated",
         profileExplore = "profile-explore", pick = "explore-album", pickDismissed = "explore-album-not-for-me",
         exploreShelf = "explore-shelf"
    case reviewDetail = "review-detail", reviewDeleted = "review-deleted", downloadSheet = "download-sheet"
    // A download's page while it runs, and once it failed.
    case downloadRunning = "download-running", downloadFailed = "download-failed"
    case addMusic = "add-music", addMusicFailed = "add-music-failed", addMusicCopyFailed = "add-music-copy-failed"
    // Signed out by the server mid-use, and a pasted playlist for someone who may only ask.
    case signInExpired = "sign-in-expired", playlistImportListener = "playlist-import-listener"
    case appearance
    // Out now, concerts and upgrades (DemoFixtures+Watch.swift).
    case upgrades, concertCity = "concert-city", artistConcerts = "artist-concerts"
    // Saved playlists (DemoFixtures+Playlists.swift).
    case playlists, playlist, playlistMissing = "playlist-missing"
    // People, invites and the server's addresses (DemoFixtures+People.swift).
    case people, person, personReadOnly = "person-readonly", memberDefaults = "people-defaults", invite,
         inviteDone = "invite-done", resetPassword = "reset-password", serverSettings = "server-settings",
         serverSettingsLocked = "server-settings-locked", serverSettingsReadOnly = "server-settings-readonly",
         accountSources = "account-sources", devices
    case huntFree = "hunt-free"
    // A listener's own hunts: no pick or retry, an admin picks for them.
    case downloadsListener = "downloads-listener", huntListener = "hunt-listener"
    // Getting a copy: a listener's search (catalogue and Ask for it), Fetch with when Soulseek has
    // nothing, and a hunt's sheet over its album page.
    case searchListener = "search-listener", searchFetchWith = "search-fetch-with", albumHuntSheet = "album-hunt-sheet"
    // An album whose hunt is downloading: the status shows in place, with no sheet (TestFlight build 50).
    case albumDownloading = "album-downloading"
    // Profile › Library (DemoFixtures+Health.swift).
    case libraryHub = "library-hub",
         // Its checks being read, all clear, one that couldn't be done, being fixed; the server broken or old;
         // someone who may not fix; and the largest text.
         libraryHubReading = "library-hub-reading", libraryHubClear = "library-hub-clear", libraryHubFailed = "library-hub-failed",
         libraryHubFixing = "library-hub-fixing", libraryHubBroken = "library-hub-broken", libraryHubOlder = "library-hub-older",
         libraryHubMember = "library-hub-member", libraryHubLargeText = "library-hub-large-text",
         libraryDuplicates = "library-duplicates", libraryMixedQuality = "library-mixed-quality",
         libraryTags = "library-tags",
         libraryStorage = "library-storage", librarySplits = "library-splits", librarySplit = "library-split",
         librarySplitGuests = "library-split-guests",
         libraryUnplayed = "library-unplayed",
         // Duplicates while its first check reads the library, and a row that's fixing.
         libraryDuplicatesPartial = "library-duplicates-partial", libraryFixing = "library-fixing"
    // The album diary (DemoFixtures+Diary.swift).
    case diary, diaryAlbum = "diary-album"
    // Round 3: what the iPhone used to send to the web (DemoFixtures+Round3.swift).
    case fileNaming = "file-naming", transferSettings = "transfer-settings",
         sharingSettings = "sharing-settings", follows, bandcamp, readyToCheck = "ready-to-check",
         importedAlbum = "imported-album",
         reviewPlaying = "review-playing", reviewSpectrogram = "review-spectrogram"
    // Identify (DemoFixtures+Identify.swift) and the widgets, drawn in the app.
    case identify, identifyMatch = "identify-match", identifyOwned = "identify-owned", identifyNone = "identify-none",
         identifyFailed = "identify-failed", searchIdentified = "search-identified", widgets,
         widgetsNew = "widgets-new"
    // Empty, failed and offline screens (see `DemoScreen.failure`).
    case downloadsOffline = "downloads-offline", historyEmpty = "history-empty", wishlistFailed = "wishlist-failed",
         searchNothing = "search-nothing", searchFailed = "search-failed", soulseekOffline = "soulseek-offline",
         statsForbidden = "stats-forbidden", radarEmpty = "radar-empty", artistFailed = "artist-failed"
    // A song's words, everyone hidden from results, and pasted Bandcamp and SoundCloud links.
    case song, hiddenPeople = "hidden-people", linkBandcamp = "link-bandcamp", linkSoundcloud = "link-soundcloud"
    // Settings › Server › Services (DemoFixtures+Services.swift).
    case services
    // Settings flow fixes: linked accounts, your own downloader, a settings page offline, a message
    // that didn't send.
    case accountLinked = "account-linked", otherSources = "other-sources", healthOffline = "health-offline",
         messageFailed = "message-failed"
    // Pages that used to be sheets over Profile, and an artist opened where you are (Downloads).
    case pairPhone = "pair-phone", listenBrainzToken = "listenbrainz-token", diaryNote = "diary-note",
         artistInDownloads = "artist-in-downloads"
    // About › Report a problem.
    case reportProblem = "report-problem"
    // An artist you follow: Follow beside Download missing shows Following.
    case artistFollowing = "artist-following"
    // Design options for the status sheets, `sheet-<option>-<state>` (`StatusOptions`).
    case statusOption = "status-option"
}

/// How the pretend server misbehaves for a screenshot of an empty, failed or offline screen.
enum DemoFailure: Sendable {
    /// Nothing answers, as when the server is down or the phone has no network.
    case offline
    /// This path answers 502 with an HTML page, as a reverse proxy does when delune is down.
    case broken(path: String)
    /// This path answers a bare 404, as a server from before it does.
    case missing(path: String)
    /// This path answers 403 with the server's own words.
    case forbidden(path: String)
    /// Every list comes back empty.
    case empty
    /// Soulseek is disconnected: its status says so and searches fail.
    case soulseekDown

    /// The error to throw for a request, or nil to answer it as usual.
    func error(method: String, path: String) -> APIError? {
        // Signing in still works, so the app gets past pairing to the screen in question.
        let always = ["/session", "/setup"]
        if always.contains(path) { return nil }
        switch self {
        case .offline:
            return .offline
        case .broken(let target) where path == target:
            return APIClient.failure(status: 502, data: Data("<html><body>502 Bad Gateway</body></html>".utf8))
        case .missing(let target) where path == target:
            return APIClient.failure(status: 404, data: Data())
        case .forbidden(let target) where path == target:
            let body = #"{"code":"not-allowed","message":"You don't have permission to see the library. Ask an admin."}"#
            return APIClient.failure(status: 403, data: Data(body.utf8))
        default:
            return nil
        }
    }
}

extension DemoScreen {
    var failure: DemoFailure? {
        switch self {
        case .downloadsOffline: .offline
        case .historyEmpty, .searchNothing, .radarEmpty: .empty
        case .wishlistFailed: .broken(path: "/wishlist")
        case .artistFailed: .broken(path: "/music/artist")
        case .albumFailed: .broken(path: "/music/album")
        case .libraryHubBroken: .broken(path: "/library/checks")
        case .libraryHubOlder: .missing(path: "/library/checks")
        case .statsForbidden: .forbidden(path: "/stats")
        case .healthOffline: .offline
        case .soulseekOffline, .searchFailed: .soulseekDown
        default: nil
        }
    }
}
