import SwiftUI

// The app's three screen states: nothing to show, waiting, and failed. Empty and failed are built
// from `StateLayout` so they look the same: a moon, one short title, and at most one glass button.
// Waiting is skeletons in the screen's own layout (Skeleton.swift). Keep titles a few words.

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

/// Waiting on the server: placeholders in the shape of what's coming, never a spinner or a lone
/// moon (round 9). Rows by default; `.tiles` for a grid of covers, `.header` for Album, Release and
/// Review. Inside a `List` row, pass `inList: true` (the row has the page margin already).
struct LoadingState: View {
    enum Kind { case rows, tiles, header }

    var shape: Kind = .rows
    var count = 6
    var inList = false

    init(_ shape: Kind = .rows, count: Int = 6, inList: Bool = false) {
        self.shape = shape
        self.count = count
        self.inList = inList
    }

    var body: some View {
        Group {
            switch shape {
            case .rows: SkeletonRows(count: count, inset: !inList)
            case .tiles: SkeletonTiles(count: count)
            case .header: SkeletonHeader()
            }
        }
        .frame(maxWidth: .infinity, alignment: .top)
        .padding(.vertical, Spacing.xs)
    }
}

/// Something failed: a new moon, one short line saying what, and Try again. With `retrying:`, the
/// button turns into a spinner until the retry is done (`ContentUnavailableView`'s pattern), so a
/// tap while the server is still down shows it was heard.
///
///     ErrorState(error, retrying: { await model.refresh() })
struct ErrorState: View {
    var message: String
    var retry: (@MainActor () async -> Void)?
    /// Where in the code this is, and the error's code, for problem reports.
    private var file: StaticString
    private var line: UInt
    private var code: String?
    @State private var retrying = false

    /// Pass a line that's already human (`APIError.message(error)`). An empty one reads as a
    /// general failure.
    init(_ message: String, file: StaticString = #fileID, line: UInt = #line, retry: (() -> Void)? = nil) {
        self.init(message: message, file: file, line: line, retrying: Self.async(retry))
    }

    init(
        message: String, code: String? = nil, file: StaticString = #fileID, line: UInt = #line,
        retrying: (@MainActor () async -> Void)?
    ) {
        self.file = file
        self.line = line
        self.code = code
        let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
        self.message = Self.title(trimmed.isEmpty || trimmed == "Stopped." ? "Something went wrong." : trimmed)
        self.retry = retrying
    }

    init(_ error: any Error, file: StaticString = #fileID, line: UInt = #line, retry: (() -> Void)? = nil) {
        self.init(error: error, file: file, line: line, retrying: Self.async(retry))
    }

    init(
        error: any Error, file: StaticString = #fileID, line: UInt = #line, retrying: (@MainActor () async -> Void)?
    ) {
        let code = APIError.from(error).reportCode
        // A whole screen that's off limits says so in two words; asking again won't change it.
        if case .server(403, _, _) = APIError.from(error) {
            self.init(message: "No access", code: code, file: file, line: line, retrying: nil)
        } else {
            self.init(message: APIError.message(error), code: code, file: file, line: line, retrying: retrying)
        }
    }

    private static func async(_ retry: (() -> Void)?) -> (@MainActor () async -> Void)? {
        guard let retry else { return nil }
        return { retry() }
    }

    /// A one-sentence line as a title: no full stop ("Can't reach your server"), like every other
    /// title (web: `asTitle`). Lines of more than one sentence stay as they are.
    static func title(_ line: String) -> String {
        guard line.hasSuffix("."), line.dropLast().firstIndex(of: ".") == nil else { return line }
        return String(line.dropLast())
    }

    var body: some View {
        StateLayout(title: message, illumination: 0, glow: false) {
            if APIError.isOutdatedLine(message) {
                // Asking again gets the same answer; the server's version is what to look at.
                ServerVersionLink().buttonStyle(.glass)
            } else if let retry {
                Button {
                    guard !retrying else { return }
                    retrying = true
                    Task {
                        await retry()
                        retrying = false
                    }
                } label: {
                    if retrying {
                        InlineSpinner(tint: .inkSecondary).frame(minWidth: 96)
                    } else {
                        Label("Try again", systemImage: "arrow.clockwise")
                    }
                }
                .buttonStyle(.glass)
                .accessibilityLabel(retrying ? "Trying again" : "Try again")
            }
        }
        .onAppear { ReportLog.shared.showed(error: code, file: file, line: line) }
    }
}

/// "Needs a newer delune server": opens About › Server (Profile › Settings › About), which shows
/// the server's version.
struct ServerVersionLink: View {
    var body: some View {
        Button("Server version") { Router.shared.go(.settingsSection(.server)) }
    }
}

/// A section with nothing in it: one quiet line where its rows would be ("No tracklist"). The
/// whole-screen version is `EmptyState`.
struct EmptyLine: View {
    var text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(.plex(.body))
            .foregroundStyle(.inkSecondary)
            .padding(.vertical, Spacing.m)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

#Preview("States") {
    ScrollView {
        EmptyState("Nothing downloading")
        EmptyState("All reviewed", illumination: 1, actionTitle: "Find an album") {}
        LoadingState()
        EmptyLine("No tracklist").padding(.horizontal, Spacing.page)
        ErrorState("Can't reach your server.") {}
        ErrorState(APIError.server(status: 502, code: "http", message: "")) {}
    }
    .nightSky()
}
