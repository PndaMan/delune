import SwiftUI

// The app's three screen states: nothing to show, waiting, and failed. All of them are built
// from `StateLayout` so every empty, loading and error screen looks the same: a moon, one short
// title, and at most one glass button. Keep titles a few words and skip explanations.

/// The shared layout under `EmptyState`, `ErrorState` and the search's own empty states, in the
/// shape of `ContentUnavailableView`: art, a title, then actions.
struct StateLayout<Actions: View>: View {
    var title: String
    var illumination: Double
    var glow = true
    @ViewBuilder var actions: Actions

    var body: some View {
        VStack(spacing: Spacing.xl) {
            MoonView(illumination: illumination, size: 72, glow: glow)
            Text(title)
                .plexStyle(.title)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
            actions
                .font(.plex(.bodyMedium))
                .controlSize(.large)
        }
        .padding(.horizontal, Spacing.xxl)
        .padding(.vertical, Spacing.section)
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .contain)
    }
}

/// Nothing to show yet: a moon, a short title, maybe one button. Keep the title a few words.
///
///     EmptyState("Nothing downloading")
///     EmptyState("Nothing to review", actionTitle: "Find an album") { router.go(.tab(.search)) }
struct EmptyState: View {
    var title: String
    /// How lit the moon is: fuller for "all done", thinner for "nothing yet".
    var illumination: Double = 0.2
    var actionTitle: String?
    var action: (() -> Void)?

    init(_ title: String, illumination: Double = 0.2, actionTitle: String? = nil, action: (() -> Void)? = nil) {
        self.title = title
        self.illumination = illumination
        self.actionTitle = actionTitle
        self.action = action
    }

    var body: some View {
        StateLayout(title: title, illumination: illumination) {
            if let actionTitle, let action {
                Button(actionTitle, action: action)
                    .buttonStyle(.glass)
            }
        }
    }
}

/// Waiting on the server: the moon slowly waxes and wanes. No spinner, no words.
struct LoadingState: View {
    var size: CGFloat = 56
    @State private var full = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        MoonView(illumination: full ? 0.85 : 0.15, size: size, glow: true)
            .animation(reduceMotion ? nil : .easeInOut(duration: 1.4).repeatForever(autoreverses: true), value: full)
            .onAppear { full = true }
            .frame(maxWidth: .infinity)
            .padding(.vertical, Spacing.section)
            .accessibilityElement()
            .accessibilityLabel("Loading")
    }
}

/// Something failed: a new moon, one short line saying what, and Try again.
///
///     ErrorState(error) { Task { await model.refresh() } }
struct ErrorState: View {
    var message: String
    var retry: (() -> Void)?

    /// Pass a line that's already human (`APIError.message(error)`). An empty one reads as a
    /// general failure.
    init(_ message: String, retry: (() -> Void)? = nil) {
        let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
        self.message = trimmed.isEmpty || trimmed == "Stopped." ? "Something went wrong." : trimmed
        self.retry = retry
    }

    init(_ error: any Error, retry: (() -> Void)? = nil) {
        // A whole screen that's off limits says so in two words; asking again won't change it.
        if case .server(403, _, _) = APIError.from(error) {
            self.init("No access")
        } else {
            self.init(APIError.message(error), retry: retry)
        }
    }

    var body: some View {
        StateLayout(title: message, illumination: 0, glow: false) {
            if let retry {
                Button(action: retry) {
                    Label("Try again", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.glass)
            }
        }
    }
}

#Preview("States") {
    ScrollView {
        EmptyState("Nothing downloading")
        EmptyState("All reviewed", illumination: 1, actionTitle: "Find an album") {}
        LoadingState()
        ErrorState("Can't reach your server.") {}
        ErrorState(APIError.server(status: 502, code: "http", message: "")) {}
    }
    .nightSky()
}
