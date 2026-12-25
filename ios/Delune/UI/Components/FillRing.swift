import SwiftUI

/// A small ring that fills, for a row or a button.
struct FillRing: View {
    var progress: Double
    var size: CGFloat = 18
    var tint: Color = .brand

    var body: some View {
        ZStack {
            Circle().stroke(Color.ink.opacity(0.15), lineWidth: 2.5)
            Circle()
                .trim(from: 0, to: max(0.03, min(1, progress)))
                .stroke(tint, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .animation(.smooth, value: progress)
        }
        .padding(1) // spacing: the stroke's half width
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
