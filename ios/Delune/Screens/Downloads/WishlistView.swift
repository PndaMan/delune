import SwiftUI

/// What delune keeps looking for on your behalf.
struct WishlistView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss

    private var model: WishlistModel { app.wishlist }

    var body: some View {
        NavigationStack {
            Group {
                if model.items.isEmpty {
                    if model.loaded || model.error != nil {
                        EmptyState("Nothing on the wishlist")
                    } else {
                        LoadingState()
                    }
                } else {
                    List {
                        ForEach(model.items) { item in
                            WishlistRow(item: item)
                                .flatListRow()
                                .swipeActions(edge: .trailing) {
                                    Button(role: .destructive) { Task { await model.remove(item) } } label: {
                                        Label("Remove", systemImage: "trash")
                                    }
                                    Button { Task { await model.setPaused(item, !item.paused) } } label: {
                                        Label(item.paused ? "Resume" : "Pause", systemImage: item.paused ? "play.fill" : "pause.fill")
                                    }
                                    .tint(.orange)
                                }
                        }
                    }
                    .listStyle(.plain)
                    .refreshable {
                        Haptics.light()
                        await model.refresh()
                    }
                }
            }
            .nightSky()
            .navigationTitle("Wishlist")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .task { await model.refresh() }
    }
}

private struct WishlistRow: View {
    let item: WishlistItem

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(item.track ?? item.query)
                .font(.plex(.rowTitle))
                .lineLimit(2)
            if item.track != nil {
                Text(item.query)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Text(status)
                .font(.plex(.footnote))
                .foregroundStyle(item.downloadId != nil ? Color.statusGood : Color.inkSecondary)
        }
        .padding(.vertical, 4)
        .opacity(item.paused ? 0.55 : 1)
    }

    private var status: String {
        if item.downloadId != nil { return "Found and downloading" }
        if item.paused { return "Paused" }
        if item.lastSearched == nil { return "Looking soon" }
        if item.lastMatches > 0 { return "\(Format.plural(item.lastMatches, "copy", "copies")) found, none good enough yet" }
        return "Still looking"
    }
}
