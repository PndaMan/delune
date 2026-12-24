import Foundation
#if canImport(WidgetKit)
    import AppIntents
    import WidgetKit

/// The widgets' Refresh button. It works in place: the widget stays on the Home Screen while the
/// app, woken in the background, asks the server again and writes a new snapshot.
///
/// It's a `LiveActivityIntent` so the system runs it in the app's process, not the widget
/// extension's: only the app holds the session token, and it never goes into the App Group. Built
/// into both targets so the widget can name it; where the app hasn't attached (the extension), it
/// just redraws from the last snapshot.
struct RefreshWidgetsIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Refresh widgets"
    static let isDiscoverable = false

    @MainActor
    func perform() async throws -> some IntentResult {
        await WidgetRefresh.run()
        return .result()
    }
}
#endif

/// Carries a Refresh from the intent to the app's `WidgetPublisher`.
@MainActor
enum WidgetRefresh {
    private static var handler: (@MainActor () async -> Void)?

    /// The app calls this once at launch.
    static func attach(_ handler: @escaping @MainActor () async -> Void) {
        self.handler = handler
    }

    static func run() async {
        if let handler {
            await handler()
        } else {
            #if canImport(WidgetKit)
            WidgetCenter.shared.reloadAllTimelines()
            #endif
        }
    }

    /// For tests.
    static func reset() {
        handler = nil
    }

    static var isAttached: Bool { handler != nil }
}
