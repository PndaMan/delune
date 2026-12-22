import SwiftUI

/// The moon's phase on a date, accurate to within a few hours (web: lib/moon-phase.ts).
struct MoonPhase: Sendable, Equatable {
    /// Lit fraction of the disc, 0 (new) to 1 (full).
    var illumination: Double
    var waxing: Bool
    var name: String

    private static let synodicDays = 29.530588853
    /// A known new moon: 2000-01-06 18:14 UTC.
    private static let epoch = Date(timeIntervalSince1970: 947_182_440)

    static func at(_ date: Date) -> MoonPhase {
        let days = date.timeIntervalSince(epoch) / 86_400
        let age = (days.truncatingRemainder(dividingBy: synodicDays) + synodicDays).truncatingRemainder(dividingBy: synodicDays)
        let angle = age / synodicDays * 2 * .pi
        let names = ["New moon", "Waxing crescent", "First quarter", "Waxing gibbous", "Full moon", "Waning gibbous",
                     "Last quarter", "Waning crescent"]
        return MoonPhase(
            illumination: (1 - cos(angle)) / 2,
            waxing: age < synodicDays / 2,
            name: names[Int((age / synodicDays * 8 + 0.5).rounded(.down)) % 8])
    }

    static var tonight: MoonPhase { at(Date()) }
}

/// The one bold thing: a moon with a soft surface, craters, and a faint dark side so even a new
/// moon has a shape. `illumination` animates, so it can wax as a search runs.
struct MoonView: View {
    var illumination: Double
    /// Waxing moons are lit on the right, waning on the left.
    var waxing = true
    var size: CGFloat = 40
    var glow = false

    /// Tonight's real moon. `minimum` keeps a thin crescent visible near new moon (the header uses 0.18).
    static func tonight(size: CGFloat, glow: Bool = false, minimum: Double = 0) -> MoonView {
        let phase = MoonPhase.tonight
        return MoonView(illumination: max(minimum, phase.illumination), waxing: phase.waxing, size: size, glow: glow)
    }

    private static let craters: [(x: CGFloat, y: CGFloat, r: CGFloat, opacity: Double)] = [
        (36, 34, 9, 0.09), (60, 26, 5, 0.07), (66, 52, 11, 0.08), (42, 64, 7, 0.08),
        (28, 52, 4, 0.06), (56, 74, 5, 0.06), (74, 36, 3, 0.05), (48, 44, 3, 0.05),
    ]

    var body: some View {
        let p = min(1, max(0, illumination))
        ZStack {
            if glow {
                Circle()
                    .fill(.moonGlow)
                    .frame(width: size * 1.15, height: size * 1.15)
                    .blur(radius: size * 0.16)
                    .opacity(0.35 + p * 0.65)
            }
            ZStack {
                // The dark side.
                Circle()
                    .fill(.moonSurface.opacity(0.06))
                    .overlay(Circle().stroke(.moonSurface.opacity(0.16), lineWidth: max(0.5, size * 0.008)))
                    .padding(size * 0.04)
                // The lit side, craters and all.
                ZStack {
                    Circle()
                        .fill(RadialGradient(
                            colors: [.moonSurface, .moonSurface.opacity(0.92), .moonSurface.opacity(0.72)],
                            center: UnitPoint(x: 0.38, y: 0.35), startRadius: 0, endRadius: size * 0.75))
                        .padding(size * 0.04)
                    Canvas { context, canvas in
                        let scale = canvas.width / 100
                        for crater in Self.craters {
                            let rect = CGRect(
                                x: (crater.x - crater.r) * scale, y: (crater.y - crater.r) * scale,
                                width: crater.r * 2 * scale, height: crater.r * 2 * scale)
                            context.fill(Path(ellipseIn: rect), with: .color(.black.opacity(crater.opacity)))
                        }
                    }
                }
                .mask(MoonLitShape(illumination: p))
            }
            .scaleEffect(x: waxing ? 1 : -1)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// The lit part of the disc. The terminator is half an ellipse whose horizontal radius shrinks to
/// zero at a quarter and grows back to the full radius at new and full moon. Animatable.
struct MoonLitShape: Shape {
    var illumination: Double

    var animatableData: Double {
        get { illumination }
        set { illumination = newValue }
    }

    func path(in rect: CGRect) -> Path {
        let scale = min(rect.width, rect.height) / 100
        let c = CGPoint(x: rect.midX, y: rect.midY)
        let r = 46 * scale
        var path = Path()
        let p = min(1, max(0, illumination))
        if p <= 0.005 { return path }
        if p >= 0.995 {
            path.addEllipse(in: CGRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2))
            return path
        }
        // The lit right half, top to bottom.
        path.move(to: CGPoint(x: c.x, y: c.y - r))
        path.addArc(center: c, radius: r, startAngle: .degrees(-90), endAngle: .degrees(90), clockwise: false)
        // Back up along the terminator: bulging right for a crescent, left for a gibbous moon.
        let rx = r * abs(1 - 2 * p)
        let steps = 48
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let angle = p < 0.5 ? (.pi / 2 - .pi * t) : (.pi / 2 + .pi * t)
            path.addLine(to: CGPoint(x: c.x + rx * cos(angle), y: c.y + r * sin(angle)))
        }
        path.closeSubpath()
        return path
    }
}

#Preview("Phases") {
    VStack(spacing: Spacing.xxl) {
        MoonView.tonight(size: 120, glow: true)
        HStack(spacing: Spacing.s) {
            ForEach([0.0, 0.15, 0.38, 0.5, 0.75, 1.0], id: \.self) { p in
                MoonView(illumination: p, size: 44)
            }
        }
        HStack(spacing: Spacing.s) {
            ForEach([0.15, 0.38, 0.75], id: \.self) { p in
                MoonView(illumination: p, waxing: false, size: 44)
            }
        }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .nightSky()
}

#Preview("Waxing with a search") {
    @Previewable @State var progress = 0.1
    VStack(spacing: Spacing.xl) {
        MoonView(illumination: progress, size: 160, glow: true)
            .animation(.smooth(duration: 0.7), value: progress)
        Button("Search") { progress = progress > 0.9 ? 0.1 : progress + 0.3 }
            .buttonStyle(.glassProminent)
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .nightSky()
}
