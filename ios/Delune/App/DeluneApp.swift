import SwiftUI

@main
struct DeluneApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @Environment(\.scenePhase) private var scenePhase

    @State private var app = AppModel.shared
    @State private var router = Router.shared

    init() {
        Typography.applyToUIKit()
        ReportLog.shared.setWords(APIClient.pathWords)
        if !DemoMode.isOn { Reports.shared.start(.delune) }
        // The Identify control, the Action button and Siri run their intent here, in the app.
        IdentifyLaunch.attach { Router.shared.open(link: DeluneLink.identify.absoluteString) }
        // The widgets' Refresh runs here too, woken in the background, so the token stays in the app.
        WidgetRefresh.attach { await WidgetPublisher.shared.refreshNow() }
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(app)
                .environment(router)
                .onOpenURL { url in handle(url) }
                // Toasts sit just above the tab bar; sheets host their own (`glassSheet`).
                .toastHost(bottomInset: Spacing.clearance / 2)
        }
        .onChange(of: scenePhase) { _, phase in
            ReportLog.shared.phase(ReportLog.caseName(phase))
            AddMusicModel.shared.setForeground(phase == .active)
            switch phase {
            case .active: app.becameActive()
            case .background:
                // Anything still waiting on Undo happens now, while the app can still send it.
                Toasts.shared.flush()
                app.wentToBackground()
            default: break
            }
        }
    }

    /// `delune://pair?...` and `delune://connect?...` pair; `delune://open/<path>` navigates.
    private func handle(_ url: URL) {
        // Music shared from another app ("Open in delune"): send it to the server.
        if url.isFileURL {
            // Never dropped without a word (Files and Photos say why a share didn't go).
            guard case .ready = app.phase else {
                Toasts.shared.error(app.phase == .pairing ? "Connect to your server to add music" : "Sign in to add music")
                return
            }
            guard app.canDownload else {
                Toasts.shared.error("Ask an admin to let you add music")
                return
            }
            router.go(.tab(.downloads))
            AddMusicModel.shared.add([url])
            return
        }
        guard PairingLink.isPairingLink(url) else {
            router.open(link: url.absoluteString)
            return
        }
        // Ready: RootView asks before switching. Pairing: the pairing screen takes it at once.
        router.pendingServer = url.absoluteString
        if case .signIn = app.phase {
            Task { await app.startPairing() }
        }
    }
}

extension Reports.Host {
    /// Reports go to the paired server, as whoever is signed in there.
    @MainActor static let delune = Reports.Host(
        // Not `me`: it's empty until the server first answers, and offline is when a report matters.
        signedIn: { AppModel.shared.phase == .ready },
        send: { report in try await AppModel.shared.api { try await $0.sendReport(report) } },
        isTransient: { APIError.isTransient($0) }
    )
}
