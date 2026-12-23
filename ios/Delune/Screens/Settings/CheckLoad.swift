import SwiftUI

/// What a library check's screen shows. Every state but `loading` is an answer, and `loading`
/// only lasts until the first request does: a check that's running says how far it has got, and
/// one that failed says why with Try again.
enum CheckPhase: Equatable {
    case loading
    case failed(String)
    /// The first check is running: nothing to show yet but how far it has got.
    case checking(CheckProgress?)
    /// Results, with why the newest check failed when it did (these are from the one before).
    case ready(failed: String?)

    static func of<Value: BackgroundCheck>(_ value: Value?, error: String?) -> CheckPhase {
        guard let value else { return error.map(CheckPhase.failed) ?? .loading }
        if value.checkedAt == nil {
            if let why = value.error, value.checking != true { return .failed(why) }
            if value.checking == true { return .checking(value.progress) }
        }
        return .ready(failed: value.error ?? error)
    }
}

extension CheckPhase {
    /// A check that can't run until the music folder is set or readable: Try again would only fail
    /// again, so the screen says why and opens Connections instead.
    static func needsFolder(_ why: String) -> Bool {
        why == "No library folder is configured." || why == "Can't read the music folder."
    }
}

/// `SettingsLoad` for a check the server runs in the background. While a first check runs,
/// `partial` lists what it has found so far under the moon (Photos' Duplicates fills in as it
/// scans).
struct CheckLoad<Value: BackgroundCheck, Content: View, Partial: View>: View {
    var value: Value?
    var error: String?
    /// Asks the server to check again.
    var retry: () -> Void
    @ViewBuilder var partial: (Value) -> Partial
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        phase.reloadOnReconnect(failed: value == nil && error != nil, retry)
    }

    @ViewBuilder private var phase: some View {
        switch CheckPhase.of(value, error: error) {
        case .loading:
            LoadingState(inList: true).titleRow()
        case .failed(let why) where CheckPhase.needsFolder(why):
            MusicFolderProblem(why: why).titleRow()
        case .failed(let why):
            ErrorState(why, retry: retry).titleRow()
        case .checking(let progress):
            CheckingState(progress: progress).titleRow()
            if let value { partial(value) }
        case .ready(let failed):
            if let failed {
                Label(failed, systemImage: "exclamationmark.circle")
                    .font(.plex(.footnote))
                    .foregroundStyle(.danger)
                    .titleRow()
            }
            if let value { content(value) }
        }
    }
}

extension CheckLoad where Partial == EmptyView {
    init(value: Value?, error: String?, retry: @escaping () -> Void, @ViewBuilder content: @escaping (Value) -> Content) {
        self.init(value: value, error: error, retry: retry, partial: { _ in EmptyView() }, content: content)
    }
}

/// No music folder, or one the server can't read: why, and the one place that fixes it.
struct MusicFolderProblem: View {
    var why: String

    var body: some View {
        VStack(spacing: Spacing.m) {
            Image(systemName: "folder.badge.questionmark")
                .font(.glyph(.display))
                .foregroundStyle(.inkSecondary)
            Text(why)
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
            NavigationLink(value: SettingsRoute.connections) {
                Text("Music folder").font(.plex(.bodyMedium))
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, Spacing.section)
    }
}

/// Check again, in the bar. A check's screens sit in Profile's sheet, where a pull down closes the
/// sheet (`GlassSheetModifier`), so this is the button pull to refresh would have been. Off while a
/// check runs; the answer, or why it failed, shows on the screen as every check's does.
struct CheckAgainButton: View {
    var checking: Bool
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "arrow.clockwise").symbolEffect(.rotate, isActive: checking)
        }
        .disabled(checking)
        .accessibilityLabel("Check again")
    }
}

/// A first check under way: the moon fills as it goes.
struct CheckingState: View {
    var progress: CheckProgress?

    var body: some View {
        VStack(spacing: Spacing.s) {
            if let progress, progress.total > 0 {
                MoonView(illumination: max(0.08, progress.fraction), size: 56, glow: true)
                    .animation(.smooth, value: progress.done)
                Text("\(progress.done.formatted()) of \(progress.total.formatted())")
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            } else {
                LoadingState(inList: true)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, Spacing.section)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Checking")
    }
}

extension View {
    /// While the server is checking, ask again now and then: `library` over the events stream
    /// says when it's done, and this covers a stream that dropped.
    func pollWhileChecking(_ checking: Bool, _ load: @escaping @MainActor () async -> Void) -> some View {
        task(id: checking) {
            guard checking else { return }
            var wait = 1.5
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(wait))
                if Task.isCancelled { return }
                await load()
                wait = min(wait * 1.5, 10)
            }
        }
    }
}
