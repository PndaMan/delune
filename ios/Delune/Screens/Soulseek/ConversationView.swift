import SwiftUI

/// A private conversation with one Soulseek person, full screen like Messages: their name and
/// face up top (tap for their shares), bubbles, and the glass compose bar on the keyboard.
struct ConversationView: View {
    let username: String

    @Environment(AppModel.self) private var app
    @Environment(SoulseekModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var messages: [ChatMessage]?
    @State private var failed: String?
    @Environment(Router.self) private var router

    /// Open Connections, for people who may fix a Soulseek that's down.
    private var fix: (() -> Void)? {
        guard app.canSettings, !model.online else { return nil }
        return { router.go(.settingsSection(.connections)) }
    }

    var body: some View {
        Group {
            if let messages {
                ChatThread(
                    messages: messages, me: model.me, empty: "Say hello to \(username).",
                    placeholder: model.online ? "Message \(username)" : (model.status?.summary ?? "Offline"),
                    canSend: model.online,
                    fix: fix,
                    send: { [username] text in
                        let sent = try await app.api { try await $0.sendMessage(text, to: username) }
                        if self.messages?.contains(where: { $0.id == sent.id }) == false {
                            self.messages?.append(sent)
                        }
                    },
                    openUser: { model.open(.user($0)) })
            } else if let failed {
                ErrorState(failed) { Task { await load() } }
                    .frame(maxHeight: .infinity)
            } else {
                LoadingState().frame(maxHeight: .infinity)
            }
        }
        .nightSky()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Button { model.open(.user(username)) } label: {
                    HStack(spacing: Spacing.xs) {
                        PeerAvatar(username: username, size: 30)
                        Text(username)
                            .font(.plex(.headline))
                            .foregroundStyle(.ink)
                            .lineLimit(1)
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("\(username), shares")
            }
            ToolbarItem(placement: .topBarTrailing) {
                MoreMenu {
                    Button { model.open(.user(username)) } label: {
                        Label("Shares", systemImage: "folder")
                    }
                    Divider()
                    Button(role: .destructive) {
                        dismiss()
                        model.forgetConversationAfterTransition(username)
                    } label: {
                        Label("Delete conversation", systemImage: "trash")
                    }
                }
            }
        }
        .task { await load() }
        .onChange(of: model.lastUpdate.seq) {
            if case .conversation(let who, _) = model.lastUpdate.update,
               who.caseInsensitiveCompare(username) == .orderedSame {
                Task { await load() }
            }
        }
    }

    private func load() async {
        do {
            let username = username
            let list = try await app.api { try await $0.conversation(with: username) }
            withAnimation(.smooth) { messages = list }
            failed = nil
            model.markRead(conversation: username)
        } catch {
            if messages == nil { failed = APIError.message(error) }
        }
    }
}

/// A room: its talk once joined, a way in when not, and who's here in a sheet.
struct RoomChatView: View {
    let name: String

