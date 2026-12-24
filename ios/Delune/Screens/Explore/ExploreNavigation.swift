import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Screens pushed inside Explore. Artist and album pages from Search push here too (`SearchRoute`).
enum ExploreRoute: Hashable, Sendable {
    /// One pick's album page: the album page, with Not for me and what it's like. Carries the
    /// pick, so it opens whatever the server still remembers.
    case pick(Pick)
    /// A pick from a link, by id: found in Explore or asked of the server, then its album page.
    case pickLink(String)
    /// A whole row of picks, by its seed or kind (`ExploreRow.routeKey`).
    case row(String)
    /// A shelf's page that keeps going, by its id, with its title.
    case shelf(String, String)
}

/// The Explore tab's navigation, so demo screenshots can push into it.
@MainActor
@Observable
final class ExploreNavigation {
    @OnePerLaunch static var shared = ExploreNavigation()
    var path = NavigationPath()
}
