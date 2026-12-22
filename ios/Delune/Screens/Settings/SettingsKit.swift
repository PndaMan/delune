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
    case libraryCheck, naming, follows, bandcamp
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
        .detailPage(title)
    }
}

/// Loading, failed, or the content, for a settings group that fetches something.
struct SettingsLoad<Value, Content: View>: View {
    var value: Value?
    var error: String?
    var retry: () -> Void
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        if let value {
            content(value)
        } else if let error {
            ErrorState(error, retry: retry).titleRow()
        } else {
            LoadingState(inList: true).titleRow()
        }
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
