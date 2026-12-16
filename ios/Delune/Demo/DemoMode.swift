import Foundation

/// The built-in demo: launch with `-demo` (or `DELUNE_DEMO=1`) and the app runs against `DemoAPI`'s
/// fixtures instead of a server, with no network and nothing saved. `-demo-screen <name>` opens a
/// screen straight away, which is how CI takes its screenshots.
enum DemoMode {
    static let isOn: Bool = {
        let info = ProcessInfo.processInfo
        return info.arguments.contains("-demo") || info.environment["DELUNE_DEMO"] == "1"
            // Xcode previews get the demo too, so components show real-looking covers.
            || info.environment["XCODE_RUNNING_FOR_PREVIEWS"] == "1"
    }()

    /// `-demo-appearance light` (or `dark`) forces Blue hour (or Night) so CI can photograph both;
    /// without it the demo follows the phone.
    static let appearance: AppearanceChoice = {
        let args = ProcessInfo.processInfo.arguments
        guard let i = args.firstIndex(of: "-demo-appearance"), i + 1 < args.count else { return .standard }
        switch args[i + 1] {
        case "light": return AppearanceChoice(theme: .blueHour, accent: .moon)
        case "dark": return AppearanceChoice(theme: .night, accent: .moon)
        default: return ThemeChoice(rawValue: args[i + 1]).map { AppearanceChoice(theme: $0, accent: .moon) } ?? .standard
        }
    }()

    /// The screen named after `-demo-screen`, if any.
    static let screen: DemoScreen? = {
        let args = ProcessInfo.processInfo.arguments
        guard isOn, let i = args.firstIndex(of: "-demo-screen"), i + 1 < args.count else { return nil }
        return DemoScreen(rawValue: args[i + 1])
    }()
}

/// Screens CI photographs, one launch each (see `.github/workflows/ios.yml`, job `screenshots`).
/// To add one: add a case, handle it in `Router.openDemoScreen(_:)`, and list it in the workflow.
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
    case searchHome = "search-home", searchTypeahead = "search-typeahead", searchRunning = "search-running", releaseSheet = "release-sheet", album, artist, radar, stats, playlistImport = "playlist-import"
    case downloadsEmpty = "downloads-empty", reviewEmpty = "review-empty", requests, profileMenu = "profile-menu", signIn = "sign-in", pairing
    case reviewDetail = "review-detail", reviewDeleted = "review-deleted", downloadSheet = "download-sheet"
    case appearance
}
