import SwiftUI

extension View {
    /// The album art that grows into the next screen (pair with `zoomDestination`).
    func zoomSource(id: some Hashable, in namespace: Namespace.ID) -> some View {
        matchedTransitionSource(id: id, in: namespace)
    }

    /// The screen the album art grows into.
    func zoomDestination(id: some Hashable, in namespace: Namespace.ID) -> some View {
        navigationTransition(.zoom(sourceID: id, in: namespace))
    }
}

/// Section heading in a plain list: big, bold, sentence case. Prefer `SectionHeader`.
struct SectionTitle: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .plexStyle(.section)
            .foregroundStyle(.ink)
            .textCase(nil)
            .padding(.top, Spacing.xs)
    }
}
