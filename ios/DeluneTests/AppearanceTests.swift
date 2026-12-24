import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif
import Testing
#if canImport(UIKit)
    import UIKit
#endif

@testable import Delune

@Suite struct AppearanceTests {
    @Test func themesMapToColourSchemes() {
        #expect(ThemeChoice.system.colorScheme == nil, "System follows the phone")
        #expect(ThemeChoice.blueHour.colorScheme == .light)
        #expect(ThemeChoice.night.colorScheme == .dark)
        #expect(ThemeChoice.midnight.colorScheme == .dark)
        #expect(ThemeChoice.forest.colorScheme == .dark)

        #if canImport(UIKit)
        #expect(ThemeChoice.system.interfaceStyle == .unspecified)
        #expect(ThemeChoice.blueHour.interfaceStyle == .light)
        #expect(ThemeChoice.forest.interfaceStyle == .dark)
        #endif

        #expect(ThemeChoice.system.sky == .night)
        #expect(ThemeChoice.midnight.sky == .midnight)
        #expect(ThemeChoice.forest.sky == .forest)
    }

    @Test func decodesWhatTheServerSends() throws {
        let decoder = APIClient.decoder
        let saved = try decoder.decode(AppearanceChoice.self, from: Data(#"{"theme":"blue-hour","accent":"ember"}"#.utf8))
        #expect(saved == AppearanceChoice(theme: .blueHour, accent: .ember))
        // A theme from a newer server, or none at all, falls back to following the phone.
        let unknown = try decoder.decode(AppearanceChoice.self, from: Data(#"{"theme":"sepia"}"#.utf8))
        #expect(unknown == .standard)
        #expect(AppearanceChoice.standard.theme == .system)

        let me = try decoder.decode(Me.self, from: Data("""
            {"username":"aidan","admin":false,"permissions":{"search":true,"download":true,"skip_approval":false,
             "manage":false,"request":true},"can_import":true,"mode":"navidrome",
             "appearance":{"theme":"midnight","accent":"tide"}}
            """.utf8))
        #expect(me.appearance == AppearanceChoice(theme: .midnight, accent: .tide))
    }

    @MainActor @Test func theLookIsRememberedForTheNextLaunch() throws {
        let suite = "delune.tests.appearance.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }

        let first = Look(defaults: defaults)
        #expect(first.choice == .standard)
        first.apply(AppearanceChoice(theme: .blueHour, accent: .fern))
        #expect(first.colorScheme == .light)

        let relaunched = Look(defaults: defaults)
        #expect(relaunched.choice == AppearanceChoice(theme: .blueHour, accent: .fern))

        let demo = Look(defaults: nil, fallback: AppearanceChoice(theme: .night, accent: .moon))
        demo.apply(AppearanceChoice(theme: .forest, accent: .moon))
        #expect(demo.sky == .forest)
    }

    #if canImport(UIKit)
    @Test func coloursFollowTheColourSchemeTheyreDrawnIn() {
        let palette = Palette(sky: .night, accent: .moon)
        let light = UITraitCollection(userInterfaceStyle: .light)
        let dark = UITraitCollection(userInterfaceStyle: .dark)
        #expect(hex(palette.ground.uiColor.resolvedColor(with: light)) == 0xE9EBF4)
        #expect(hex(palette.ground.uiColor.resolvedColor(with: dark)) == 0x0F1226)
        #expect(hex(palette.ink.uiColor.resolvedColor(with: light)) == 0x1A1D38)
        #expect(hex(palette.ink.uiColor.resolvedColor(with: dark)) == 0xEDEBE1)
    }
    #endif

    @Test func darkSkiesAndAccents() {
        #expect(Palette(sky: .midnight, accent: .moon).ground.dark == 0x000000)
        #expect(Palette(sky: .midnight, accent: .moon).ground.light == 0xE9EBF4, "blue hour is the same light sky")
        #expect(Palette(sky: .forest, accent: .moon).brand.dark == 0x8FD9A8, "forest brings its own green")
        #expect(Palette(sky: .forest, accent: .tide).brand == AccentChoice.tide.tone, "unless another accent is picked")
        #expect(Palette(sky: .night, accent: .dusk).brand == AccentChoice.dusk.tone)
    }

    /// Text stays readable (WCAG AA, 4.5:1) on the ground in every theme and accent.
    @Test func textIsReadableEverywhere() {
        for sky in [Sky.night, .midnight, .forest] {
            for accent in AccentChoice.allCases {
                let p = Palette(sky: sky, accent: accent)
                for (name, tone) in [("ink", p.ink), ("inkSecondary", p.inkSecondary), ("brand", p.brand), ("danger", p.danger)] {
                    #expect(contrast(tone.light, p.ground.light) >= 4.5, "\(name) in blue hour, \(accent)")
                    #expect(contrast(tone.dark, p.ground.dark) >= 4.5, "\(name) at \(sky), \(accent)")
                }
                // Round 7: every ink and state colour is solid and reads on every surface it sits on, wash included.
                let inks = [
                    ("ink", p.ink), ("inkSecondary", p.inkSecondary), ("inkTertiary", p.inkTertiary), ("danger", p.danger),
                    ("warning", p.warning), ("qualityHiRes", p.qualityHiRes), ("qualityLossless", p.qualityLossless),
                    ("qualityLossy", p.qualityLossy), ("qualityUnknown", p.qualityUnknown),
                ]
                for (name, tone) in inks {
                    #expect(tone.lightOpacity == 1 && tone.darkOpacity == 1, "\(name) is solid")
                    for (ground, under) in [("ground", p.ground), ("surface", p.surface), ("surfaceHigh", p.surfaceHigh), ("wash", p.wash)] {
                        #expect(contrast(tone.light, under.light) >= 4.5, "\(name) on \(ground) in blue hour")
                        #expect(contrast(tone.dark, under.dark) >= 4.5, "\(name) on \(ground) at \(sky)")
                    }
                }
                // A field's edge is 3:1 on everything a field sits on (WCAG 1.4.11).
                #expect(p.fieldBorder.lightOpacity == 1 && p.fieldBorder.darkOpacity == 1, "fieldBorder is solid")
                for (ground, under) in [("ground", p.ground), ("surface", p.surface), ("surfaceHigh", p.surfaceHigh), ("wash", p.wash), ("washMuted", p.washMuted)] {
                    #expect(contrast(p.fieldBorder.light, under.light) >= 3, "fieldBorder on \(ground) in blue hour")
                    #expect(contrast(p.fieldBorder.dark, under.dark) >= 3, "fieldBorder on \(ground) at \(sky)")
                }
                #expect(contrast(p.onBrand.light, p.brand.light) >= 4.5, "text on \(accent) in blue hour")
                #expect(contrast(p.onBrand.dark, p.brand.dark) >= 4.5, "text on \(accent) at \(sky)")
            }
        }
    }

    /// Swipe actions draw white labels: the quiet one's ground keeps them readable, light and dark.
    @Test func quietSwipeActionsAreReadable() {
        #expect(contrast(0xFFFFFF, Tone.swipeNeutral.light) >= 4.5)
        #expect(contrast(0xFFFFFF, Tone.swipeNeutral.dark) >= 4.5)
    }

    #if canImport(UIKit)
    private func hex(_ color: UIColor) -> UInt32 {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        color.getRed(&r, green: &g, blue: &b, alpha: &a)
        return UInt32((r * 255).rounded()) << 16 | UInt32((g * 255).rounded()) << 8 | UInt32((b * 255).rounded())
    }
    #endif

    private func contrast(_ a: UInt32, _ b: UInt32) -> Double {
        func luminance(_ hex: UInt32) -> Double {
            func channel(_ shift: UInt32) -> Double {
                let c = Double((hex >> shift) & 0xFF) / 255
                return c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        let (x, y) = (luminance(a), luminance(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }
}
