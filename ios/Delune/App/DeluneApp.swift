import SwiftUI

@main
struct DeluneApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @Environment(\.scenePhase) private var scenePhase

    @State private var app = AppModel.shared
    @State private var router = Router.shared

    init() {
        Typography.applyToUIKit()
        // The Identify control, the Action button and Siri run their intent here, in the app.
        IdentifyLaunch.attach { Router.shared.open(link: DeluneLink.identify.absoluteString) }
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(app)
                .environment(router)
                .onOpenURL { url in handle(url) }
        }
        .onChange(of: scenePhase) { _, phase in
            AddMusicModel.shared.setForeground(phase == .active)
            switch phase {
            case .active: app.becameActive()
            case .background: app.wentToBackground()
            default: break
            }
        }
    }

    /// `delune://pair?...` and `delune://connect?...` pair; `delune://open/<path>` navigates.
    private func handle(_ url: URL) {
        // Music shared from another app ("Open in delune"): send it to the server.
        if url.isFileURL {
            guard case .ready = app.phase, app.canDownload else { return }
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
