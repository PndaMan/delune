import Foundation
#if canImport(SwiftUI)
    import SwiftUI
    import UIKit
#endif

// The web's themes (web/src/index.css): a blue-violet night with a warm white moon, its true-black
// Midnight and green Forest variants, and Blue hour, the light one. Each colour has a light and a
// dark value and is resolved where it's drawn, so `preferredColorScheme` and the phone's own setting
// both just work. Use these through ShapeStyle, e.g. `.foregroundStyle(.inkSecondary)`.

#if canImport(SwiftUI)
extension Color {
    /// `Color(hex: 0x0f1226)`.
    init(hex: UInt32, opacity: Double = 1) {
        self.init(
            .sRGB, red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255, opacity: opacity)
    }
}

extension UIColor {
    convenience init(hex: UInt32, alpha: CGFloat = 1) {
        self.init(
            red: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
    }
}
#endif

/// One colour in blue hour (light) and in the dark sky.
struct Tone: Sendable, Equatable {
    var light: UInt32
    var dark: UInt32
    var lightOpacity: Double = 1
    var darkOpacity: Double = 1

    init(light: UInt32, dark: UInt32, lightOpacity: Double = 1, darkOpacity: Double = 1) {
        (self.light, self.dark, self.lightOpacity, self.darkOpacity) = (light, dark, lightOpacity, darkOpacity)
    }

    #if canImport(SwiftUI)
    /// Picks light or dark from the traits it's drawn with.
    var uiColor: UIColor {
        let tone = self
        return UIColor { traits in
            traits.userInterfaceStyle == .light
                ? UIColor(hex: tone.light, alpha: tone.lightOpacity) : UIColor(hex: tone.dark, alpha: tone.darkOpacity)
        }
    }

    var color: Color { Color(uiColor: uiColor) }
    #endif
}

extension Tone {
    /// A quiet swipe action's ground (see `swipeNeutral`).
    static let swipeNeutral = Tone(light: 0x5C6184, dark: 0x4D5173)
}

/// Every colour for one theme and accent. `Palette.current` is the one in use.
struct Palette: Sendable, Equatable {
    var ground, skyGlow, surface, surfaceHigh, wash, washMuted: Tone
    var ink, inkSecondary, inkTertiary, ornament, hairline, fieldBorder: Tone
    var brand, onBrand, danger, warning, moonSurface, moonGlow: Tone
    var qualityHiRes, qualityLossless, qualityLossy, qualityUnknown: Tone

    /// The palette in use. Reading it inside a view's body redraws that view when the look changes.
    static var current: Palette { Palette(sky: Look.shared.sky, accent: Look.shared.accent) }

    init(sky: Sky, accent: AccentChoice) {
        // Blue hour (web :root), then the night sky (web .dark) and its variants.
        ground = Tone(light: 0xE9EBF4, dark: 0x0F1226)
        skyGlow = Tone(light: 0xDDE2F3, dark: 0x1C2048)
        surface = Tone(light: 0xF5F6FA, dark: 0x161A33)
        surfaceHigh = Tone(light: 0xF7F8FB, dark: 0x181C37)
        wash = Tone(light: 0xDFE2F0, dark: 0x212646)
        washMuted = Tone(light: 0xE3E6F1, dark: 0x1D2140)
        ink = Tone(light: 0x1A1D38, dark: 0xEDEBE1)
        // Solid inks, never an opacity: each is 4.5:1 or more on every ground, surface and wash
        // (docs/ui-rounds/round-7/colour-tokens.md).
        inkSecondary = Tone(light: 0x4B5073, dark: 0x959AC0)
        inkTertiary = Tone(light: 0x5C6184, dark: 0x8A8FB5)
        ornament = Tone(light: 0xABAEC5, dark: 0x4D5173)
        hairline = Tone(light: 0x1A1D38, dark: 0xDEE2FF, lightOpacity: 0.1, darkOpacity: 0.09)
        // Solid, 3:1 or more on every ground, surface and wash (WCAG 1.4.11), so a field's edge shows.
        fieldBorder = Tone(light: 0x767B98, dark: 0x6C7192)
        onBrand = Tone(light: 0xF7F8FB, dark: 0x0F1226)
        danger = Tone(light: 0xB3303F, dark: 0xFF8A8A)
        warning = Tone(light: 0x9A4700, dark: 0xFFA463)
        moonSurface = Tone(light: 0x2C3060, dark: 0xEFE9D6)
        moonGlow = Tone(light: 0x5646D0, dark: 0xEFE9D6, lightOpacity: 0.18, darkOpacity: 0.14)
        qualityHiRes = Tone(light: 0x825805, dark: 0xF2CF7E)
        qualityLossless = Tone(light: 0x15705A, dark: 0x8FDCC6)
        qualityLossy = Tone(light: 0x56608C, dark: 0x8C95C2)
        qualityUnknown = Tone(light: 0x5C6184, dark: 0x8A8FB5)
        brand = accent.tone

        switch sky {
        case .night:
            break
        case .midnight:
            ground.dark = 0x000000
            skyGlow.dark = 0x070814
            surface.dark = 0x0B0C16
            surfaceHigh.dark = 0x0E0F1B
            wash.dark = 0x16172A
            washMuted.dark = 0x121324
        case .forest:
            ground.dark = 0x0B1712
            skyGlow.dark = 0x12291E
            surface.dark = 0x11211A
            surfaceHigh.dark = 0x13251D
            wash.dark = 0x1A2F25
            washMuted.dark = 0x16291F
            ink.dark = 0xE8EDE1
            inkSecondary.dark = 0x95B2A0
            inkTertiary.dark = 0x83A08E
            qualityUnknown.dark = 0x83A08E
            ornament.dark = 0x496053
            hairline.dark = 0xD6FFE6
            fieldBorder.dark = 0x627C6D
            moonSurface.dark = 0xEEF0D8
            onBrand.dark = 0x0B1712
            // Forest's own green, unless another accent was picked.
            if accent == .moon { brand.dark = 0x8FD9A8 }
        }
    }
}

extension AccentChoice {
    /// Darker in blue hour so it reads on the light sky (web: [data-accent] and .dark[data-accent]).
    var tone: Tone {
        switch self {
        case .moon: Tone(light: 0x5646D0, dark: 0xAB9DFF)
        case .aurora: Tone(light: 0x0B7471, dark: 0x6FE0D6)
        case .dusk: Tone(light: 0xB13A70, dark: 0xFF9EC7)
        case .ember: Tone(light: 0x9C5209, dark: 0xFFBE73)
        case .tide: Tone(light: 0x2466C9, dark: 0x8CBCFF)
        case .fern: Tone(light: 0x2A7139, dark: 0x9EE29A)
        }
    }
}

#if canImport(SwiftUI)
extension ShapeStyle where Self == Color {
    // MARK: Ground and surfaces

