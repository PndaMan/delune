import Foundation
import Observation

/// The Soulseek tab's four parts, in the order of the switcher.
enum SoulseekSection: String, CaseIterable, Identifiable, Sendable {
    case people, messages, rooms, uploads
    var id: String { rawValue }

    var title: String {
        switch self {
        case .people: "People"
        case .messages: "Messages"
        case .rooms: "Rooms"
        case .uploads: "Uploads"
        }
    }
}

/// Screens pushed inside the Soulseek tab.
enum SoulseekRoute: Hashable, Sendable {
    case user(String)
    case conversation(String)
    case room(String)
    case release(Candidate, context: String)
    /// A shared folder by its path (a `?copy=` link), loaded when it shows.
    case sharedCopy(String, folder: String)

    var isChat: Bool {
        switch self {
        case .conversation, .room: true
        default: false
        }
    }
}

/// What the whole tab shares: the chat overview (for badges and lists), favourites, network
/// stats, recently browsed people, and the live chat stream that keeps them fresh.
@MainActor
@Observable
final class SoulseekModel {
    var section: SoulseekSection = .people

    private(set) var overview: ChatOverview?
    private(set) var overviewError: String?
    private(set) var favourites: [FavouriteUser] = []
    private(set) var stats: SoulseekStats?
    private(set) var recents: [String] = []
    /// Bumped for every chat event, with the event, so open threads can reload.
    private(set) var lastUpdate: (seq: Int, update: ChatUpdate) = (0, .unknown)
    /// The Uploads part: what goes out, polled only while it shows.
    let uploads = UploadsModel()

    private var app: AppModel { AppModel.shared }

    init() {
        recents = RecentPeople.load(for: AppModel.shared.me?.username)
    }

    // MARK: Derived

    var status: SoulseekStatus? { app.soulseek }
    var online: Bool { status?.state == .online }
    /// Our own Soulseek name, to tell our lines in rooms from everyone else's.
    var me: String? { status?.username }

    var unreadMessages: Int { overview?.conversations.reduce(0) { $0 + $1.unread } ?? 0 }
    var unreadRooms: Int { overview?.rooms.filter(\.joined).reduce(0) { $0 + $1.unread } ?? 0 }

    func isFavourite(_ username: String) -> Bool {
        favourites.contains { $0.username.caseInsensitiveCompare(username) == .orderedSame }
    }

    // MARK: Loading

    func loadAll() async {
        async let a: Void = loadOverview()
        async let b: Void = loadFavourites()
        async let c: Void = loadStats()
        async let d: Void = app.refreshSoulseek()
        _ = await (a, b, c, d)
    }

    func loadOverview() async {
        do {
            var fresh = try await app.api { try await $0.chat() }
            fresh.conversations.removeAll { !Removals.shared.keeps("chat-\($0.username)") }
            overview = fresh
            overviewError = nil
        } catch {
            if overview == nil { overviewError = APIError.message(error) }
        }
    }

    func loadFavourites() async {
        if let list = try? await app.api({ try await $0.favourites() }) { favourites = list }
    }

    func loadStats() async {
        if let stats = try? await app.api({ try await $0.soulseekStats() }) { self.stats = stats }
    }

    /// While the tab is on screen: the chat stream (reconnecting after 3 s, giving up on 403) and
    /// stats every 5 s. The connection state and the overview follow `/api/v1/events`; they're
    /// polled only while that stream is down.
    func live() async {
        await withTaskGroup(of: Void.self) { group in
            group.addTask { await self.stream() }
            group.addTask {
                await self.every(.seconds(4)) {
                    if !self.app.connection.streamLive { await self.app.refreshSoulseek() }
                }
            }
            group.addTask { await self.every(.seconds(5)) { await self.loadStats() } }
            group.addTask {
                await self.every(.seconds(60)) {
                    if !self.app.connection.streamLive { await self.loadOverview() }
                }
            }
        }
    }

    private func every(_ interval: Duration, _ work: @escaping @MainActor () async -> Void) async {
        while !Task.isCancelled {
            try? await Task.sleep(for: interval)
            if Task.isCancelled { return }
            await work()
        }
    }

    private func stream() async {
        while !Task.isCancelled {
            guard let client = app.client else { return }
            do {
                for try await update in client.chatEvents() {
                    handle(update)
                }
            } catch APIError.server(status: 403, code: _, message: _) {
                return
            } catch APIError.unauthorized {
                await app.handleUnauthorized()
                return
            } catch {
                // Dropped: reconnect shortly.
            }
            try? await Task.sleep(for: .seconds(3))
            // Anything missed while away.
            if !Task.isCancelled { await loadOverview() }
        }
    }

