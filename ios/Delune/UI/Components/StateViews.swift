import SwiftUI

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
        VStack(spacing: Spacing.xl) {
            MoonView(illumination: illumination, size: 72, glow: true)
            Text(title)
                .plexStyle(.title)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
            if let actionTitle, let action {
                Button(actionTitle, action: action)
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
                    .controlSize(.large)
            }
        }
        .padding(.horizontal, Spacing.xxl)
        .padding(.vertical, 56)
        .frame(maxWidth: .infinity)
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
            .padding(.vertical, 56)
            .accessibilityElement()
            .accessibilityLabel("Loading")
    }
}

/// Something failed: a new moon, the server's own words, and a way to try again.
struct ErrorState: View {
    var message: String
    var retry: (() -> Void)?

    init(_ message: String, retry: (() -> Void)? = nil) {
        self.message = message
        self.retry = retry
    }

    init(_ error: any Error, retry: (() -> Void)? = nil) {
        self.init(APIError.from(error).localizedDescription, retry: retry)
    }

    var body: some View {
        VStack(spacing: Spacing.l) {
            MoonView(illumination: 0, size: 72)
            Text(message)
                .font(.plex(.body))
                .foregroundStyle(.inkSecondary)
                .multilineTextAlignment(.center)
            if let retry {
                Button("Try again", action: retry)
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
            }
        }
        .padding(.horizontal, Spacing.xxl)
        .padding(.vertical, 56)
        .frame(maxWidth: .infinity)
    }
}

#Preview("States") {
    ScrollView {
        EmptyState("Nothing downloading")
        EmptyState("All reviewed", illumination: 1, actionTitle: "Find an album") {}
        LoadingState()
        ErrorState("Can't reach your server right now.") {}
    }
    .nightSky()
}
