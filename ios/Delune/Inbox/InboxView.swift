import SwiftUI

struct InboxView: View {
    @Environment(AppModel.self) private var app

    private var model: InboxModel { app.inbox }

    var body: some View {
        NavigationStack {
            Group {
                if model.items.isEmpty {
                    if model.loaded {
                        ContentUnavailableView("All quiet", systemImage: "bell")
                    } else if let error = model.error {
                        ContentUnavailableView("Couldn't load", systemImage: "wifi.slash", description: Text(error))
                    } else {
                        ProgressView()
                    }
                } else {
                    List(model.items) { item in
                        Button {
                            Task { await model.open(item) }
                        } label: {
                            InboxRow(item: item)
                        }
                        .buttonStyle(.plain)
                    }
                    .listStyle(.plain)
                    .refreshable {
                        Haptics.light()
                        await model.refresh()
                    }
                }
            }
            .navigationTitle("Inbox")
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
                .foregroundStyle(item.read ? Color.secondary : Color.accentColor)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline) {
                    Text(item.title)
                        .font(.body.weight(item.read ? .regular : .semibold))
                        .lineLimit(2)
                    Spacer(minLength: 8)
                    Text(Format.relative(item.at))
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                }
                if let detail = item.detail {
                    Text(detail)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(3)
                }
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }

    private var symbol: String {
        switch item.kind {
        case "review-ready": "checkmark.seal"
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
