import Foundation
import Observation

/// Unlinking asks first, and says why on the row when it didn't go. `confirm` only runs after
/// `ask`, so a stray call can't unlink anything.
@MainActor
@Observable
final class UnlinkFlow {
    /// The confirmation is showing.
    var confirming = false
    private(set) var busy = false
    private(set) var problem: String?
    @ObservationIgnored private var asked = false

    func ask() {
        problem = nil
        asked = true
        confirming = true
    }

    /// The confirmed unlink. True when it went.
    @discardableResult
    func confirm(_ unlink: @MainActor () async throws -> Void) async -> Bool {
        guard asked else { return false }
        asked = false
        confirming = false
        busy = true
        defer { busy = false }
        do {
            try await unlink()
            Haptics.success()
            return true
        } catch {
            guard !APIError.from(error).isCancelled else { return false }
            problem = APIError.message(error)
            Haptics.error()
            return false
        }
    }
}
