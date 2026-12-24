import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Every delete works the same way (web: lib/removal.ts): the row leaves at once, comes back if
/// the server says no, and one error toast says why. A 404 counts as done: it was already gone.
///
///     await Removals.shared.run("Couldn't remove", id: item.id,
///                               take: { items.removeAll { $0.id == item.id } },
///                               putBack: { items = before }) {
///         try await app.api { try await $0.removeFromWishlist(item.id) }
///     }
///
/// `runWithUndo` is Mail's delete: the row goes, a toast offers Undo for six seconds, and the
/// server hears when the toast goes, so nothing needs confirming first (round 9). Confirm only
/// what can't be taken back at all. Deleting from a detail screen goes back to the list first and
/// then calls this, so the row is seen leaving.
@MainActor
@Observable
final class Removals {
    @OnePerLaunch static var shared = Removals()

    /// Ids on their way out. Refreshes leave these out, so a list fetched just before the delete
    /// can't bring the row back.
    fileprivate(set) var pending: Set<String> = []

    /// Long enough for a pop or a sheet to finish leaving.
    static let afterTransition: Duration = .milliseconds(450)

    /// False while `id` is being deleted.
    func keeps(_ id: String) -> Bool { !pending.contains(id) }

    /// Keeps `id` out of refreshes while a removal of several at once (one Undo) waits.
    func hold(_ id: String) { pending.insert(id) }
    func release(_ id: String) { pending.remove(id) }

    /// Takes the row out (animated), asks the server, and puts it back with an error toast if that fails.
    @discardableResult
    func run(
        _ failureTitle: String, id: String,
        take: () -> Void, putBack: () -> Void,
        _ call: () async throws -> Void
    ) async -> Bool {
        pending.insert(id)
        withAnimation(.smooth) { take() }
        do {
            try await call()
            Haptics.impact()
            // A poll that set off before the delete may still land; keep it out a little longer.
            Task {
                try? await Task.sleep(for: .seconds(3))
                pending.remove(id)
            }
            return true
        } catch {
            let error = APIError.from(error)
            if error.isNotFound {
                pending.remove(id)
                return true
            }
            pending.remove(id)
            Haptics.error()
            withAnimation(.smooth) { putBack() }
            Toasts.shared.show(Self.failureMessage(failureTitle, error.localizedDescription), tone: .error)
            return false
        }
    }
}

extension Removals {
    /// The row goes at once with Undo in a toast; `call` runs when the toast goes without Undo.
    /// A failure puts the row back and the toast says why. `then` runs after the call (a refresh).
    func runWithUndo(
        _ message: String, id: String,
        take: () -> Void,
        putBack: @escaping @MainActor () -> Void,
        _ call: @escaping @MainActor () async throws -> Void,
        then: (@MainActor () async -> Void)? = nil
    ) {
        pending.insert(id)
        Toasts.shared.undoable(
            message,
            apply: take,
            revert: { [weak self] in
                self?.pending.remove(id)
                putBack()
            },
            commit: { [weak self] in
                do {
                    try await call()
                } catch {
                    guard APIError.from(error).isNotFound else { throw error }
                }
                // A poll that set off before the delete may still land; keep it out a little longer.
                Task { @MainActor [weak self] in
                    try? await Task.sleep(for: .seconds(3))
                    self?.pending.remove(id)
                }
                await then?()
            }
        )
    }
}

extension APIError {
    /// 404: whatever it was isn't there (or isn't yours).
    var isNotFound: Bool {
        if case .server(status: 404, _, _) = self { return true }
        return false
    }
}

extension Removals {
    /// One line for the toast: "Couldn't remove. Can't reach your server."
    nonisolated static func failureMessage(_ title: String, _ reason: String) -> String {
        let title = title.trimmingCharacters(in: CharacterSet(charactersIn: ". "))
        guard !title.isEmpty else { return reason }
        guard !reason.isEmpty else { return title }
        return "\(title). \(reason)"
    }
}

#if canImport(SwiftUI)
/// A failed delete is an error toast now, like every other failure (simplicity audit S26). The
/// modifier stays so the layers that attached it don't change; it adds nothing.
struct RemovalFailureAlert: ViewModifier {
    var enabled = true

    func body(content: Content) -> some View { content }
}

extension View {
    func removalFailureAlert(enabled: Bool = true) -> some View {
        modifier(RemovalFailureAlert(enabled: enabled))
    }
}
#endif
