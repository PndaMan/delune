import SwiftUI

/// The Messages part: start a conversation, then everyone you've talked to, newest first.
struct MessagesRows: View {
    @Environment(SoulseekModel.self) private var model
    @State private var someone = ""
    @State private var deleting: String?

    var body: some View {
        HStack(spacing: Spacing.xs) {
            SoulseekField(placeholder: "Message someone", text: $someone, systemImage: "at") { start() }
            FieldButton(label: "Start conversation", systemImage: "square.and.pencil") { start() }
                .disabled(someone.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .padding(.top, Spacing.xs)
        .padding(.bottom, Spacing.s)
        .listRowSeparator(.hidden)
        .flatListRow()
        .confirmationDialog(
            "Delete this conversation?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible, presenting: deleting
        ) { username in
            Button("Delete", role: .destructive) {
                Task { await model.forgetConversation(username) }
            }
            Button("Keep it", role: .cancel) {}
        }

        if let overview = model.overview {
            let conversations = overview.conversations.sorted { ($0.last?.at ?? 0) > ($1.last?.at ?? 0) }
            if conversations.isEmpty {
                EmptyState("No messages yet", illumination: 0.1)
                    .listRowSeparator(.hidden)
                    .flatListRow()
            }
            ForEach(conversations) { conversation in
                Button { model.open(.conversation(conversation.username)) } label: {
                    ConversationRow(conversation: conversation)
                }
                .buttonStyle(.plain)
                .flatListRow()
                .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                    Button(role: .destructive) { deleting = conversation.username } label: {
                        Label("Delete", systemImage: "trash")
                    }
                }
                .contextMenu {
                    Button { model.open(.user(conversation.username)) } label: {
                        Label("Shares", systemImage: "folder")
                    }
                    Button(role: .destructive) { deleting = conversation.username } label: {
                        Label("Delete", systemImage: "trash")
                    }
                }
            }
        } else if let error = model.overviewError {
            ErrorState(error) { Task { await model.loadOverview() } }
                .listRowSeparator(.hidden)
                .flatListRow()
        } else {
            LoadingState(inList: true).listRowSeparator(.hidden).flatListRow()
        }
    }

    private func start() {
        let name = someone.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        someone = ""
        model.open(.conversation(name))
    }
}

private struct ConversationRow: View {
    var conversation: ConversationSummary

    var body: some View {
        let unread = conversation.unread > 0
        HStack(spacing: Spacing.s) {
            PeerAvatar(username: conversation.username, size: 48)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                HStack(alignment: .firstTextBaseline) {
                    Text(conversation.username)
                        .font(.plex(.rowTitle, weight: unread ? .semibold : .medium))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Spacer(minLength: Spacing.xs)
                    if let last = conversation.last {
                        Text(ChatClock.short(last.at))
                            .font(.plex(.footnote))
                            .monospacedDigit()
                            .foregroundStyle(unread ? Color.brand : Color.inkTertiary)
                    }
                }
                HStack(alignment: .top, spacing: Spacing.xs) {
                    Text(preview)
                        .font(.plex(.body))
                        .foregroundStyle(unread ? Color.ink : Color.inkSecondary)
                        .lineLimit(2)
                    Spacer(minLength: 0)
                    if unread { UnreadDot(size: 10).padding(.top, Spacing.xxs) }
                }
            }
        }
        .padding(.vertical, Spacing.s)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var preview: String {
        guard let last = conversation.last else { return "No messages yet" }
        return last.outgoing ? "You: \(last.text)" : last.text
    }
}

/// The Rooms part: find or make a room, the ones delune is in, then the public list.
struct RoomsRows: View {
    @Environment(AppModel.self) private var app
    @Environment(SoulseekModel.self) private var model
    @State private var find = ""
    @State private var refreshing = false

    private var needle: String { find.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        HStack(spacing: Spacing.xs) {
            SoulseekField(placeholder: "Find or create a room", text: $find, systemImage: "magnifyingglass") { openTyped() }
            FieldButton(label: "Refresh room list", systemImage: "arrow.clockwise", spinning: refreshing) {
                Task { await refresh() }
            }
            .disabled(refreshing)
        }
        .padding(.top, Spacing.xs)
        .padding(.bottom, Spacing.xs)
        .listRowSeparator(.hidden)
        .flatListRow()

        if let overview = model.overview {
            let joined = overview.rooms.filter { $0.joined && matches($0) }
            let open = overview.rooms.filter { !$0.joined && matches($0) }.sorted { $0.members > $1.members }
            if !joined.isEmpty {
                Section {
                    ForEach(joined) { room in roomRow(room) }
                } header: {
                    SectionHeader("Joined").listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
                }
            }
            Section {
                if !needle.isEmpty, !overview.rooms.contains(where: { $0.name.caseInsensitiveCompare(needle) == .orderedSame }) {
                    Button { openTyped() } label: {
                        HStack(spacing: Spacing.s) {
                            Image(systemName: "plus.bubble")
                                .font(.glyph(.headline))
                                .foregroundStyle(.brand)
                                .frame(width: 28)
                            Text("Open “\(needle)”")
                                .font(.plex(.rowTitle))
                                .foregroundStyle(.ink)
                            Spacer()
                        }
                        .padding(.vertical, Spacing.s)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                }
                if open.isEmpty, needle.isEmpty {
                    Text("No rooms yet")
                        .font(.plex(.body))
                        .foregroundStyle(.inkSecondary)
                        .padding(.vertical, Spacing.m)
                        .listRowSeparator(.hidden)
                        .flatListRow()
                }
                ForEach(open) { room in roomRow(room) }
            } header: {
                SectionHeader("Public rooms").listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        } else if let error = model.overviewError {
            ErrorState(error) { Task { await model.loadOverview() } }
                .listRowSeparator(.hidden)
                .flatListRow()
        } else {
            LoadingState(inList: true).listRowSeparator(.hidden).flatListRow()
        }
    }

    private func matches(_ room: RoomSummary) -> Bool {
        needle.isEmpty || room.name.localizedCaseInsensitiveContains(needle)
    }

    private func roomRow(_ room: RoomSummary) -> some View {
        let unread = room.unread > 0
        return Button { model.open(.room(room.name)) } label: {
            HStack(spacing: Spacing.s) {
                Text(room.name)
                    .font(.plex(.rowTitle, weight: unread ? .semibold : .medium))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Spacer(minLength: Spacing.xs)
                if unread {
                    Text(room.unread > 99 ? "99+" : "\(room.unread)")
                        .font(.plex(.caption, weight: .semibold))
                        .monospacedDigit()
                        .foregroundStyle(.onBrand)
                        .padding(.horizontal, Spacing.xs)
                        .frame(minWidth: 22, minHeight: 22)
                        .background(Capsule().fill(.brand))
                } else {
                    Label(room.members.formatted(), systemImage: "person.2")
                        .labelStyle(.titleAndIcon)
                        .font(.plex(.footnote))
                        .monospacedDigit()
                        .foregroundStyle(.inkTertiary)
                }
            }
            .padding(.vertical, Spacing.s)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .flatListRow()
        .accessibilityLabel(unread ? "\(room.name), \(room.unread) unread" : "\(room.name), \(room.members) people")
    }

    private func openTyped() {
        guard !needle.isEmpty else { return }
        let name = needle
        find = ""
        model.open(.room(name))
    }

    private func refresh() async {
        refreshing = true
        // The fresh list also arrives on the chat stream; no fixed wait for it.
        try? await app.api { try await $0.refreshRooms() }
        await model.loadOverview()
        refreshing = false
        Haptics.impact()
    }
}
