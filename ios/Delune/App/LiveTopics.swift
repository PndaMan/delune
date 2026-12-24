import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Topics on `/api/v1/events`, for screens that keep their own data rather than a shared model.
enum LiveTopic {
    /// Whether `topic` is one of `names`. "all" (the server lost track, or the app reconnected)
    /// matches everything.
    nonisolated static func matches(_ topic: String, _ names: Set<String>) -> Bool {
        topic == "all" || names.contains(topic)
    }
}

#if canImport(SwiftUI)
extension View {
    /// Reload when the server says one of `topics` changed, or after a gap.
    func onTopic(_ topics: Set<String>, perform action: @escaping @MainActor () async -> Void) -> some View {
        modifier(OnTopic(topics: topics, action: action))
    }
}

private struct OnTopic: ViewModifier {
    @Environment(AppModel.self) private var app
    let topics: Set<String>
    let action: @MainActor () async -> Void

    func body(content: Content) -> some View {
        content.onChange(of: app.lastTopic.seq) {
            guard LiveTopic.matches(app.lastTopic.name, topics) else { return }
            Task { await action() }
        }
    }
}
#endif
