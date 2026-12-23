import SwiftUI

/// The People part: this node's name under the moon, looking someone up, favourites and the people
/// browsed lately, then what this node is doing as glyph rows.
struct PeopleRows: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @Environment(SoulseekModel.self) private var model
    @State private var lookup = ""

    var body: some View {
        if app.permissions?.search == false {
            Text("Browsing people's shares needs search access.")
                .font(.plex(.body))
                .foregroundStyle(.inkSecondary)
                .listRowSeparator(.hidden)
                .flatListRow()
        } else {
            connection
                .listRowSeparator(.hidden)
                .flatListRow()
            lookupRow
                .listRowSeparator(.hidden)
                .flatListRow()
            favourites
            recents
            statusRows
        }
    }

    // MARK: This node

    /// Online: the moon and our Soulseek name. Otherwise a dim moon and one word for the state, and
    /// the server's reason only when it stopped.
    private var connection: some View {
        let status = model.status
        let state = status?.state ?? .unknown
        let online = state == .online
        let waiting = state == .connecting || state == .reconnecting || state == .unknown
        return HStack(spacing: Spacing.s) {
            MoonView(illumination: online ? 1 : (waiting ? 0.4 : 0.08), size: 34, glow: online)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(online ? (status?.username ?? "Online") : Self.word(state))
                    .font(.plex(.rowTitle, weight: .semibold))
                    .foregroundStyle(online ? Color.ink : (state == .stopped ? Color.statusBad : Color.inkSecondary))
                    .lineLimit(1)
                if state == .stopped, let reason = status?.message {
                    Text(reason)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(2)
                }
            }
            Spacer(minLength: 0)
            // Down or never set up: the one place that fixes it, for whoever may change it.
            if app.canSettings, state == .stopped || state == .notConfigured {
                Button("Open Connections") { router.go(.settingsSection(.connections)) }
                    .rowButton(prominent: state == .notConfigured)
            }
        }
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
        .accessibilityElement(children: .contain)
        .animation(.smooth, value: state)
    }

    static func word(_ state: SoulseekState) -> String {
        switch state {
        case .online: "Online"
        case .connecting: "Connecting"
        case .reconnecting: "Reconnecting"
        case .stopped: "Stopped"
        case .notConfigured: "Not set up"
        case .unknown: "Checking"
        }
    }

    // MARK: What this node is doing

    /// Sharing, uploads, downloads and the port as glyph rows, last, like the web page.
    @ViewBuilder
    private var statusRows: some View {
        if let stats = model.stats {
            let offline = model.status?.state != .online
            Section {
                GlyphRow(systemImage: "folder", label: "Sharing",
                         value: stats.sharedFiles > 0 ? "\(stats.sharedFiles.formatted()) files" : "Nothing")
                GlyphRow(systemImage: "arrow.up", label: "Uploading",
                         value: offline ? "Idle" : Self.uploading(stats),
                         tint: stats.uploadsRunning > 0 && !offline ? .ink : .inkSecondary)
                GlyphRow(systemImage: "arrow.down", label: "Downloading",
                         value: offline || stats.downloadsRunning == 0 ? "Idle" : Format.plural(stats.downloadsRunning, "release"),
                         tint: stats.downloadsRunning > 0 && !offline ? .ink : .inkSecondary)
                if let port = model.status?.listenPort {
                    let reachable = model.status?.reachable == true
                    GlyphRow(systemImage: "network", label: "Port \(port)",
                             value: nil,
                             tint: .inkSecondary,
                             status: offline ? nil : (reachable ? .good : .bad))
                }
            } header: {
                Color.clear.frame(height: Spacing.section)
            }
            .listRowSeparator(.hidden)
        }
    }

    static func uploading(_ stats: SoulseekStats) -> String {
        switch (stats.uploadsRunning, stats.uploadsWaiting) {
        case (0, 0): "Idle"
        case (let now, 0): "\(now) now"
        case (0, let waiting): "\(waiting) waiting"
        case (let now, let waiting): "\(now) now, \(waiting) waiting"
        }
    }

    // MARK: Look someone up

    private var lookupRow: some View {
        HStack(spacing: Spacing.xs) {
            SoulseekField(placeholder: "Soulseek username", text: $lookup, systemImage: "person.crop.circle") { browse() }
            Button("Browse") { browse() }
                .font(.plex(.body, weight: .semibold))
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .controlSize(.large)
                .disabled(lookup.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
    }

    private func browse() {
        let name = lookup.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        lookup = ""
        model.open(.user(name))
    }

    // MARK: Favourites and recents

    @ViewBuilder
    private var favourites: some View {
        if !model.favourites.isEmpty {
            Section {
                ForEach(model.favourites) { person in
                    Button { model.open(.user(person.username)) } label: {
                        FlatRow(
                            person.username,
                            detail: person.savedAt == nil && person.files == 0
                                ? "Saving their shares…" : "\(person.files.formatted()) files"
                        ) {
                            PeerAvatar(username: person.username, size: AvatarSize.row)
                        } trailing: {
                            FavouriteStar(username: person.username, on: true, size: 36, bare: true) {
                                Task { await model.setFavourite(person.username, false) }
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    .swipeActions(edge: .trailing) {
                        Button(role: .destructive) {
                            Task { await model.setFavourite(person.username, false) }
                        } label: {
                            Label("Unstar", systemImage: "star.slash")
                        }
                    }
                    .contextMenu {
                        Button { model.open(.conversation(person.username)) } label: {
                            Label("Message", systemImage: "bubble.left")
                        }
                    }
                }
            } header: {
                SectionHeader("Favourites", inList: true).listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }

    @ViewBuilder
    private var recents: some View {
        let recent = model.recents.filter { !model.isFavourite($0) }
        if !recent.isEmpty {
            Section {
                ForEach(recent, id: \.self) { name in
                    Button { model.open(.user(name)) } label: {
                        FlatRow(name) {
                            PeerAvatar(username: name, size: AvatarSize.row)
                        }
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    .swipeActions(edge: .trailing) {
                        Button(role: .destructive) {
                            withAnimation { model.forget(name) }
                        } label: {
                            Label("Remove", systemImage: "minus.circle")
                        }
                    }
                }
            } header: {
                SectionHeader("Recently browsed", inList: true).listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }
}

/// A status line: a glyph, a short label, and its value or a check on the right.
private struct GlyphRow: View {
    enum Mark { case good, bad }

    var systemImage: String
    var label: String
    var value: String?
    var tint: Color = .inkSecondary
    var status: Mark?

    var body: some View {
        HStack(spacing: Spacing.s) {
            Image(systemName: systemImage)
                .font(.glyph(.rowTitle, weight: .medium))
                .foregroundStyle(tint)
                .frame(width: 24)
            AdaptiveRow(spacing: Spacing.xs) {
                Text(label)
                    .font(.plex(.rowTitle, weight: .regular))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Spacer(minLength: Spacing.xs)
                if let value {
                    Text(value)
                        .font(.plex(.rowTitle, weight: .regular))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                        .contentTransition(.numericText())
                }
            }
            switch status {
            case .good:
                Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.statusGood)
                    .accessibilityLabel("Reachable")
            case .bad:
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Color.statusWait)
                    .accessibilityLabel("Not reachable")
            case nil:
                EmptyView()
            }
        }
        .font(.glyph(.headline))
        .padding(.vertical, Spacing.s)
        .accessibilityElement(children: .combine)
        .flatListRow()
    }
}
