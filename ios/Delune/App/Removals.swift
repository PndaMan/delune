import Observation
import SwiftUI

/// Every delete works the same way (web: lib/removal.ts): the row leaves at once, comes back if
/// the server says no, and one alert says why. A 404 counts as done: it was already gone.
///
///     await Removals.shared.run("Couldn't remove", id: item.id,
///                               take: { items.removeAll { $0.id == item.id } },
///                               putBack: { items = before }) {
///         try await app.api { try await $0.removeFromWishlist(item.id) }
///     }
///
/// Confirm first only when it can't be undone (files leave the disk, a copy downloading is thrown
/// away); clearing something from a list never asks. Deleting from a detail screen goes back to
/// the list first and then calls this, so the row is seen leaving.
@MainActor
@Observable
final class Removals {
    static let shared = Removals()

    struct Failure: Identifiable, Equatable {
        let id = UUID()
        let title: String
        let message: String
    }

    var failure: Failure?
    /// Ids on their way out. Refreshes leave these out, so a list fetched just before the delete
    /// can't bring the row back.
    private(set) var pending: Set<String> = []

    /// Long enough for a pop or a sheet to finish leaving.
    static let afterTransition: Duration = .milliseconds(450)

    /// False while `id` is being deleted.
    func keeps(_ id: String) -> Bool { !pending.contains(id) }

    /// Takes the row out (animated), asks the server, and puts it back with an alert if that fails.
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
            Haptics.light()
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
            failure = Failure(title: failureTitle, message: error.localizedDescription)
            return false
        }
    }
}

extension APIError {
    /// 404: whatever it was isn't there (or isn't yours).
    var isNotFound: Bool {
        if case .server(status: 404, _, _) = self { return true }
        return false
    }
}

/// The alert a failed delete shows. Attach once per presentation layer: the tabs (off while a
/// router sheet is up) and any sheet that deletes things itself.
struct RemovalFailureAlert: ViewModifier {
    var enabled = true

    func body(content: Content) -> some View {
        let removals = Removals.shared
        content.alert(
            removals.failure?.title ?? "",
            isPresented: Binding(
                get: { enabled && removals.failure != nil },
                set: { if !$0 { removals.failure = nil } }
            ),
            presenting: removals.failure
        ) { _ in
            Button("OK", role: .cancel) {}
        } message: { failure in
            Text(failure.message)
        }
    }
}

extension View {
    func removalFailureAlert(enabled: Bool = true) -> some View {
        modifier(RemovalFailureAlert(enabled: enabled))
    }
}
