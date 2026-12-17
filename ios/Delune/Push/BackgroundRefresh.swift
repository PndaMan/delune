import BackgroundTasks
import Foundation
import UserNotifications

/// For builds without APNs: every so often iOS wakes the app, which polls the inbox and posts
/// a local notification for anything new and unread. Not main-actor: iOS calls the task handler
/// on a background queue.
enum BackgroundRefresh {
    static let identifier = "com.pndaman.delune.refresh"
    private static let seenKey = "inboxSeenAt"

    /// Must run before the app finishes launching.
    static func register() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: nil) { task in
            handle(Box(task: task))
        }
    }

    static func schedule() {
        let request = BGAppRefreshTaskRequest(identifier: identifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
        try? BGTaskScheduler.shared.submit(request)
    }

    static func cancel() {
        BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
    }

    /// Notifications at or before this time were already seen in the app or posted.
    static func markSeen(upTo at: Int64?) {
        guard let at else { return }
        let defaults = UserDefaults.standard
        if at > Int64(defaults.integer(forKey: seenKey)) { defaults.set(Int(at), forKey: seenKey) }
    }

    /// BGTask isn't Sendable; it is only touched to finish or expire, which iOS allows from any thread.
    private final class Box: @unchecked Sendable {
        let task: BGTask
        init(task: BGTask) { self.task = task }
    }

    private static func handle(_ box: Box) {
        schedule()
        let work = Task {
            let ok = await poll()
            box.task.setTaskCompleted(success: ok)
        }
        box.task.expirationHandler = { work.cancel() }
    }

    static func poll() async -> Bool {
        guard let client = Store.client, client.token != nil || Store.server != nil else { return false }
        let seen = Int64(UserDefaults.standard.integer(forKey: seenKey))
        guard let inbox = try? await client.notifications(since: seen) else { return false }
        // Only what push would have sent: the things that need you.
        let important: Set<String> = [
            "review-ready", "download-failed", "request-new", "pick-a-copy", "playlist-done", "server-problem", "free-flac",
            "diary-added",
        ]
        let fresh = inbox.items
            .filter { !$0.read && $0.at > seen && important.contains($0.kind) }
            .sorted { $0.at < $1.at }
        let center = UNUserNotificationCenter.current()
        for item in fresh.suffix(5) {
            let content = UNMutableNotificationContent()
            content.title = item.title
            if let detail = item.detail { content.body = detail }
            content.sound = .default
            content.threadIdentifier = item.kind
            content.userInfo = ["link": item.link ?? "/", "kind": item.kind]
            try? await center.add(UNNotificationRequest(identifier: item.id, content: content, trigger: nil))
        }
        markSeen(upTo: inbox.items.map(\.at).max())
        return true
    }
}
