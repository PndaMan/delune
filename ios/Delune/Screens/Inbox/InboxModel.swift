import Foundation
import Observation
#if canImport(UserNotifications)
    import UserNotifications
#endif

@MainActor
@Observable
final class InboxModel {
    /// Newest first.
    private(set) var items: [InboxItem] = []
    /// Unread, as the bell shows it. Changes the moment something's read or removed, before
    /// the server answers.
    private(set) var unread = 0
    private(set) var loaded = false
    var error: String? = nil

    /// Phones before the server could delete one notification hid swiped ones here. They're
    /// deleted on the server the next time the inbox loads, then forgotten.
    private static let legacyDismissedKey = "delune.inbox.dismissed"
    private var app: AppModel { AppModel.shared }
    /// Bumped by every local change, so an older answer from the server can't undo a newer one.
    private var generation = 0
    /// Deleted here and waiting on Undo: a refresh meanwhile leaves them out.
    private var hiding: Set<String> = []

    /// Grouped by when: today, yesterday, this week, earlier.
    var sections: [InboxSection] { InboxSection.group(items) }

    func reset() {
        items = []
        unread = 0
        loaded = false
        error = nil
        generation += 1
    }

    func refresh() async {
        let asked = generation
        do {
            let inbox = try await app.api { try await $0.notifications() }
            guard asked == generation else { return }
            apply(inbox)
            await forgetLegacyDismissed()
        } catch {
            if !loaded, asked == generation { self.error = APIError.from(error).localizedDescription }
        }
    }

    /// A tap: go where it points, and it's read.
    func open(_ item: InboxItem) {
        Router.shared.open(link: item.link, album: item.album)
        Task { await markRead(item) }
    }

    func markRead(_ item: InboxItem) async {
        guard let index = items.firstIndex(where: { $0.id == item.id }), !items[index].read else { return }
        change { $0.items[index].read = true }
        await send { try await $0.markRead([item.id]) }
    }

    /// A push was opened: its inbox item is read, as Mail marks a message opened from a banner.
    /// Works before the inbox has loaded too.
    func markRead(id: String) async {
        if let index = items.firstIndex(where: { $0.id == id }) {
            guard !items[index].read else { return }
            change { $0.items[index].read = true }
        } else {
            generation += 1
        }
        await send { try await $0.markRead([id]) }
    }

    func markAllRead() async {
        guard unread > 0 else { return }
        change { model in model.items = model.items.map { var item = $0; item.read = true; return item } }
        Haptics.success()
        await send { try await $0.markRead(nil) }
    }

    /// Swiped away: gone at once, with Undo; the server hears when the toast goes (Mail).
    func delete(_ item: InboxItem) async {
        guard items.contains(where: { $0.id == item.id }) else { return }
        let before = items
        Toasts.shared.undoable(
            "Deleted",
            apply: {
                hiding.insert(item.id)
                change { model in model.items.removeAll { $0.id == item.id } }
            },
            revert: { [weak self] in self?.restore(before, unhiding: [item.id]) },
            commit: { [weak self] in
                guard let self else { return }
                defer { self.hiding.remove(item.id) }
                let inbox = try await self.app.api { try await $0.deleteNotification(item.id) }
                self.apply(inbox)
            }
        )
    }

    /// Clear: empty at once, with Undo, instead of asking.
    func clear() async {
        guard !items.isEmpty else { return }
        let before = items
        let ids = Set(items.map(\.id))
        Toasts.shared.undoable(
            "Cleared",
            apply: {
                hiding.formUnion(ids)
                change { $0.items = [] }
            },
            revert: { [weak self] in self?.restore(before, unhiding: ids) },
            commit: { [weak self] in
                guard let self else { return }
                defer { self.hiding.subtract(ids) }
                try await self.app.api { try await $0.clearNotifications() }
            }
        )
    }