    func handle(_ update: ChatUpdate) {
        lastUpdate = (lastUpdate.seq + 1, update)
        Task { await loadOverview() }
    }

    // MARK: Favourites

    /// Star or unstar: the list changes at once and settles when the server answers.
    func setFavourite(_ username: String, _ on: Bool) async {
        let before = favourites
        if on {
            if !isFavourite(username) {
                favourites.insert(
                    FavouriteUser(username: username, since: Int64(Date().timeIntervalSince1970), savedAt: nil, folders: 0, files: 0),
                    at: 0)
            }
            Haptics.success()
        } else {
            favourites.removeAll { $0.username.caseInsensitiveCompare(username) == .orderedSame }
            Haptics.impact()
        }
        do {
            favourites = try await app.api { on ? try await $0.addFavourite(username) : try await $0.removeFavourite(username) }
        } catch {
            favourites = before
            Haptics.error()
        }
    }

    // MARK: Recently browsed

    func remember(_ username: String) {
        recents = RecentPeople.adding(username, to: recents)
        RecentPeople.save(recents, for: app.me?.username)
    }

    func forget(_ username: String) {
        recents.removeAll { $0.caseInsensitiveCompare(username) == .orderedSame }
        RecentPeople.save(recents, for: app.me?.username)
    }

    // MARK: Conversations

    /// Mail's delete: the row goes with Undo in a toast, and the server forgets the conversation
    /// when the toast goes.
    func forgetConversation(_ username: String) {
        let before = overview
        Removals.shared.runWithUndo(
            "Conversation deleted", id: "chat-\(username)",
            take: { overview?.conversations.removeAll { $0.username == username } },
            putBack: { [weak self] in self?.overview = before }
        ) { [app] in
            try await app.api { try await $0.forgetConversation(with: username) }
        } then: { [weak self] in
            await self?.loadOverview()
        }
    }

    /// From the conversation itself: back to Messages first, then its row leaves.
    func forgetConversationAfterTransition(_ username: String) {
        Task {
            try? await Task.sleep(for: Removals.afterTransition)
            forgetConversation(username)
        }
    }

    /// Opening a thread marks it read on the server; show that straight away.
    func markRead(conversation username: String) {
        guard let index = overview?.conversations.firstIndex(where: { $0.username == username }) else { return }
        overview?.conversations[index].unread = 0
    }

    func markRead(room name: String) {
        guard let index = overview?.rooms.firstIndex(where: { $0.name == name }) else { return }
        overview?.rooms[index].unread = 0
    }

    // MARK: Navigation

    /// What Soulseek opens is pushed onto its tab's stack.
    /// A page outside the tab (a copy's sharer, from Search or Explore) pushes in its own stack:
    /// `open` sets `pushedHere` for it instead of switching to the Soulseek tab.
    var pushesHere = false
    var pushedHere: SoulseekRoute?

    func open(_ route: SoulseekRoute) {
        if pushesHere {
            pushedHere = route
        } else {
            SoulseekNavigation.shared.path.append(route)
        }
    }

    /// A deep link: that part, and the thread, room or person on top of it.
    func follow(_ link: SoulseekLink) {
        if let part = link.section { section = part }
        for route in link.routes { open(route) }
    }

    /// `-demo-screen soulseek-...`: the part (and pushed screen) CI photographs.
    func openDemo(_ screen: DemoScreen) {
        switch screen {
        case .soulseekMessages: section = .messages
        case .soulseekConversation:
            section = .messages
            open(.conversation("vinylghost"))
        case .soulseekRooms: section = .rooms
        case .soulseekRoom:
            section = .rooms
            open(.room("flac"))
        case .soulseekUploads: section = .uploads
        case .soulseekUser: open(.user("vinylghost"))
        default: break
        }
    }
}

/// Recently browsed Soulseek people, newest first, at most six, per signed-in person.
enum RecentPeople {
    static let limit = 6

    static func adding(_ username: String, to list: [String]) -> [String] {
        let rest = list.filter { $0.caseInsensitiveCompare(username) != .orderedSame }
        return Array(([username] + rest).prefix(limit))
    }

    private static func key(_ me: String?) -> String { "delune.recent-users:\(me ?? "")" }

    static func load(for me: String?) -> [String] {
        // The demo saves nothing; it starts with two people already looked up.
        if DemoMode.isOn { return ["crate.digger", "lowtide"] }
        return UserDefaults.standard.stringArray(forKey: key(me)) ?? []
    }

    static func save(_ list: [String], for me: String?) {
        guard !DemoMode.isOn else { return }
        UserDefaults.standard.set(list, forKey: key(me))
    }
}
