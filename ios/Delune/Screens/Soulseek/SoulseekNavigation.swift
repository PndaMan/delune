import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// The Soulseek tab's navigation, so links and demo screenshots can push into it.
@MainActor
@Observable
final class SoulseekNavigation {
    static let shared = SoulseekNavigation()
    var path = NavigationPath()
}
