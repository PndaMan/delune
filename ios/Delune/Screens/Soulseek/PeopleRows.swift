import SwiftUI

/// The People part: one line for this node, looking someone up, favourites and the people browsed
/// lately.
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
            Text(status?.summary ?? "Checking")
                .font(.plex(.headline))
                .foregroundStyle(.ink)
                .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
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
