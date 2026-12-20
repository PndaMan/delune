import SwiftUI

/// What delune keeps looking for on your behalf. Add straight from here; swipe to pause or remove.
struct WishlistView: View {
    @Environment(AppModel.self) private var app
    @State private var adding = ""
    @FocusState private var typing: Bool

    private var model: WishlistModel { app.wishlist }

    var body: some View {
        NavigationStack {
            List {
                PageTitle("Wishlist").titleRow()
                // A list that didn't load can't take more: the error stands alone.
                if model.error == nil || !model.items.isEmpty {
                    addField.titleRow().padding(.bottom, Spacing.xs)
                }
                if model.items.isEmpty {
                    Group {
                        if model.loaded {
                            EmptyState("Nothing on the wishlist", illumination: 0.15)
                        } else if let error = model.error {
                            ErrorState(error) { Task { await model.refresh() } }
                        } else {
                            LoadingState()
                        }
                    }
                    .titleRow()
                } else {
                    ForEach(ordered) { item in
                        WishlistRow(item: item)
                            .flatListRow()
                            .swipeActions(edge: .trailing) {
                                Button(role: .destructive) {
                                    Task { await model.remove(item) }
                                } label: {
                                    Label("Remove", systemImage: "minus.circle")
                                }
                                Button {
                                    Haptics.light()
                                    Task { await model.setPaused(item, !item.paused) }
                                } label: {
                                    Label(item.paused ? "Resume" : "Pause", systemImage: item.paused ? "play.fill" : "pause.fill")
                                }
                                .tint(.statusWait)
                            }
                            .contextMenu {
                                Button { Router.shared.search(item.query) } label: {
                                    Label("Search for it", systemImage: "magnifyingglass")
                                }
                                Button { Task { await model.setPaused(item, !item.paused) } } label: {
                                    Label(item.paused ? "Resume" : "Pause", systemImage: item.paused ? "play.fill" : "pause.fill")
                                }
                                Button(role: .destructive) { Task { await model.remove(item) } } label: {
                                    Label("Remove", systemImage: "minus.circle")
                                }
                            }
                    }
                }
            }
            .listStyle(.plain)
            .nightSky()
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Wishlist")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
                    .sharedBackgroundVisibility(.hidden)
            }
        }
        .task { await model.refresh() }
        // A sheet: the tabs' alert can't show over it.
        .removalFailureAlert()
    }

    /// Downloading first, then still looking, then paused; the server's order within each.
    private var ordered: [WishlistItem] {
        func rank(_ item: WishlistItem) -> Int { item.downloadId != nil ? 0 : item.paused ? 2 : 1 }
        return model.items.enumerated()
            .sorted { (rank($0.element), $0.offset) < (rank($1.element), $1.offset) }
            .map(\.element)
    }

    private var addField: some View {
        HStack(spacing: Spacing.xs) {
            TextField("Artist and album", text: $adding)
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .focused($typing)
                .onSubmit(add)
                .deluneField(focused: typing, height: 46)
            Button(action: add) {
                Image(systemName: "plus")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 24, height: 24)
            }
            .buttonStyle(.glassProminent)
            .buttonBorderShape(.circle)
            .tint(.brand)
            .controlSize(.large)
            .disabled(adding.trimmingCharacters(in: .whitespaces).isEmpty)
            .accessibilityLabel("Add to the wishlist")
        }
    }

    private func add() {
        let query = adding.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return }
        // The row shows at once; a refusal stays on it with the reason.
        model.begin(query: query)
        adding = ""
        typing = false
    }
}

private struct WishlistRow: View {
    let item: WishlistItem
    @Environment(AppModel.self) private var app

    var body: some View {
        HStack(spacing: 14) {
            let shown = item.display
            CoverArt.album(item.cover, artist: shown.artist, album: shown.title, size: CoverSize.row)
                .saturation(item.paused ? 0 : 1)
            VStack(alignment: .leading, spacing: 3) {
                Text(item.track ?? shown.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                if let under = item.track != nil ? (shown.artist ?? shown.title) : shown.artist {
                    Text(under)
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                // Just added: the moon while it goes, why not (with Try again) if it didn't.
                if StartKey.isPlaceholder(item.id) {
                    StartStatus(id: item.id) { _ = app.wishlist.begin(query: item.query, cover: item.cover) }
                } else {
                    Text(status)
                        .font(.plex(.footnote))
                        .foregroundStyle(item.downloadId != nil ? Color.statusGood : Color.inkSecondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            // Lossless is the floor anyway; only a higher bar is worth a mark.
            if item.minQuality == .hiRes {
                QualityMark(label: item.minQuality.shortLabel, tier: .hiRes)
            }
        }
        .padding(.vertical, 8)
        .opacity(item.paused ? 0.55 : 1)
    }

    private var status: String {
        if item.downloadId != nil { return "Downloading" }
        if item.paused { return "Paused" }
        guard let searched = item.lastSearched else { return "Looking soon" }
        if item.lastMatches > 0 {
            return "No good copy yet"
        }
        return "Looked \(When.short(searched))"
    }
}
