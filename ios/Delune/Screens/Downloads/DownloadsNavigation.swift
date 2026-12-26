import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Screens pushed inside the Downloads tab. Search's pages (an album, its artist) push here too.
enum DownloadsRoute: Hashable, Sendable {
    case requests
    /// Everything ready to check, and what was imported lately.
    case readyToCheck
    /// One download's check, by job id.
    case review(String)
    /// Everything downloaded and requested, from ⋯.
    case history
    /// What delune keeps looking for, from ⋯ and "On your wishlist" toasts.
    case wishlist
    /// Better copies of what the library holds, from ⋯ (people who approve) and better-copy alerts.
    case upgrades
    /// One download up close (`JobPage`), by job id: a page, never a sheet.
    case job(String)
}

/// The Downloads tab's navigation, so links (and demo screenshots) can push into it.
@MainActor
@Observable
final class DownloadsNavigation {
    @OnePerLaunch static var shared = DownloadsNavigation()
    /// Downloads' own pages and Search's (an album opened from a row stays in this tab).
    var path = NavigationPath()
    /// The hunt whose sheet is open.
    var openHunt: Hunt?
    /// How deep each open check sits, so one can be closed by job id (`ReviewNavigation.close`).
    var reviewDepth: [String: Int] = [:]

    /// Downloads at this page alone.
    func show(_ route: DownloadsRoute) {
        path = NavigationPath([route])
    }

    /// One download's page, pushed over where you are in Downloads.
    func openJob(_ job: DownloadJob) {
        path.append(DownloadsRoute.job(job.id))
    }

    /// An album's page, pushed here: every album row opens the album, in the tab you're in.
    func openAlbum(title: String, artist: String?) {
        path.append(SearchRoute.album(AlbumHit(title: title, artist: artist ?? "")))
    }
}
