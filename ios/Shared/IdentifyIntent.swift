import AppIntents
import Foundation

/// Opens delune already listening for the song that's playing. Runs from the Control Center and
/// Lock Screen control, the Action button, Siri and Shortcuts. Built into the app and the widget
/// extension, so the control can run it from either.
struct OpenIdentifyIntent: AppIntent {
    static let title: LocalizedStringResource = "Identify a song"

    func perform() async throws -> some IntentResult & OpensIntent {
        .result(opensIntent: OpenURLIntent(DeluneLink.identify))
    }
}
