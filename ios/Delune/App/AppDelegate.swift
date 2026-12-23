import UIKit
import UserNotifications

@MainActor
final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        // Set before launch ends so a notification that cold-launched the app still deep-links.
        UNUserNotificationCenter.current().delegate = self
        UNUserNotificationCenter.current().setNotificationCategories([Self.pickCategory])
        BackgroundRefresh.register()
        PushManager.shared.launched()
        AddMusicModel.shared.launched()
        return true
    }

    /// The phone woke the app because an upload request finished while it was away.
    func application(
        _ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
        completionHandler: @escaping () -> Void
    ) {
        guard identifier == BackgroundUploads.identifier else {
            completionHandler()
            return
        }
        AddMusicModel.shared.backgroundEventsDone = completionHandler
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        PushManager.shared.didRegister(deviceToken: deviceToken)
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: any Error) {
        PushManager.shared.didFailToRegister(error)
    }

    /// A new release: Get best copy right from the notification, or Open.
    private static let pickCategory = UNNotificationCategory(
        identifier: "pick",
        actions: [
            UNNotificationAction(identifier: "get", title: "Get best copy", options: [.authenticationRequired]),
            UNNotificationAction(identifier: "open", title: "Open", options: [.foreground]),
        ],
        intentIdentifiers: []
    )

    /// A tapped notification: `link` is a web-UI path such as `/review`. Get best copy starts the
    /// pick's hunt without opening the app.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        let link = info["link"] as? String
        if response.actionIdentifier == "get", let pick = info["pick"] as? String {
            if await Self.get(pick) { return }
        }
        let id = info["id"] as? String
        await MainActor.run { Router.shared.open(link: link) }
        // Opened from the banner: the bell's copy is read too.
        if let id { await AppModel.shared.inbox.markRead(id: id) }
    }

    /// Starts a pick's Get best copy; false if it didn't go (the app opens instead).
    private static func get(_ pick: String) async -> Bool {
        (try? await AppModel.shared.api { try await $0.getPick(pick) }) != nil
    }

    /// In the foreground the inbox updates live, but a banner still helps.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .list, .sound]
    }
}
