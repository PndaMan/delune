import Foundation

/// What a library check's screen shows. Every state but `loading` is an answer, and `loading`
/// only lasts until the first request does: a check that's running says how far it has got, and
/// one that failed says why with Try again.
enum CheckPhase: Equatable {
    case loading
    case failed(String)
    /// The first check is running: nothing to show yet but how far it has got.
    case checking(CheckProgress?)
    /// Results, with why the newest check failed when it did (these are from the one before).
    case ready(failed: String?)

    static func of<Value: BackgroundCheck>(_ value: Value?, error: String?) -> CheckPhase {
        guard let value else { return error.map(CheckPhase.failed) ?? .loading }
        if value.checkedAt == nil {
            if let why = value.error, value.checking != true { return .failed(why) }
            if value.checking == true { return .checking(value.progress) }
        }
        return .ready(failed: value.error ?? error)
    }
}

extension CheckPhase {
    /// A check that can't run until the music folder is set or readable: Try again would only fail
    /// again, so the screen says why and opens Connections instead.
    static func needsFolder(_ why: String) -> Bool {
        why == "No library folder is configured." || why == "Can't read the music folder."
    }
}
