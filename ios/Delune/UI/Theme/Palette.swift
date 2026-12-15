import SwiftUI

// The web's "Night" theme (web/src/index.css), the app's only look: a blue-violet night with a
// warm white moon. Use these through ShapeStyle, e.g. `.foregroundStyle(.inkSecondary)`.

extension Color {
    /// `Color(hex: 0x0f1226)`.
    init(hex: UInt32, opacity: Double = 1) {
        self.init(
            .sRGB, red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255, opacity: opacity)
    }
}

extension ShapeStyle where Self == Color {
    // MARK: Ground and surfaces

    /// The page ground behind everything.
    static var ground: Color { Color(hex: 0x0F1226) }
    /// The soft glow at the top of the night sky.
    static var skyGlow: Color { Color(hex: 0x1C2048) }
    /// Rails, fields and sheets.
    static var surface: Color { Color(hex: 0x161A33) }
    /// Menus and anything floating over a surface.
    static var surfaceHigh: Color { Color(hex: 0x181C37) }
    /// Pressed rows, selection, secondary buttons.
    static var wash: Color { Color(hex: 0x212646) }
    /// Placeholders and quiet fills.
    static var washMuted: Color { Color(hex: 0x1D2140) }

    // MARK: Text

    /// Primary text: warm white.
    static var ink: Color { Color(hex: 0xEDEBE1) }
    /// Secondary text: artists, details, times.
    static var inkSecondary: Color { Color(hex: 0x959AC0) }
    /// Tertiary text and glyphs: hints, disabled.
    static var inkTertiary: Color { Color(hex: 0x959AC0, opacity: 0.6) }

    // MARK: Lines

    static var hairline: Color { Color(red: 222 / 255, green: 226 / 255, blue: 1, opacity: 0.09) }
    static var fieldBorder: Color { Color(red: 222 / 255, green: 226 / 255, blue: 1, opacity: 0.14) }

    // MARK: Accent and state

    /// The accent ("Moon"): interactive things, badges, unread dots. Same as AccentColor.
    static var brand: Color { Color(hex: 0xAB9DFF) }
    /// Text and glyphs on `brand`.
    static var onBrand: Color { Color(hex: 0x0F1226) }
    static var danger: Color { Color(hex: 0xFF8A8A) }

    /// The moon's lit surface and its glow.
    static var moonSurface: Color { Color(hex: 0xEFE9D6) }
    static var moonGlow: Color { Color(red: 239 / 255, green: 233 / 255, blue: 214 / 255, opacity: 0.14) }

    // MARK: Quality ("quality is colour")

    /// 24-bit or above 48 kHz lossless: gold.
    static var qualityHiRes: Color { Color(hex: 0xF2CF7E) }
    /// CD lossless: sea green.
    static var qualityLossless: Color { Color(hex: 0x8FDCC6) }
    /// MP3, AAC, Opus: slate.
    static var qualityLossy: Color { Color(hex: 0x8C95C2) }
    static var qualityUnknown: Color { Color(hex: 0x555B80) }

    // MARK: Status (the avatar dot, job states)

    static var statusGood: Color { qualityLossless }
    static var statusWait: Color { qualityHiRes }
    static var statusBad: Color { danger }
}

extension QualityTier {
    /// Gold hi-res, sea-green lossless, slate lossy.
    var color: Color {
        switch self {
        case .hiRes: .qualityHiRes
        case .lossless: .qualityLossless
        case .lossy: .qualityLossy
        case .unknown: .qualityUnknown
        }
    }
}

#Preview("Palette") {
    let swatches: [(String, Color)] = [
        ("ground", .ground), ("surface", .surface), ("surfaceHigh", .surfaceHigh), ("wash", .wash),
        ("washMuted", .washMuted), ("ink", .ink), ("inkSecondary", .inkSecondary), ("inkTertiary", .inkTertiary),
        ("brand", .brand), ("danger", .danger), ("moonSurface", .moonSurface), ("qualityHiRes", .qualityHiRes),
        ("qualityLossless", .qualityLossless), ("qualityLossy", .qualityLossy), ("qualityUnknown", .qualityUnknown),
    ]
    return ScrollView {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(swatches, id: \.0) { name, color in
                HStack(spacing: 14) {
                    RoundedRectangle(cornerRadius: Radius.sm).fill(color).frame(width: 44, height: 44)
                        .overlay(RoundedRectangle(cornerRadius: Radius.sm).stroke(.hairline))
                    Text(name).font(.plex(.body)).foregroundStyle(.ink)
                }
            }
        }
        .padding(Spacing.page)
    }
    .nightSky()
}
