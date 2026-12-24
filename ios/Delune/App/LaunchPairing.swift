#if DEBUG
import Foundation

/// A server and session handed over at launch, for the walks (ios/walks/README.md): the app opens paired to a
/// throwaway server, without pairing by hand and without touching what's saved on the phone. Debug builds only;
/// a Release build has none of this.
enum LaunchPairing {
    static let server: URL? = value("DELUNE_WALK_SERVER").flatMap(URL.init(string:))
    static let token: String? = value("DELUNE_WALK_TOKEN")

    private static func value(_ name: String) -> String? {
        ProcessInfo.processInfo.environment[name].flatMap { $0.isEmpty ? nil : $0 }
    }
}
#endif
