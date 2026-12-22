import SwiftUI

/// A row's name and its value side by side, stacked at accessibility text sizes (AX1–AX5) so the name
/// keeps its one line and the value isn't squeezed into an ellipsis. Apple's Settings rows do the same.
struct AdaptiveRow<Content: View>: View {
    var alignment: VerticalAlignment
    var spacing: CGFloat
    var content: Content
    @Environment(\.dynamicTypeSize) private var typeSize

    init(alignment: VerticalAlignment = .firstTextBaseline, spacing: CGFloat = Spacing.s, @ViewBuilder content: () -> Content) {
        self.alignment = alignment
        self.spacing = spacing
        self.content = content()
    }

    var body: some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: Spacing.hair))
            : AnyLayout(HStackLayout(alignment: alignment, spacing: spacing))
        layout { content }
    }
}
