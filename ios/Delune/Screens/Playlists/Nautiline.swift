import Foundation
#if canImport(UIKit)
    import UIKit
#endif

/// Nautiline, the Navidrome client: where a saved playlist's Navidrome copy gets played.
///
/// Nautiline publishes no URL scheme or universal links (checked Dec 2026: its App Store page,
/// nautiline.app and its Help page say nothing, and nautiline.app has no
/// apple-app-site-association). So the app is probed with `nautiline://`, listed in
/// LSApplicationQueriesSchemes: if Nautiline ever registers it, ⋯ opens the app; until then
/// ⋯ opens its App Store page, which shows Open when it's installed.
enum Nautiline {
    static let appStoreID = "6755918140"
    static let scheme = "nautiline"

    static let appURL = URL(string: "\(scheme)://")!
    static let storeURL = URL(string: "https://apps.apple.com/app/id\(appStoreID)")!

    /// The ⋯ item for one playlist.
    struct Item: Equatable {
        var title: String
        var symbol: String
        var url: URL
    }

    /// Only playlists mirrored into Navidrome are in Nautiline; the rest get no item.
    static func item(for playlist: SavedPlaylist, installed: Bool) -> Item? {
        guard playlist.navidromeId != nil else { return nil }
        return installed
            ? Item(title: "Open in Nautiline", symbol: "arrow.up.forward.app", url: appURL)
            : Item(title: "Get Nautiline", symbol: "arrow.down.app", url: storeURL)
    }

    #if canImport(UIKit)
    /// Whether something on the phone answers `nautiline://`.
    @MainActor static var installed: Bool { UIApplication.shared.canOpenURL(appURL) }
    #endif
}
