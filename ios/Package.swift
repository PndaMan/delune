// swift-tools-version: 6.3
import PackageDescription

// The app's logic, built and tested on Linux in the Swift container (README.md, "Test without a Mac").
// The app itself is the Xcode project from project.yml, which doesn't read this file.
//
// `sources` lists the files that build without Apple's frameworks, where they already are. A folder
// counts for everything in it. When a test can't find a type: list its file here, or if that's a
// view, move the plain part into a file of its own. Every file in DeluneTests runs here; what needs a
// real iPhone framework sits behind `#if canImport(...)` and runs on the Mac only.

let app = [
    "API",
    "App/AppModel.swift",
    "App/LaunchPairing.swift",
    "App/LiveTopics.swift",
    "App/OnePerLaunch.swift",
    "App/Removals.swift",
    "App/Router.swift",
    "App/ScreenCache.swift",
    "App/Starts.swift",
    "App/WidgetPublisher.swift",
    "Connection",
    "Demo",
    "Reports",
    "Screens/Diary/DiaryModel.swift",
    "Screens/Downloads/DownloadsModel.swift",
    "Screens/Downloads/DownloadsNavigation.swift",
    "Screens/Downloads/HuntSheetPlan.swift",
    "Screens/Downloads/StatusLook.swift",
    "Screens/Downloads/HuntsModel.swift",
    "Screens/Downloads/Requests.swift",
    "Screens/Downloads/When.swift",
    "Screens/Downloads/WishlistModel.swift",
    "Screens/Explore/ExploreModel.swift",
    "Screens/Explore/ExploreNavigation.swift",
    "Screens/Identify/IdentifyModel.swift",
    "Screens/Inbox/InboxModel.swift",
    "Screens/Inbox/InboxText.swift",
    "Screens/Library/SplitAlbumsModel.swift",
    "Screens/Pairing/PairingLink.swift",
    "Screens/Playlists/Nautiline.swift",
    "Screens/Playlists/PlaylistsModel.swift",
    "Screens/Search/AlbumSongsModel.swift",
    "Screens/Search/FollowsModel.swift",
    "Screens/Search/GetAbilities.swift",
    "Screens/Search/LibraryCopy.swift",
    "Screens/Search/RecentlyOpened.swift",
    "Screens/Search/SearchFormat.swift",
    "Screens/Search/SearchModel.swift",
    "Screens/Search/SearchRoute.swift",
    "Screens/Settings/AlbumLinks.swift",
    "Screens/Settings/CheckPhase.swift",
    "Screens/Settings/ConnectionDraft.swift",
    "Screens/Settings/ExternalDraft.swift",
    "Screens/Settings/LibraryChecksModel.swift",
    "Screens/Settings/LibraryJobs.swift",
    "Screens/Settings/SettingsAccess.swift",
    "Screens/Settings/SettingsNavigation.swift",
    "Screens/Settings/SettingsOutline.swift",
    "Screens/Settings/SpeedSchedule.swift",
    "Screens/Settings/UnlinkFlow.swift",
    "Screens/Settings/UnplayedModel.swift",
    "Screens/Soulseek/ChatLayout.swift",
    "Screens/Soulseek/ShareTreeIndex.swift",
    "Screens/Soulseek/SoulseekModel.swift",
    "Screens/Soulseek/SoulseekNavigation.swift",
    "Screens/Soulseek/UploadsModel.swift",
    "UI/Components/CoverState.swift",
    "UI/Components/HuntSheets.swift",
    "UI/Components/PlainReason.swift",
    "UI/Components/Toast.swift",
    "UI/Format.swift",
    "UI/Theme/Look.swift",
    "UI/Theme/Palette.swift",
]

let shared = [
    "DeluneLink.swift",
    "IdentifyIntent.swift",
    "RefreshIntent.swift",
    "SnapshotStore.swift",
    "WidgetDay.swift",
    "WidgetSnapshot.swift",
]

let package = Package(
    name: "Delune",
    targets: [
        .target(
            name: "Delune",
            path: ".",
            sources: app.map { "Delune/" + $0 } + shared.map { "Shared/" + $0 } + ["Linux"]
        ),
        .testTarget(name: "DeluneTests", dependencies: ["Delune"], path: "DeluneTests", exclude: ["Fixtures"]),
    ],
    swiftLanguageModes: [.v6]
)
