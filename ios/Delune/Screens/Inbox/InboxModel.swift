import Foundation
import Observation

@MainActor
@Observable
final class InboxModel {
    private(set) var items: [InboxItem] = []
    private(set) var unread = 0
    private(set) var loaded = false
    var error: String? = nil
    /// Swiped away here. The server keeps notifications until they're cleared all at once, so a
    /// dismissed one is marked read and hidden on this phone only.
    private(set) var dismissed: Set<String> = Set(UserDefaults.standard.stringArray(forKey: InboxModel.dismissedKey) ?? [])

    private static let dismissedKey = "delune.inbox.dismissed"
    private var app: AppModel { AppModel.shared }

    /// What the inbox shows: newest first, without dismissed ones.
    var visible: [InboxItem] { items.filter { !dismissed.contains($0.id) } }

    /// Grouped by day, newest day first.
    var days: [InboxDay] {
        let groups = Dictionary(grouping: visible) { When.dayKey($0.at) }
        return groups.keys.sorted(by: >).map { InboxDay(day: $0, items: (groups[$0] ?? []).sorted { $0.at > $1.at }) }
    }

    func reset() {
        items = []
        unread = 0
        loaded = false
    }

    func refresh() async {
        do {
            apply(try await app.api { try await $0.notifications() })
        } catch {
            if !loaded { self.error = APIError.from(error).localizedDescription }
        }
    }

    func open(_ item: InboxItem) async {
        Router.shared.open(link: item.link)
        guard !item.read else { return }
        if let next = try? await app.api({ try await $0.markRead([item.id]) }) { apply(next) }
    }

    func markRead(_ item: InboxItem) async {
        guard !item.read else { return }
        if let next = try? await app.api({ try await $0.markRead([item.id]) }) { apply(next) }
    }

    func dismiss(_ item: InboxItem) async {
        dismissed.insert(item.id)
        // Remember only ids the server still has, so the list doesn't grow forever.
        let known = Set(items.map(\.id))
        UserDefaults.standard.set(Array(dismissed.intersection(known)), forKey: Self.dismissedKey)
        await markRead(item)
    }

    func markAllRead() async {
        if let next = try? await app.api({ try await $0.markRead(nil) }) {
            apply(next)
            Haptics.success()
        }
    }

    func clear() async {
        items = []
        unread = 0
        dismissed = []
        UserDefaults.standard.removeObject(forKey: Self.dismissedKey)
        Haptics.light()
        try? await app.api { try await $0.clearNotifications() }
    }

    private func apply(_ inbox: Inbox) {
        items = inbox.items.sorted { $0.at > $1.at }
        unread = inbox.unread
        loaded = true
        error = nil
        // Anything seen here needn't come back as a background notification.
        BackgroundRefresh.markSeen(upTo: items.first?.at)
    }
}

/// One day's notifications.
struct InboxDay: Identifiable, Sendable {
    var day: Date
    var items: [InboxItem]
    var id: Date { day }
}