    /// Undo, or a failed delete: the rows come back, and anything newer stays.
    private func restore(_ before: [InboxItem], unhiding ids: Set<String>) {
        hiding.subtract(ids)
        change { model in
            let newer = model.items.filter { item in !before.contains { $0.id == item.id } }
            model.items = (newer + before.filter { ids.contains($0.id) || model.items.contains($0) })
                .sorted { $0.at > $1.at }
        }
    }

    // MARK: -

    /// A local change, shown at once; the bell's count follows it.
    private func change(_ edit: (InboxModel) -> Void) {
        generation += 1
        edit(self)
        unread = items.filter { !$0.read }.count
        withdrawDelivered()
    }

    /// Tells the server, then takes its answer (unless something changed meanwhile). If it
    /// refused, the server's own state comes back so nothing looks done that wasn't.
    private func send(_ op: @escaping @Sendable (any DeluneAPI) async throws -> Inbox) async {
        let asked = generation
        do {
            let inbox = try await app.api(op)
            if asked == generation { apply(inbox) }
        } catch {
            await refresh()
        }
    }

    private func apply(_ inbox: Inbox) {
        items = inbox.items.filter { !hiding.contains($0.id) }.sorted { $0.at > $1.at }
        unread = hiding.isEmpty ? inbox.unread : items.filter { !$0.read }.count
        loaded = true
        error = nil
        withdrawDelivered()
        // Anything seen here needn't come back as a background notification.
        BackgroundRefresh.markSeen(upTo: items.first?.at)
    }

    /// Read or removed here: take it out of Notification Centre too, so the phone and the
    /// inbox agree. Background-refresh alerts carry the notification's id; pushes don't, so
    /// they go once nothing is unread.
    private func withdrawDelivered() {
        #if canImport(UserNotifications)
        guard !DemoMode.isOn else { return }
        let center = UNUserNotificationCenter.current()
        guard unread > 0 else {
            center.removeAllDeliveredNotifications()
            return
        }
        let live = Set(items.filter { !$0.read }.map(\.id))
        Task {
            let delivered = await center.deliveredNotifications()
            let stale = delivered.map(\.request.identifier).filter { id in
                id.hasPrefix("n") && !live.contains(id)
            }
            if !stale.isEmpty { center.removeDeliveredNotifications(withIdentifiers: stale) }
        }
        #endif
    }

    private func forgetLegacyDismissed() async {
        let defaults = UserDefaults.standard
        guard let hidden = defaults.stringArray(forKey: Self.legacyDismissedKey) else { return }
        defaults.removeObject(forKey: Self.legacyDismissedKey)
        for id in hidden where items.contains(where: { $0.id == id }) {
            // Swiped long ago: no toast, no Undo.
            change { model in model.items.removeAll { $0.id == id } }
            await send { try await $0.deleteNotification(id) }
        }
    }
}

/// A run of notifications under one heading.
struct InboxSection: Identifiable, Equatable, Sendable {
    enum Period: Int, Sendable, CaseIterable {
        case today, yesterday, thisWeek, earlier

        var title: String {
            switch self {
            case .today: "Today"
            case .yesterday: "Yesterday"
            case .thisWeek: "This week"
            case .earlier: "Earlier"
            }
        }
    }

    var period: Period
    var items: [InboxItem]
    var id: Int { period.rawValue }

    /// Newest first, empty headings left out.
    static func group(_ items: [InboxItem], now: Date = Date(), calendar: Calendar = .current) -> [InboxSection] {
        let today = calendar.startOfDay(for: now)
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today) ?? today
        let week = calendar.date(byAdding: .day, value: -6, to: today) ?? today
        func bucket(_ item: InboxItem) -> Period {
            let date = Date(timeIntervalSince1970: TimeInterval(item.at))
            if date >= today { return .today }
            if date >= yesterday { return .yesterday }
            if date >= week { return .thisWeek }
            return .earlier
        }
        let grouped = Dictionary(grouping: items.sorted { $0.at > $1.at }, by: bucket)
        return Period.allCases.compactMap { period in
            grouped[period].map { InboxSection(period: period, items: $0) }
        }
    }
}
