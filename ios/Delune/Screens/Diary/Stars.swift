import SwiftUI

/// Five stars in the moon's gold. Faded for a suggestion. With `onRate`, each star is a button
/// that sets that many (VoiceOver: swipe up or down).
struct Stars: View {
    var value: Int
    var size: CGFloat = 14
    var faded = false
    var onRate: ((Int) -> Void)? = nil

    init(_ display: StarDisplay, size: CGFloat = 14, onRate: ((Int) -> Void)? = nil) {
        self.value = display.stars
        self.faded = display.isFaded
        self.size = size
        self.onRate = onRate
    }

    init(value: Int, size: CGFloat = 14, faded: Bool = false, onRate: ((Int) -> Void)? = nil) {
        self.value = value
        self.size = size
        self.faded = faded
        self.onRate = onRate
    }

    var body: some View {
        if let onRate {
            HStack(spacing: 0) {
                ForEach(1..<6, id: \.self) { n in
                    Button { onRate(n) } label: {
                        star(n)
                            // A finger-sized target around small stars.
                            .frame(width: max(size + 6, 26), height: max(size + 12, 32))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .sensoryFeedback(.selection, trigger: value)
            .accessibilityElement()
            .accessibilityLabel(spoken)
            .accessibilityAdjustableAction { direction in
                switch direction {
                case .increment: onRate(min(5, value + 1))
                case .decrement: onRate(max(1, value - 1))
                @unknown default: break
                }
            }
        } else {
            HStack(spacing: max(1, size * 0.14)) {
                ForEach(1..<6, id: \.self) { n in star(n) }
            }
            .accessibilityElement()
            .accessibilityLabel(spoken)
        }
    }

    private func star(_ n: Int) -> some View {
        let filled = n <= value
        return Image(systemName: filled ? "star.fill" : "star")
            .font(.system(size: size, weight: .medium)) // type-scale: fixed
            .foregroundStyle(filled ? Color.qualityHiRes.opacity(faded ? 0.42 : 1) : Color.inkTertiary)
            .contentTransition(.symbolEffect(.replace))
    }

    private var spoken: String {
        if value == 0 { return "Not rated" }
        let count = value == 1 ? "1 star" : "\(value) stars"
        return faded ? "Suggested \(count)" : count
    }
}

#Preview {
    VStack(alignment: .leading, spacing: Spacing.m) {
        Stars(value: 4)
        Stars(value: 4, faded: true)
        Stars(value: 3, size: 30) { _ in }
        Stars(.suggested(4), size: 30) { _ in }
    }
    .padding(Spacing.page)
    .nightSky()
}
