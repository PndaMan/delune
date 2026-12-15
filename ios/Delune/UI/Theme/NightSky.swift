import SwiftUI

/// Every screen's background: the ground colour with a faint lighter glow at the top centre
/// (web `.night-sky`: radial-gradient(120% 70% at 50% -10%, sky-1, transparent 70%)).
/// The frame is the ellipse's full diameter, so the web's 70% stop is 0.35 of it; it must
/// fade out before the frame edge or a hard band shows where the frame ends.
struct NightSky: View {
    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size
            ZStack {
                Color.ground
                EllipticalGradient(
                    colors: [.skyGlow, .skyGlow.opacity(0)],
                    center: .center, startRadiusFraction: 0, endRadiusFraction: 0.35
                )
                .frame(width: size.width * 2.4, height: size.height * 1.4)
                .position(x: size.width / 2, y: -size.height * 0.1)
            }
        }
        .ignoresSafeArea()
    }
}

extension View {
    /// Puts the night sky behind this view and hides list and scroll backgrounds that would cover it.
    func nightSky() -> some View {
        scrollContentBackground(.hidden)
            .background { NightSky() }
    }
}

#Preview {
    Text("delune").plexStyle(.display).foregroundStyle(.ink).nightSky()
}