    /// The page ground behind everything.
    static var ground: Color { Palette.current.ground.color }
    /// The soft glow at the top of the sky.
    static var skyGlow: Color { Palette.current.skyGlow.color }
    /// Rails, fields and sheets.
    static var surface: Color { Palette.current.surface.color }
    /// Menus and anything floating over a surface.
    static var surfaceHigh: Color { Palette.current.surfaceHigh.color }
    /// Pressed rows, selection, secondary buttons.
    static var wash: Color { Palette.current.wash.color }
    /// Placeholders and quiet fills.
    static var washMuted: Color { Palette.current.washMuted.color }

    // MARK: Text

    /// Primary text: warm white at night, deep indigo in blue hour.
    static var ink: Color { Palette.current.ink.color }
    /// Secondary text: artists, details, times.
    static var inkSecondary: Color { Palette.current.inkSecondary.color }
    /// Tertiary text and glyphs: track numbers, hints, placeholders. Solid, still 4.5:1.
    static var inkTertiary: Color { Palette.current.inkTertiary.color }
    /// Decoration only, never text or a control: the disc on a missing cover.
    static var ornament: Color { Palette.current.ornament.color }

    // MARK: Lines

    static var hairline: Color { Palette.current.hairline.color }
    static var fieldBorder: Color { Palette.current.fieldBorder.color }

    // MARK: Accent and state

    /// The accent: interactive things, badges, unread dots.
    static var brand: Color { Palette.current.brand.color }
    /// Text and glyphs on `brand`.
    static var onBrand: Color { Palette.current.onBrand.color }
    static var danger: Color { Palette.current.danger.color }
    /// Something to look at: a missing track, a partial copy, no FLAC yet. Never the hi-res gold.
    static var warning: Color { Palette.current.warning.color }

    /// The moon's lit surface and its glow.
    static var moonSurface: Color { Palette.current.moonSurface.color }
    static var moonGlow: Color { Palette.current.moonGlow.color }

    // MARK: Quality ("quality is colour")

    /// 24-bit or above 48 kHz lossless: gold.
    static var qualityHiRes: Color { Palette.current.qualityHiRes.color }
    /// CD lossless: sea green.
    static var qualityLossless: Color { Palette.current.qualityLossless.color }
    /// MP3, AAC, Opus: slate.
    static var qualityLossy: Color { Palette.current.qualityLossy.color }
    /// Not known yet: the tertiary ink, so it still reads (4.5:1).
    static var qualityUnknown: Color { Palette.current.qualityUnknown.color }

    // MARK: Other services' marks (white initials on them are 4.5:1)

    static var lastfm: Color { Color(hex: 0xD51007) }
    static var listenBrainz: Color { Color(hex: 0xBF5520) }
    static var bandcamp: Color { Color(hex: 0x147A94) }

    // MARK: Status (the avatar dot, job states)

    static var statusGood: Color { qualityLossless }
    static var statusWait: Color { warning }
    static var statusBad: Color { danger }
    /// A downloading or waiting job: neutral, not the accent (the accent is for the primary action).
    static var statusBusy: Color { inkSecondary }
    /// Behind a swipe action that isn't the row's main one (Pause, Try someone else): white labels on it
    /// are 4.5:1 or more, light and dark, where the wash under them was not.
    static var swipeNeutral: Color { Tone.swipeNeutral.color }

    /// Behind sheets and over bright artwork.
    static var scrim: Color { Color(hex: 0x05060F, opacity: 0.7) }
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
        VStack(alignment: .leading, spacing: Spacing.xs) {
            ForEach(swatches, id: \.0) { name, color in
                HStack(spacing: Spacing.s) {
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

#Preview("Palette, blue hour") {
    VStack(alignment: .leading, spacing: Spacing.xs) {
        Text("Paranoid Android").font(.plex(.body)).foregroundStyle(.ink)
        Text("Radiohead").font(.plex(.body)).foregroundStyle(.inkSecondary)
        Text("FLAC").font(.plex(.body)).foregroundStyle(.qualityLossless)
        Text("Get").font(.plex(.body)).foregroundStyle(.brand)
    }
    .padding(Spacing.page)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .nightSky()
    .preferredColorScheme(.light)
}
#endif
