import SwiftUI

struct InboxView: View {
    @Environment(AppModel.self) private var app

    private var model: InboxModel { app.inbox }

    var body: some View {
        NavigationStack {
            Group {
                if model.items.isEmpty {
                    if model.loaded {
                        EmptyState("All quiet", illumination: 1)
                    } else if let error = model.error {
                        ErrorState(error) { Task { await model.refresh() } }
                    } else {
                        LoadingState()
                    }
                } else {
                    List(model.items) { item in
                        Button {
                            Task { await model.open(item) }
                        } label: {
                            InboxRow(item: item)
                        }
                        .buttonStyle(.plain)
                        .flatListRow()
                    }
                    .listStyle(.plain)
                    .scrollContentBackground(.hidden)
                    .refreshable {
                        Haptics.light()
                        await model.refresh()
                    }
                }
            }
            .navigationTitle("Notifications")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if !model.items.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Button { Task { await model.markAllRead() } } label: {
                                Label("Mark all read", systemImage: "envelope.open")
                            }
                            .disabled(model.unread == 0)
                            Button(role: .destructive) { Task { await model.clear() } } label: {
                                Label("Clear all", systemImage: "trash")
                            }
                        } label: {
                            Image(systemName: "ellipsis.circle")
                        }
                    }
                }
            }
        }
        .task { await model.refresh() }
    }
}

private struct InboxRow: View {
    let item: InboxItem

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol)
                .font(.title3)
                .foregroundStyle(item.read ? Color.inkTertiary : Color.brand)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline) {
                    Text(item.title)
                        .font(.plex(item.read ? .body : .bodyMedium))
                        .foregroundStyle(item.read ? Color.inkSecondary : Color.ink)
                        .lineLimit(2)
                    Spacer(minLength: 8)
                    Text(Format.relative(item.at))
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkTertiary)
                }
                if let detail = item.detail {
                    Text(detail)
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(3)
                }
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }

    private var symbol: String {
        switch item.kind {
        case "review-ready": "tray"
        case "download-failed": "exclamationmark.triangle"
        case "imported": "music.note.house"
        case "new-release": "opticaldisc"
        case "request-new", "request-approved", "request-declined": "hand.raised"
        case "pick-a-copy": "list.bullet.circle"
        case "playlist-done": "music.note.list"
        case "server-problem": "bolt.horizontal.circle"
        default: "bell"
        }
    }
}
