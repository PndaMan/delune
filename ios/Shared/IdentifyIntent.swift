import Foundation
#if canImport(AppIntents)
    import AppIntents

/// Opens delune already listening for the song that's playing. Runs from the Control Center and
/// Lock Screen control, the Action button, Siri and Shortcuts. Built into the app and the widget
/// extension, so the control can name it.
///
/// It runs in the app (`.foreground`), which then routes to Identify. It can't hand back an
/// `OpenURLIntent`: that only opens universal links, and delune's links are `delune://`.
struct OpenIdentifyIntent: AppIntent {
    static let title: LocalizedStringResource = "Identify a song"
    static let supportedModes: IntentModes = .foreground

    @MainActor
    func perform() async throws -> some IntentResult {
        IdentifyLaunch.request()
        return .result()
    }
}
#endif

/// Carries an Identify request from the intent to the app's router, which may not be set up yet
/// when the system launches the app to run the intent.
@MainActor
enum IdentifyLaunch {
    private static var handler: (@MainActor () -> Void)?
    /// A request that came before the app attached.
    private(set) static var pending = false

    static func request() {
        if let handler { handler() } else { pending = true }
    }

    /// The app calls this once at launch; a request that's already waiting runs now.
    static func attach(_ handler: @escaping @MainActor () -> Void) {
        self.handler = handler
        if pending {
            pending = false
            handler()
        }
    }

    /// For tests.
    static func reset() {
        handler = nil
        pending = false
    }
}