    @Environment(AppModel.self) private var app
    @Environment(SoulseekModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var room: ChatRoom?
    @State private var failed: String?
    @State private var joining = false
    @State private var joinError: String?
    @State private var showingPeople = false
    @Environment(Router.self) private var router

    private var fix: (() -> Void)? {
        guard app.canSettings, !model.online else { return nil }
        return { router.go(.settingsSection(.connections)) }
    }

    var body: some View {
        Group {
            if let room, room.joined {
                ChatThread(
                    messages: room.messages, me: model.me, showsSenders: true,
                    empty: "No messages yet",
                    placeholder: model.online ? "Say something in \(name)" : (model.status?.summary ?? "Offline"),
                    canSend: model.online,
                    fix: fix,
                    send: { [name] text in
                        try await app.api { try await $0.say(text, in: name) }
                        // The line comes back through the chat events; fetch too, in case they're down.
                        Task {
                            try? await Task.sleep(for: .milliseconds(600))
                            await load()
                        }
                    },
                    openUser: { model.open(.user($0)) })
            } else if room != nil {
                VStack(spacing: Spacing.m) {
                    EmptyState("Not in \(name) yet", illumination: 0.1, actionTitle: joining ? nil : "Join") {
                        Task { await join() }
                    }
                    if joining { InlineSpinner() }
                    if let joinError {
                        Text(joinError).font(.plex(.footnote)).foregroundStyle(.danger).multilineTextAlignment(.center)
                            .padding(.horizontal, Spacing.page)
                    }
                }
                .frame(maxHeight: .infinity)
            } else if let failed {
                ErrorState(failed) { Task { await load() } }.frame(maxHeight: .infinity)
            } else {
                LoadingState().frame(maxHeight: .infinity)
            }
        }
        .nightSky()
        .navigationTitle(name)
        .navigationSubtitle(room?.joined == true ? Text("\(room?.members.count ?? 0) here") : Text(""))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            if let room, room.joined {
                ToolbarItem(placement: .topBarTrailing) {
                    MoreMenu {
                        Button { showingPeople = true } label: {
                            Label("People here", systemImage: "person.2")
                        }
                        Divider()
                        Button(role: .destructive) { Task { await leave() } } label: {
                            Label("Leave \(name)", systemImage: "rectangle.portrait.and.arrow.right")
                        }
                    }
                }
            }
        }
        // Pushed, as Messages' Details is (audit S25); a person's page takes its place.
        .navigationDestination(isPresented: $showingPeople) {
            RoomPeople(name: name, people: room?.members ?? []) { username in
                showingPeople = false
                model.open(.user(username))
            }
        }
        .task { await load() }
        .onChange(of: model.lastUpdate.seq) {
            if case .room(let which, _) = model.lastUpdate.update, which == name {
                Task { await load() }
            }
        }
    }

    private func load() async {
        do {
            let name = name
            let fresh = try await app.api { try await $0.room(name) }
            withAnimation(.smooth) { room = fresh }
            failed = nil
            model.markRead(room: name)
        } catch {
            if room == nil { failed = APIError.message(error) }
        }
    }

    private func join() async {
        guard model.online else {
            joinError = model.status?.summary ?? "Soulseek isn't connected."
            return
        }
        joining = true
        joinError = nil
        do {
            let name = name
            try await app.api { try await $0.joinRoom(name) }
            Haptics.success()
            await load()
            await model.loadOverview()
        } catch {
            joinError = APIError.message(error)
            Haptics.error()
        }
        joining = false
    }

    private func leave() async {
        do {
            let name = name
            try await app.api { try await $0.leaveRoom(name) }
            Haptics.impact()
            await model.loadOverview()
            dismiss()
        } catch {
            guard !APIError.from(error).isCancelled else { return }
            Toasts.shared.error(APIError.message(error))
        }
    }
}

/// Who's in a room, online first, then by name.
private struct RoomPeople: View {
    var name: String
    var people: [RoomPerson]
    var open: (String) -> Void

    private var sorted: [RoomPerson] {
        people.sorted {
            let a = $0.presence == .online, b = $1.presence == .online
            if a != b { return a }
            return $0.username.localizedCaseInsensitiveCompare($1.username) == .orderedAscending
        }
    }

    var body: some View {
        List {
            PageTitle("People here").titleRow()
            ForEach(sorted) { person in
                Button { open(person.username) } label: {
                    FlatRow(person.username, detail: "\(person.files.formatted()) files") {
                        PeerAvatar(username: person.username, size: AvatarSize.row, presence: person.presence)
                    } trailing: {
                        if person.avgSpeed > 0 {
                            Text(Format.speed(person.avgSpeed))
                                .font(.plex(.footnote)).monospacedDigit().foregroundStyle(.inkSecondary)
                        }
                    }
                }
                .buttonStyle(.plain)
                .flatListRow()
            }
        }
        .flatList()
        .detailPage("People here")
        .toolbar(.hidden, for: .tabBar)
    }
}
