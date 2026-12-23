import SwiftUI

/// Where Settings can push. Admin groups only show for people who manage delune.
enum SettingsRoute: Hashable, Sendable {
    case account, devices, notifications, appearance, server
    case health, people, person(String), memberDefaults, transfers, sharing, automation, library, connections, sources
    case soulseek
    case libraryHub, duplicates, mixedQuality, tags, storage, splitAlbums, splitAlbum(String), unplayed
    case concerts, upgrades
    /// The album diary, and one album in it (by Navidrome id).
    case diary, diaryAlbum(String)
    /// Saved playlists, one of them, and what it's missing.
    case playlists, playlist(String), playlistMissing(String)
    case naming, follows, bandcamp, linkedAccounts
    case services
}

/// A settings row: a glyph, a title, an optional value on the right. Flat, no card.
struct SettingsLabel: View {
    var title: String
    var systemImage: String
    var value: String? = nil
    var tint: Color = .inkSecondary

    var body: some View {
        HStack(spacing: Spacing.s) {
            Image(systemName: systemImage)
                .font(.glyph(.rowTitle))
                .foregroundStyle(tint)
                .frame(width: 26)
            Text(title)
                .font(.plex(.rowTitle))
                .foregroundStyle(.ink)
            Spacer(minLength: Spacing.xs)
            if let value {
                Text(value)
                    .font(.plex(.rowTitle, weight: .regular))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
        }
        .padding(.vertical, Spacing.s)
        .contentShape(Rectangle())
    }
}

/// A switch on a flat row. `detail` only for facts the switch can't say.
struct SettingsToggle: View {
    var title: String
    var detail: String? = nil
    @Binding var isOn: Bool
    var disabled = false

    var body: some View {
        Toggle(isOn: $isOn) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let detail {
                    Text(detail).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                }
            }
        }
        .tint(.brand)
        .disabled(disabled)
        .padding(.vertical, Spacing.xs)
        .sensoryFeedback(.selection, trigger: isOn)
    }
}

/// A label and a value, read-only.
struct SettingsValue: View {
    var title: String
    var value: String
    var valueColor: Color = .inkSecondary

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
            Spacer(minLength: Spacing.m)
            Text(value)
                .font(.plex(.rowTitle, weight: .regular))
                .foregroundStyle(valueColor)
                .multilineTextAlignment(.trailing)
                .lineLimit(2)
                .textSelection(.enabled)
        }
        .padding(.vertical, Spacing.s)
    }
}

/// A number setting with "no limit" for empty.
struct SettingsNumberField: View {
    var title: String
    @Binding var value: Int?
    var placeholder = "No limit"
    /// Off for numbers that aren't amounts, like a port.
    var grouping = true

    var body: some View {
        HStack {
            Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
            Spacer(minLength: Spacing.m)
            TextField(placeholder, value: $value, format: .number.grouping(grouping ? .automatic : .never))
                .keyboardType(.numberPad)
                .multilineTextAlignment(.trailing)
                .font(.plex(.body))
                .monospacedDigit()
                .foregroundStyle(.ink)
                .frame(maxWidth: 120)
        }
        .padding(.vertical, Spacing.s)
    }
}

/// A settings detail screen: flat list on the night sky with the group's title big at the top.
struct SettingsPage<Content: View>: View {
    var title: String
    @ViewBuilder var content: Content

    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        List {
            PageTitle(title).titleRow()
            content
            Color.clear.frame(height: Spacing.xxl).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .scrollDismissesKeyboard(.interactively)
        .offlineBanner()
        .detailPage(title)
    }
}

extension View {
    /// The quiet "Can't reach your server" capsule under the bar, as on every tab's root.
    func offlineBanner() -> some View { modifier(OfflineInset()) }

    /// Loads again by itself once the server is back (the app reconnected or came back to the
    /// front), for a screen that's showing a failure: Apple Music doesn't wait for a tap either.
    func reloadOnReconnect(failed: Bool, _ reload: @escaping () -> Void) -> some View {
        onTopic([]) { if failed { reload() } }
    }
}

private struct OfflineInset: ViewModifier {
    @Environment(AppModel.self) private var app

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .top, spacing: 0) {
                if app.connection.showsBanner {
                    OfflineBanner().transition(.move(edge: .top).combined(with: .opacity))
                }
            }
            .animation(.smooth, value: app.connection.showsBanner)
    }
}

/// Loading, failed, or the content, for a settings group that fetches something. A failure that
/// comes once the content is there (a refused save, a refresh that didn't go) shows above it.
struct SettingsLoad<Value, Content: View>: View {
    var value: Value?
    var error: String?
    /// The failure itself, when the screen keeps it: a refusal (no access, an older server, a
    /// conflict) says why without Try again, since asking again gets the same answer.
    var failure: APIError? = nil
    var retry: () -> Void
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        Group {
            if let value {
                if let line = error ?? failure?.localizedDescription {
                    SaveErrorRow(message: line).titleRow()
                }
                content(value)
            } else if let failure {
                ErrorState(failure, retry: Self.retrying(failure, retry)).titleRow()
            } else if let error {
                ErrorState(error, retry: retry).titleRow()
            } else {
                LoadingState(inList: true).titleRow()
            }
        }
        .reloadOnReconnect(failed: value == nil && (error != nil || failure != nil), retry)
    }

    /// Try again only for a failure that could go the next time (`APIError.isTransient`).
    static func retrying(_ failure: APIError, _ retry: @escaping () -> Void) -> (() -> Void)? {
        guard failure.isTransient else { return nil }
        return retry
    }
}

enum SettingsWeb {
    /// The same group on the web app, for what this app doesn't edit.
    static func url(_ section: String) -> URL? {
        guard !DemoMode.isOn, let server = Store.server else { return nil }
        return server.appending(path: "settings/\(section)")
    }
}

/// "On the web" row for settings this app shows but doesn't change.
struct WebSettingsLink: View {
    var title: String
    var section: String

    var body: some View {
        if let url = SettingsWeb.url(section) {
            Link(destination: url) {
                SettingsLabel(title: title, systemImage: "safari", tint: .brand)
            }
            .flatListRow()
        } else {
            SettingsLabel(title: title, systemImage: "safari")
                .flatListRow()
        }
    }
}

struct SettingsHeader: View {
    var title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .font(.plex(.footnote, weight: .semibold))
            .foregroundStyle(.inkSecondary)
            .textCase(nil)
            .padding(.top, Spacing.l)
            .accessibilityAddTraits(.isHeader)
            .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
    }
}
