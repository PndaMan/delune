import SwiftUI
import UIKit

/// The app's night palette and Plex type for widgets, which can't reach the app's `Palette` or
/// `Look`. Values match `Palette` (Night and Blue hour); the accent comes from the snapshot.
enum WidgetStyle {
    static func tone(_ light: UInt32, _ dark: UInt32, opacity: Double = 1) -> Color {
        Color(uiColor: UIColor { traits in
            let hex = traits.userInterfaceStyle == .light ? light : dark
            return UIColor(
                red: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255, alpha: opacity)
        })
    }

    static let ground = tone(0xE9EBF4, 0x0F1226)
    static let skyGlow = tone(0xDDE2F3, 0x1C2048)
    static let washMuted = tone(0xE3E6F1, 0x1D2140)
    static let ink = tone(0x1A1D38, 0xEDEBE1)
    static let inkSecondary = tone(0x5C6184, 0x959AC0)
    static let hairline = tone(0x1A1D38, 0xDEE2FF, opacity: 0.1)
    static let lossless = tone(0x15705A, 0x8FDCC6)
    static let onBrand = tone(0xF7F8FB, 0x0F1226)

    /// The account's accent, or Moon's lilac.
    static func brand(_ accent: WidgetTone?) -> Color {
        tone(accent?.light ?? 0x5646D0, accent?.dark ?? 0xAB9DFF)
    }

    enum Weight {
        case regular, medium, semibold, bold

        /// The bundled TTFs' PostScript names (as in the app's `PlexWeight`).
        var postScriptName: String {
            switch self {
            case .regular: "IBMPlexSans"
            case .medium: "IBMPlexSans-Medm"
            case .semibold: "IBMPlexSans-SmBld"
            case .bold: "IBMPlexSans-Bold"
            }
        }
    }

    static func plex(_ size: CGFloat, _ weight: Weight = .regular) -> Font {
        .custom(weight.postScriptName, fixedSize: size)
    }
}

/// The night sky behind a widget: the ground with its glow at the top.
struct WidgetSky: View {
    var body: some View {
        ZStack {
            WidgetStyle.ground
            RadialGradient(colors: [WidgetStyle.skyGlow, .clear], center: .top, startRadius: 0, endRadius: 220)
        }
    }
}

/// A cover from the snapshot's images, or a quiet tile with a disc.
struct WidgetCover: View {
    var data: Data?
    var cornerRadius: CGFloat = 10

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        Color.clear
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let data, let image = UIImage(data: data) {
                    Image(uiImage: image)
                        .resizable()
                        .widgetAccentedRenderingMode(.accentedDesaturated)
                        .scaledToFill()
                } else {
                    ZStack {
                        WidgetStyle.washMuted
                        Image(systemName: "opticaldisc")
                            .font(.system(size: 18, weight: .light))
                            .foregroundStyle(WidgetStyle.inkSecondary.opacity(0.6))
                    }
                }
            }
            .clipShape(shape)
            .overlay(shape.strokeBorder(WidgetStyle.hairline, lineWidth: 1))
    }
}

/// A thin ring that fills with a download, like the app's cover ring.
struct WidgetRing: View {
    var progress: Double
    var color: Color
    var lineWidth: CGFloat = 3.5

    var body: some View {
        ZStack {
            Circle().stroke(color.opacity(0.22), lineWidth: lineWidth)
            Circle()
                .trim(from: 0, to: max(0.03, min(1, progress)))
                .stroke(color, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
    }
}
