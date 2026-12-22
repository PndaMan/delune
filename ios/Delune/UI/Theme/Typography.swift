import SwiftUI
import UIKit

/// IBM Plex Sans, bundled (Resources/Fonts, OFL) and registered through `UIAppFonts`. Every size
/// scales with Dynamic Type relative to a system text style. Plex's figures are tabular already;
/// `.monospacedDigit()` keeps numbers steady if a fallback font ever stands in.
enum PlexWeight: Sendable {
    case regular, medium, semibold, bold, italic

    /// PostScript names in the bundled TTFs (Plex 1.3 shortens Medium and SemiBold).
    var postScriptName: String {
        switch self {
        case .regular: "IBMPlexSans"
        case .medium: "IBMPlexSans-Medm"
        case .semibold: "IBMPlexSans-SmBld"
        case .bold: "IBMPlexSans-Bold"
        case .italic: "IBMPlexSans-Italic"
        }
    }
}

/// The type scale. Strong hierarchy: one big title per page, then headlines, then body.
/// The web mirrors it as `type-*` utilities (web/src/index.css); docs/ui-rounds/round-6/type-scale.md
/// lists both. Use a role, with a `weight:` when a row needs one, never a raw size: web/test/type-scale.test.ts
/// rejects new `.plex(size:)` and `.system(size:)` calls.
enum TypeRole: Sendable, CaseIterable {
    /// Big figures (a library's album count): 52 pt bold.
    case hero
    /// Page titles: 34 pt bold.
    case display
    /// Hero headings ("Find something to listen to"), empty-state titles.
    case title
    /// Section headers ("On the way").
    case section
    /// Sheet titles, prominent row titles.
    case headline
    /// Row titles.
    case rowTitle
    /// Body text, 15 pt like the web.
    case body
    /// `.body` at medium weight, for buttons. Same as `.plex(.body, weight: .medium)`.
    case bodyMedium
    /// Row details: artist, status sentence.
    case detail
    /// Times, counts, captions.
    case footnote
    /// Quality marks, tiny labels.
    case caption

    var size: CGFloat {
        switch self {
        case .hero: 52
        case .display: 34
        case .title: 28
        case .section: 22
        case .headline: 18
        case .rowTitle: 16
        case .body: 15
        case .bodyMedium: 15
        case .detail: 14
        case .footnote: 13
        case .caption: 12
        }
    }

    var weight: PlexWeight {
        switch self {
        case .hero, .display: .bold
        case .title, .section, .headline: .semibold
        case .rowTitle, .bodyMedium, .caption: .medium
        case .body, .detail, .footnote: .regular
        }
    }

    var textStyle: Font.TextStyle {
        switch self {
        case .hero, .display: .largeTitle
        case .title: .title
        case .section: .title2
        case .headline: .headline
        case .rowTitle, .body, .bodyMedium: .body
        case .detail: .subheadline
        case .footnote: .footnote
        case .caption: .caption
        }
    }

    /// Tighter tracking for big type, like the web's `.type-display` and `.type-title`.
    var tracking: CGFloat {
        switch self {
        case .hero: -1.4
        case .display: -0.9
        case .title: -0.5
        case .section, .headline: -0.2
        default: 0
        }
    }
}

extension Font {
    /// A role from the type scale.
    static func plex(_ role: TypeRole) -> Font {
        .custom(role.weight.postScriptName, size: role.size, relativeTo: role.textStyle)
    }

    /// A role at another weight: size and Dynamic Type scaling stay the role's.
    static func plex(_ role: TypeRole, weight: PlexWeight) -> Font {
        .custom(weight.postScriptName, size: role.size, relativeTo: role.textStyle)
    }

    /// Any size, still scaling with Dynamic Type. Only for type drawn to fit a fixed shape (initials in an
    /// avatar sized by its frame); mark the call `// type-scale: fixed`. Everything else uses a role.
    static func plex(size: CGFloat, weight: PlexWeight = .regular, relativeTo style: Font.TextStyle = .body) -> Font {
        .custom(weight.postScriptName, size: size, relativeTo: style)
    }

    /// SF Symbols at a role's text style, so icons scale with Dynamic Type next to their text.
    static func glyph(_ role: TypeRole, weight: Font.Weight = .regular) -> Font {
        .system(role.textStyle, weight: weight)
    }

    /// Codes and keys (pairing codes, recovery keys) in the system monospaced face, scaling with Dynamic Type.
    static func mono(_ role: TypeRole, weight: Font.Weight = .regular) -> Font {
        .system(role.textStyle, design: .monospaced, weight: weight)
    }
}

extension View {
    /// Font plus the role's tracking.
    func plexStyle(_ role: TypeRole) -> some View {
        font(.plex(role)).tracking(role.tracking)
    }
}

enum Typography {
    /// UIKit chrome that SwiftUI can't style directly: navigation titles use Plex too.
    @MainActor
    static func applyToUIKit() {
        let metrics = UIFontMetrics(forTextStyle: .headline)
        if let title = UIFont(name: PlexWeight.semibold.postScriptName, size: 17) {
            UINavigationBar.appearance().titleTextAttributes = [.font: metrics.scaledFont(for: title)]
        }
        if let large = UIFont(name: PlexWeight.bold.postScriptName, size: 34) {
            UINavigationBar.appearance().largeTitleTextAttributes = [
                .font: UIFontMetrics(forTextStyle: .largeTitle).scaledFont(for: large),
            ]
        }
        // Tab badges in the brand colour, not system red.
        // Only the item appearance: replacing the bar appearance would drop the Liquid Glass bar.
        let palette = Palette.current
        UITabBarItem.appearance().badgeColor = palette.brand.uiColor
        UITabBarItem.appearance().setBadgeTextAttributes([.foregroundColor: palette.onBrand.uiColor], for: .normal)
    }
}

#Preview("Type scale") {
    ScrollView {
        VStack(alignment: .leading, spacing: Spacing.s) {
            ForEach(TypeRole.allCases, id: \.self) { role in
                Text("Paranoid Android 6:23").plexStyle(role).foregroundStyle(.ink)
            }
        }
        .padding(Spacing.page)
    }
    .nightSky()
}
