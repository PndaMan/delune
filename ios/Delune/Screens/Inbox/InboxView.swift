import SwiftUI

/// The bell's sheet: notifications by day, short and tappable. Tap to go there, swipe to dismiss.
struct InboxView: View {
    @Environment(AppModel.self) private var app
    @State private var confirmingClear = false

    private var model: InboxModel { app.inbox }

    var body: some View {
        NavigationStack {
            Group {
                if model.visible.isEmpty {
                    ScrollView {
                        if model.loaded {
                            EmptyState("All quiet", illumination: 1)
                        } else if let error = model.error {
                            ErrorState(error) { Task { await model.refresh() } }
                        } else {
                            LoadingState()
                        }
                    }
                } else {
                    List {
                        ForEach(model.days) { group in
                            Section {
                                ForEach(group.items) { item in
                                    Button {
                                        Haptics.light()
                                        Task { await model.open(item) }
                                    } label: {
                                        InboxRow(item: item)
                                    }
                                    .buttonStyle(.plain)
                                    .flatListRow()
                                    .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                                        Button(role: .destructive) {
                                            Task { await model.dismiss(item) }
                                        } label: {
                                            Label("Dismiss", systemImage: "xmark")
                                        }
                                    }
                                    .swipeActions(edge: .leading) {
                                        if !item.read {
                                            Button { Task { await model.markRead(item) } } label: {
                                                Label("Read", systemImage: "envelope.open")
                                            }
                                            .tint(.brand)
                                        }
                                    }
                                }
                            } header: {
                                Text(When.day(Int64(group.day.timeIntervalSince1970)))
                                    .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
                                    .foregroundStyle(.inkSecondary)
                                    .textCase(nil)
                                    .padding(.top, Spacing.s)
                            }
                        }
                    }
                    .listStyle(.plain)
                    .listSectionSeparator(.hidden)
                    .scrollContentBackground(.hidden)
                    .refreshable {
                        Haptics.light()
                        await model.refresh()
                    }
                    .animation(.smooth, value: model.visible.map(\.id))
                }
            }
            .navigationTitle("Notifications")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if model.unread > 0 {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button { Task { await model.markAllRead() } } label: {
                            Label("Mark all read", systemImage: "checkmark.circle")
                                .labelStyle(.titleAndIcon)
                                .font(.plex(size: 14, weight: .medium, relativeTo: .subheadline))
                        }
                    }
                } else if !model.visible.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Clear") { confirmingClear = true }
                            .font(.plex(size: 14, weight: .medium, relativeTo: .subheadline))
                    }
                }
            }
            .confirmationDialog("Clear every notification?", isPresented: $confirmingClear, titleVisibility: .visible) {
                Button("Clear", role: .destructive) { Task { await model.clear() } }
            }
        }
        .task { await model.refresh() }
    }
}

private struct InboxRow: View {
    let item: InboxItem

    var body: some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            Image(systemName: symbol)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(tint)
                .frame(width: 34, height: 34)
                .background(tint.opacity(item.read ? 0.08 : 0.16), in: Circle())
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title)
                    .font(.plex(item.read ? .body : .bodyMedium))
                    .foregroundStyle(item.read ? Color.inkSecondary : Color.ink)
                    .lineLimit(2)
                if let detail = item.detail {
                    Text(detail)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(2)
                }
                Text(When.short(item.at))
                    .font(.plex(.caption))
                    .foregroundStyle(.inkTertiary)
                    .padding(.top, 1)
            }
            Spacer(minLength: Spacing.xs)
            if !item.read {
                UnreadDot().padding(.top, 8)
            }
        }
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var tint: Color {
        switch item.kind {
        case "download-failed", "request-declined", "server-problem": .danger
        case "imported": .statusGood
        case "pick-a-copy": .qualityHiRes
        default: .brand
        }
    }

    private var symbol: String {
        switch item.kind {
        case "review-ready": "tray"
        case "download-failed": "exclamationmark.circle"
        case "imported": "checkmark.circle"
        case "new-release": "music.note"
        case "request-new": "plus.bubble"
        case "request-approved": "checkmark.circle"
        case "request-declined": "xmark"
        case "pick-a-copy": "checklist"
        case "playlist-done": "music.note.list"
        case "server-problem": "exclamationmark.icloud"
        default: "bell"
        }
    }
}
