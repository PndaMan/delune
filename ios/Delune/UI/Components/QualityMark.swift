import SwiftUI

/// Quality as colour: the label ("FLAC 24/96", "MP3 320") in its tier's colour, or a small dot
/// beside quiet text. Never a pill.
struct QualityMark: View {
    enum Style {
        /// Coloured text.
        case text
        /// A coloured dot, then the label in secondary ink. For dense rows.
        case dot
    }

    var label: String
    var tier: QualityTier
    var style: Style = .text

    var body: some View {
        switch style {
        case .text:
            Text(label)
                .font(.plex(.caption))
                .monospacedDigit()
                .foregroundStyle(tier.color)
        case .dot:
            HStack(spacing: Spacing.xs) {
                Circle().fill(tier.color).frame(width: 7, height: 7)
                Text(label)
                    .font(.plex(.caption))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
        }
    }
}

extension QualityMark {
    init(_ candidate: Candidate, style: Style = .text) {
        self.init(label: candidate.qualityText, tier: candidate.tier, style: style)
    }

    init(_ quality: Quality?, label: String? = nil, style: Style = .text) {
        let tier = QualityTier(quality)
        self.init(label: label ?? quality?.codec.rawValue.uppercased() ?? "Unknown", tier: tier, style: style)
    }
}

#Preview {
    VStack(alignment: .leading, spacing: Spacing.s) {
        QualityMark(label: "FLAC 24/96", tier: .hiRes)
        QualityMark(label: "FLAC", tier: .lossless)
        QualityMark(label: "MP3 320", tier: .lossy)
        QualityMark(label: "FLAC 24/96", tier: .hiRes, style: .dot)
        QualityMark(label: "Unknown", tier: .unknown, style: .dot)
    }
    .padding(Spacing.page)
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .nightSky()
}
