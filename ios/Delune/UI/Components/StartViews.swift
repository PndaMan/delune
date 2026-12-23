import SwiftUI

// What a row or button shows while something tapped is on its way (`Starts`), and once the
// server has said no. Small enough to sit next to a title or in place of a button's icon.

/// On its way: a small moon waxing and waning, like `LoadingState` but row-sized.
struct StartingMark: View {
    var size: CGFloat = 16
    @State private var full = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        MoonView(illumination: full ? 0.9 : 0.2, size: size)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.9).repeatForever(autoreverses: true), value: full)
            .onAppear { full = true }
            .accessibilityElement()
            .accessibilityLabel("Starting")
    }
}

/// Didn't start: the reason in one line, in plain words (`PlainReason`), and Try again when trying
/// again could help (App Store and Mail only offer it for network trouble). A refusal shows the
/// reason alone.
struct ReasonLine: View {
    let reason: String
    var retry: (() -> Void)? = nil

    init(reason: String, retry: (() -> Void)? = nil) {
        self.reason = PlainReason.line(reason) ?? reason
        self.retry = retry
    }

    /// Try again only when `error` is transient.
    init(error: any Error, retry: (() -> Void)? = nil) {
        let error = APIError.from(error)
        self.reason = PlainReason.line(error.localizedDescription) ?? error.localizedDescription
        self.retry = error.isTransient ? retry : nil
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            Image(systemName: "exclamationmark.circle.fill")
                .font(.glyph(.caption, weight: .semibold))
            Text(reason)
                .lineLimit(1)
                .truncationMode(.tail)
            if let retry {
                Spacer(minLength: Spacing.xs)
                Button("Try again", action: retry)
                    .buttonStyle(.plain)
                    .fontWeight(.semibold)
                    .foregroundStyle(.brand)
            }
        }
        .font(.plex(.footnote))
        .foregroundStyle(.danger)
        .transition(.opacity.combined(with: .move(edge: .top)))
    }
}

/// Where a start is for `id`: the moon while it's on its way, the reason if it didn't go, nothing
/// otherwise. Reads `Starts.shared`, so any screen can show any model's starts.
struct StartStatus: View {
    let id: String
    var retry: (() -> Void)? = nil

    var body: some View {
        let starts = Starts.shared
        Group {
            if starts.isStarting(id) {
                StartingMark()
            } else if let reason = starts.reason(id) {
                // A refusal would only say the same again: the reason alone.
                ReasonLine(reason: reason, retry: starts.isTransient(id) ? retry : nil)
            }
        }
        .animation(.smooth, value: starts.isStarting(id))
    }
}

#Preview {
    VStack(alignment: .leading, spacing: Spacing.l) {
        StartingMark()
        ReasonLine(reason: "Can't reach your server.")
        ReasonLine(reason: "Soulseek isn't connected.") {}
    }
    .padding()
}
