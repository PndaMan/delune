import Foundation
import Observation

@MainActor
@Observable
final class InboxModel {
    private(set) var items: [InboxItem] = []
    private(set) var unread = 0
    private(set) var loaded = false
    var error: String? = nil

    private var app: AppModel { AppModel.shared }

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

    func markAllRead() async {
        if let next = try? await app.api({ try await $0.markRead(nil) }) { apply(next) }
    }

    func clear() async {
        items = []
        unread = 0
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
