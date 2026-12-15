import Foundation
import Observation
import UIKit
import UserNotifications

/// Notifications, one switch: APNs when the server has a key and this build can register,
/// otherwise local notifications from a background refresh that polls the inbox.
///
/// Permission is asked once, after the first download is queued, never at launch.
@MainActor
@Observable
final class PushManager {
    static let shared = PushManager()

    private enum Key {
        static let enabled = "notificationsEnabled"
        static let asked = "notificationsAsked"
        static let broken = "apnsUnavailable"
        static let token = "apnsToken"
    }

    /// The server can send APNs pushes (`GET /api/v1/notifications/apns`).
    private(set) var serverSupportsPush = false
    /// This build can't register for remote notifications (sideloaded, no aps-environment).
    private(set) var remoteUnavailable = UserDefaults.standard.bool(forKey: Key.broken)
    private(set) var enabled = UserDefaults.standard.bool(forKey: Key.enabled)
    private(set) var authorization: UNAuthorizationStatus = .notDetermined

    /// "sandbox" for Debug builds, "production" for Release (Info.plist `DeluneAPNsEnvironment`).
    static let environment: String = {
        if let value = Bundle.main.object(forInfoDictionaryKey: "DeluneAPNsEnvironment") as? String,
           value == "sandbox" || value == "production"
        {
            return value
        }
        #if DEBUG
            return "sandbox"
        #else
            return "production"
        #endif
    }()

    var usesRemotePush: Bool { serverSupportsPush && !remoteUnavailable }

    /// Local notifications from background refresh stand in for APNs.
    var usesFallback: Bool { enabled && !usesRemotePush }

    private var deviceToken: String? {
        get { UserDefaults.standard.string(forKey: Key.token) }
        set { UserDefaults.standard.set(newValue, forKey: Key.token) }
    }

    // MARK: Launch and status

    /// At launch: re-register so a changed device token reaches the server.
    func launched() {
        Task {
            await refreshAuthorization()
            if enabled, authorization == .authorized || authorization == .provisional, !remoteUnavailable {
                UIApplication.shared.registerForRemoteNotifications()
            }
        }
    }

    func refreshAuthorization() async {
        authorization = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
    }

    func refreshServerStatus() async {
        guard let status = try? await AppModel.shared.api({ try await $0.apnsStatus() }) else {
            // Older servers don't have the endpoint (404): no push, fallback only.
            serverSupportsPush = false
            return
        }
        serverSupportsPush = status.available
        if enabled, usesRemotePush, let deviceToken { await upload(deviceToken) }
    }

    // MARK: Asking

    /// After the first queued download: the moment notifications obviously help.
    func askAfterFirstDownload() async {
        guard !UserDefaults.standard.bool(forKey: Key.asked) else { return }
        UserDefaults.standard.set(true, forKey: Key.asked)
        await turnOn()
    }

    func setEnabled(_ on: Bool) async {
        if on {
            await turnOn()
        } else {
            enabled = false
            UserDefaults.standard.set(false, forKey: Key.enabled)
            await unregisterFromServer()
            BackgroundRefresh.cancel()
        }
    }

    private func turnOn() async {
        let center = UNUserNotificationCenter.current()
        let granted = (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) ?? false
        await refreshAuthorization()
        enabled = granted
        UserDefaults.standard.set(granted, forKey: Key.enabled)
        guard granted else { return }
        if !remoteUnavailable { UIApplication.shared.registerForRemoteNotifications() }
        await refreshServerStatus()
    }

    // MARK: Registration callbacks (from the app delegate)

    func didRegister(deviceToken data: Data) {
        let token = data.map { String(format: "%02x", $0) }.joined()
        remoteUnavailable = false
        UserDefaults.standard.set(false, forKey: Key.broken)
        deviceToken = token
        guard enabled else { return }
        Task { await upload(token) }
    }

    /// Sideloaded builds (AltStore, SideStore) lose the aps-environment entitlement and land here.
    func didFailToRegister(_ error: any Error) {
        remoteUnavailable = true
        UserDefaults.standard.set(true, forKey: Key.broken)
    }

    private func upload(_ token: String) async {
        guard serverSupportsPush, AppModel.shared.phase == .ready else { return }
        let registration = APNsRegistration(
            token: token, environment: Self.environment, label: String(UIDevice.current.name.prefix(60)))
        do {
            try await AppModel.shared.api { try await $0.registerAPNs(registration) }
        } catch APIError.server(status: 409, code: _, message: _) {
            // `apns-off`: the server has no APNs key after all.
            serverSupportsPush = false
        } catch {}
    }

    /// On sign-out and disconnect: this phone shouldn't get pushes for an account it left.
    func unregisterFromServer() async {
        guard let deviceToken, AppModel.shared.client != nil else { return }
        try? await AppModel.shared.api { try await $0.unregisterAPNs(token: deviceToken) }
    }

    func scheduleFallbackIfNeeded() {
        if usesFallback { BackgroundRefresh.schedule() }
    }
}
