import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Short messages at the bottom of the screen (docs/ui-rounds/round-9/feedback.md; web: lib/toast.ts).
/// One at a time, one action at most, gone after a few seconds or a swipe down:
/// - failures, with the reason: `Toasts.shared.error(APIError.message(error))`;
/// - the few results worth saying (an import finished somewhere else);
/// - reversible actions, with Undo, instead of asking first: `Toasts.shared.undoable(...)`.
///
/// Silent success is the default; a tap that obviously worked says nothing.
@MainActor
@Observable
final class Toasts {
    @OnePerLaunch static var shared = Toasts()

    struct Item: Identifiable, Equatable {
        enum Tone { case info, error }

        let id = UUID()
        let message: String
        var tone: Tone = .info
        var actionTitle: String?
    }

    /// Long enough to read and to reach Undo (Material: 4–10 s).
    static let duration: Duration = .seconds(6)
    static let shortDuration: Duration = .milliseconds(3500)

    private(set) var current: Item?
    /// Hosts in the order they appeared; only the newest (the sheet on top) shows the toast.
    private(set) var hosts: [UUID] = []

    private var action: (() -> Void)?
    /// Runs when the toast goes without its action: an undoable change's commit.
    private var onClose: (() -> Void)?
    private var timer: Task<Void, Never>?

    /// A message, and maybe one action ("Open"). A problem report names an error by where it was
    /// shown (`file`, `line`), never by its message.
    func show(
        _ message: String, tone: Item.Tone = .info, action: (title: String, run: () -> Void)? = nil,
        file: StaticString = #fileID, line: UInt = #line
    ) {
        if tone == .error { ReportLog.shared.showed(error: nil, file: file, line: line) }
        present(Item(message: message, tone: tone, actionTitle: action?.title), action: action?.run, onClose: nil,
                for: tone == .error || action != nil ? Self.duration : Self.shortDuration)
    }

    func error(_ message: String, file: StaticString = #fileID, line: UInt = #line) {
        Haptics.error()
        show(message, tone: .error, file: file, line: line)
    }

    /// Mail's delete: `apply` runs now and a toast offers Undo for six seconds. `commit` (the server
    /// call) runs only when the toast goes without Undo, or when the app leaves the foreground, so
    /// Undo never needs a second call. A failed commit runs `revert` and says why.
    func undoable(
        _ message: String,
        apply: () -> Void,
        revert: @escaping @MainActor () -> Void,
        commit: @escaping @MainActor () async throws -> Void
    ) {
        withAnimation(.smooth(duration: 0.25)) { apply() }
        Haptics.impact()
        present(
            Item(message: message, actionTitle: "Undo"),
            action: { withAnimation(.smooth(duration: 0.25)) { revert() } },
            onClose: {
                Task { @MainActor [commit, revert] in
                    do {
                        try await commit()
                    } catch {
                        withAnimation(.smooth(duration: 0.25)) { revert() }
                        Toasts.shared.error(APIError.message(error))
                    }
                }
            },
            for: Self.duration
        )
    }

    /// The toast's button.
    func tapAction() {
        let run = action
        onClose = nil
        close()
        run?()
    }

    /// Gone without its action: an undoable change happens now.
    func dismiss() {
        let commit = onClose
        onClose = nil
        close()
        commit?()
    }

    /// Leaving the foreground sends whatever is still waiting on Undo.
    func flush() {
        guard onClose != nil else { return }
        dismiss()
    }

    func register(_ host: UUID) { hosts.append(host) }
    func unregister(_ host: UUID) { hosts.removeAll { $0 == host } }

    private func present(_ item: Item, action: (() -> Void)?, onClose: (() -> Void)?, for duration: Duration) {
        // One at a time: the one showing goes first, and if it was undoable it happens now.
        if current != nil { dismiss() }
        self.action = action
        self.onClose = onClose
        withAnimation(.smooth(duration: 0.25)) { current = item }
        AccessibilityNotification.Announcement(item.actionTitle.map { "\(item.message). \($0) available" } ?? item.message).post()
        let id = item.id
        timer = Task { [weak self] in
            try? await Task.sleep(for: duration)
            guard !Task.isCancelled, let self, self.current?.id == id else { return }
            self.dismiss()
        }
    }

    private func close() {
        timer?.cancel()
        timer = nil
        action = nil
        withAnimation(.smooth(duration: 0.2)) { current = nil }
    }
}

#if canImport(SwiftUI)
/// Where toasts show: attached once at the root and inside each sheet (`glassSheet` does it), so the
/// toast is always on the top layer.
struct ToastHost: ViewModifier {
    /// Room for what sits at the bottom of this layer (the tab bar at the root).
    var bottomInset: CGFloat = 0
    @State private var id = UUID()
    private var toasts: Toasts { Toasts.shared }

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if toasts.hosts.last == id, let item = toasts.current {
                    ToastView(item: item)
                        .padding(.horizontal, Spacing.page)
                        .padding(.bottom, bottomInset + Spacing.s)
                        .id(item.id)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .onAppear { toasts.register(id) }
            .onDisappear { toasts.unregister(id) }
    }
}

extension View {
    func toastHost(bottomInset: CGFloat = 0) -> some View { modifier(ToastHost(bottomInset: bottomInset)) }
}

/// One toast: the message and its one action on glass, like the system's own HUDs.
struct ToastView: View {
    let item: Toasts.Item
    @State private var drag: CGFloat = 0

    var body: some View {
        HStack(spacing: Spacing.s) {
            if item.tone == .error {
                Image(systemName: "exclamationmark.circle.fill")
                    .foregroundStyle(.danger)
            }
            Text(item.message)
                .font(.plex(.detail))
                .foregroundStyle(.ink)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let title = item.actionTitle {
                Button(title) { Toasts.shared.tapAction() }
                    .font(.plex(.bodyMedium))
                    .foregroundStyle(.brand)
                    .hitTarget()
            }
        }
        .padding(.horizontal, Spacing.l)
        .padding(.vertical, Spacing.s)
        .frame(minHeight: Spacing.hit + Spacing.xs)
        .glassEffect(.regular, in: .capsule)
        .offset(y: max(0, drag))
        .gesture(
            DragGesture(minimumDistance: 8)
                .onChanged { drag = $0.translation.height }
                .onEnded { value in
                    if value.translation.height > 30 { Toasts.shared.dismiss() } else { withAnimation(.smooth) { drag = 0 } }
                }
        )
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: "Dismiss") { Toasts.shared.dismiss() }
    }
}

#Preview("Toasts") {
    VStack(spacing: Spacing.l) {
        ToastView(item: .init(message: "Removed", actionTitle: "Undo"))
        ToastView(item: .init(message: "Can't reach your server.", tone: .error))
    }
    .padding()
    .nightSky()
}
#endif
