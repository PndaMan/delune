import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Every start works the same way (the other half of `Removals`): what was tapped shows as started
/// at once, the server is asked in the background, and if it says no the thing stays where it is,
/// marked as not started, with one line saying why.
///
///     Starts.shared.run(id, show: { items.insert(placeholder, at: 0) }) {
///         try await server.api { try await $0.addToWishlist(request) }
///     } done: { added in
///         replace(placeholder, with: added)
///     } failed: { error in
///         markFailed(placeholder, error.localizedDescription)
///     }
///
/// The call runs in its own task, so leaving the screen doesn't stop it. Models keep the shown
/// state (a placeholder row, a status set ahead of the server); this keeps which ids are still on
/// their way and why one didn't go, so any screen can ask without knowing which model did it.
@MainActor
@Observable
final class Starts {
    @OnePerLaunch static var shared = Starts()

    /// Ids on their way to the server.
    private(set) var pending: Set<String> = []
    /// Why a start didn't go, by id. Stays until the same thing is tried again or `clear`ed.
    private(set) var reasons: [String: String] = [:]
    /// The ids whose start failed in a way worth trying again as it is (`APIError.isTransient`).
    private(set) var transient: Set<String> = []

    func isStarting(_ id: String) -> Bool { pending.contains(id) }
    func reason(_ id: String) -> String? { reasons[id] }
    /// Try again would help: the server couldn't be reached or broke. A refusal says the same again.
    func isTransient(_ id: String) -> Bool { transient.contains(id) }

    /// Forget why `id` didn't start (it was stopped, or tried again).
    func clear(_ id: String) {
        reasons[id] = nil
        transient.remove(id)
    }

    /// Marks ids as on their way. `run` does this itself; batches that send in parts use it to
    /// show every part as started before the first one is sent.
    func begin(_ ids: [String]) {
        for id in ids {
            pending.insert(id)
            reasons[id] = nil
            transient.remove(id)
        }
    }

    /// The server answered for `ids`: done, or not with `error`.
    func finish(_ ids: [String], _ error: APIError? = nil) {
        for id in ids {
            pending.remove(id)
            reasons[id] = error.map(Self.reason)
            if error?.isTransient == true { transient.insert(id) } else { transient.remove(id) }
        }
    }

    /// Shows the start (animated), asks the server in a task of its own, then runs `done` or
    /// `failed` (also animated). The task's value is the outcome, for callers that still wait.
    @discardableResult
    func run<T: Sendable>(
        _ id: String,
        show: () -> Void = {},
        _ call: @escaping @MainActor @Sendable () async throws -> T,
        done: @escaping @MainActor @Sendable (T) -> Void = { _ in },
        failed: @escaping @MainActor @Sendable (APIError) -> Void = { _ in }
    ) -> Task<Result<T, APIError>, Never> {
        begin([id])
        withAnimation(.smooth) { show() }
        Haptics.impact()
        return Task { @MainActor in
            do {
                let value = try await call()
                self.finish([id])
                withAnimation(.smooth) { done(value) }
                return .success(value)
            } catch {
                let error = APIError.from(error)
                self.finish([id], error)
                Haptics.error()
                withAnimation(.smooth) { failed(error) }
                return .failure(error)
            }
        }
    }

    func reset() {
        pending = []
        reasons = [:]
        transient = []
    }

    /// The line to show for a start that didn't go.
    nonisolated static func reason(_ error: APIError) -> String { error.localizedDescription }
}

/// Ids for things shown before the server has made them: `starting:` and a key from what was
/// asked for, so a second tap on the same album finds the first one's placeholder.
enum StartKey {
    static let prefix = "starting:"

    static func id(_ parts: String...) -> String {
        prefix + parts.map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }.joined(separator: "\n")
    }

    static func isPlaceholder(_ id: String) -> Bool { id.hasPrefix(prefix) }
}

/// How a model reaches the server: the app's signed-in client, or (in tests) one given to it.
struct ServerRoute: Sendable {
    var client: (any DeluneAPI)? = nil

    static let app = ServerRoute()

    /// The app's own server: side effects like asking for notifications only happen then.
    var isApp: Bool { client == nil }

    @MainActor
    func api<T: Sendable>(_ op: @Sendable (any DeluneAPI) async throws -> T) async throws -> T {
        if let client { return try await op(client) }
        return try await AppModel.shared.api(op)
    }
}
