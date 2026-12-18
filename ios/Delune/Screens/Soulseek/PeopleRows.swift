import SwiftUI

/// The People part: this node on the network, looking someone up, favourites and the people
/// browsed lately.
struct PeopleRows: View {
    @Environment(AppModel.self) private var app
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
            figures
            lookupRow
                .listRowSeparator(.hidden)
                .flatListRow()
            favourites
            recents
        }
    }

    // MARK: This node

    private var connection: some View {
        let status = model.status
        let online = status?.state == .online
        return HStack(spacing: Spacing.s) {
            MoonView(illumination: online ? 1 : (status?.state == .connecting || status?.state == .reconnecting ? 0.4 : 0.08),
                     size: 34, glow: online)
            VStack(alignment: .leading, spacing: 2) {
                Text(status?.summary ?? "Checking")
                    .font(.plex(.headline))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                if let status, online, let port = status.listenPort {
                    Text(status.reachable ? "Reachable on port \(String(port))" : "Port \(String(port)) isn't reachable from outside")
                        .font(.plex(.detail))
                        .foregroundStyle(status.reachable ? Color.inkSecondary : Color.statusWait)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private var figures: some View {
        if let stats = model.stats {
            figure("Sharing", stats.sharedFiles > 0 ? "\(stats.sharedFiles.formatted()) files" : "Nothing yet")
            figure("Uploading", stats.uploadsRunning + stats.uploadsWaiting > 0
                ? "\(stats.uploadsRunning) now, \(stats.uploadsWaiting) waiting" : "Idle")
            figure("Downloading", stats.downloadsRunning > 0 ? Format.plural(stats.downloadsRunning, "release") : "Idle")
            figure("Sent", Format.bytes(stats.uploadedBytes))
            figure("Received", Format.bytes(stats.downloadedBytes))
            if let children = stats.distributedChildren, children > 0 {
                figure("Relaying searches to", Format.plural(children, "client"))
            }
        }
    }

    private func figure(_ label: String, _ value: String) -> some View {
        HStack {
            Text(label).foregroundStyle(.inkSecondary)
            Spacer(minLength: Spacing.s)
            Text(value).foregroundStyle(.ink).monospacedDigit().lineLimit(1)
        }
        .font(.plex(.body))
        .padding(.vertical, 11)
        .flatListRow()
        .accessibilityElement(children: .combine)
    }

    // MARK: Look someone up

    private var lookupRow: some View {
        HStack(spacing: Spacing.xs) {
            SoulseekField(placeholder: "Soulseek username", text: $lookup, systemImage: "person.crop.circle") { browse() }
            Button("Browse") { browse() }
                .font(.plex(size: 15, weight: .semibold, relativeTo: .body))
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .controlSize(.large)
                .disabled(lookup.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .padding(.top, Spacing.xl)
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
                            PeerAvatar(username: person.username, size: 44, tint: .star)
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
                SectionHeader("Favourites").listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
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
                            PeerAvatar(username: name, size: 40)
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
                SectionHeader("Recently browsed").listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }
}
