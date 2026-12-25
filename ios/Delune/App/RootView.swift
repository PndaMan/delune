import SwiftUI

/// The whole app under a window: what `DeluneApp` opens, and what `StillsTests` draws.
struct AppRoot: View {
    let app: AppModel
    let router: Router

    var body: some View {
        RootView()
            .environment(app)
            .environment(router)
            // Toasts sit just above the tab bar; sheets host their own (`glassSheet`).
            .toastHost(bottomInset: Spacing.clearance / 2)
            .modifier(LargestText(on: DemoMode.largestText))
    }
}

/// The demo's screens at the largest text size, whatever the phone's own is.
private struct LargestText: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.dynamicTypeSize(.accessibility5) } else { content }
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    var body: some View {
        ZStack {
            NightSky()
            switch app.phase {
            case .pairing:
                PairingView()
            case .signIn(let server):
                SignInView(server: server)
            case .ready:
                MainTabs()
            }
        }
        .animation(.smooth, value: app.phase)
        .font(.plex(.body))
        .foregroundStyle(.ink)
        .tint(.brand)
        .preferredColorScheme(Look.shared.colorScheme)
        .onAppear { Look.shared.updateWindows() }
    }
}

/// The app once signed in: Explore, Downloads and Soulseek on Liquid Glass with Search as the round
/// button, sheets for the inbox and Profile (the avatar), and the offline banner. Pages
/// push in the stack in front (`Router.push`); no sheet opens on top of another. Each tab's root view
/// owns its NavigationStack and `.deluneTopBar(_:)`; replace a tab's contents by changing the view
/// inside its `Tab`.
struct MainTabs: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    private var badge: Int {
        Hunt.badgeCount(ready: app.downloads.readyForReview, hunts: app.hunts.hunts, requests: RequestsModel.shared.requests,
                        me: app.me)
    }

    var body: some View {
        @Bindable var router = router
        TabView(selection: $router.tab) {
            if app.canExplore {
                Tab("Explore", systemImage: "safari", value: AppTab.explore) {
                    ExploreView()
                }
            }
            Tab("Downloads", systemImage: "arrow.down.to.line", value: AppTab.downloads) {
                DownloadsView()
            }
            .badge(badge)
            if app.canSoulseek {
                Tab("Soulseek", systemImage: "globe.europe.africa", value: AppTab.soulseek) {
                    SoulseekTab()
                }
            }
            Tab(value: AppTab.search, role: .search) {
                SearchView()
            }
        }
        .tabBarMinimizeBehavior(.onScrollDown)
        // Brand purple badges on every tab, whichever tab opened first.
        .background(TabBadgeTint(count: badge).frame(width: 0, height: 0).accessibilityHidden(true))
        .glassSheet(item: $router.sheet, detentsFor: { $0 == .inbox ? [.medium, .large] : [.large] }) { sheet in
            switch sheet {
            case .inbox: InboxView()
            case .profile: SettingsView()
            }
        }
        .huntSheetHost()
        // Off while a sheet is up; sheets that delete things show their own.
        .removalFailureAlert(enabled: router.sheet == nil)
        .onChange(of: app.canExplore, initial: true) { _, canExplore in
            // Explore needs search or request; without them Downloads comes first.
            if !canExplore, router.tab == .explore { router.tab = .downloads }
        }
        .onChange(of: router.tab == .soulseek && !app.canSoulseek, initial: true) { _, missing in
            // Soulseek is a tab only for people with the soulseek permission.
            if missing { router.tab = .downloads }
        }
        .confirmationDialog(
            "Switch servers?",
            isPresented: Binding(
                get: { router.pendingServer != nil && app.phase == .ready },
                set: { if !$0 { router.pendingServer = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button("Switch") {
                // Dismissing the dialog clears pendingServer; hand it over again once pairing shows.
                let pending = router.pendingServer
                Task {
                    await app.startPairing()
                    router.pendingServer = pending
                }
            }
            Button("Cancel", role: .cancel) { router.pendingServer = nil }
        } message: {
            if let pending = router.pendingServer, let server = PairingLink.server(from: pending) {
                Text(server)
            }
        }
        .task {
            if let screen = DemoMode.screen { router.openDemoScreen(screen) }
        }
        // Signed out or disconnected: Profile starts at its top for whoever signs in next.
        .onDisappear { SettingsNavigation.shared.reset() }
        .fullScreenCover(item: $router.identify) { request in
            IdentifyView(request: request)
        }
        .fullScreenCover(isPresented: .constant([DemoScreen.components, .coverStates, .widgets, .widgetsNew].contains { $0 == DemoMode.screen })) {
            switch DemoMode.screen {
            case .coverStates: CoverStatesScreen()
            case .widgets: WidgetGallery()
            case .widgetsNew: WidgetGallery(page: .releases)
            default: ComponentGallery()
            }
        }
    }
}

/// Thin, quiet, never blocking: a glass capsule under the top bar (each tab's `.deluneTopBar`
/// shows it, so it sits below the logo instead of over it).
struct OfflineBanner: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        HStack(spacing: Spacing.xs) {
            Image(systemName: "wifi.slash")
            Text("Can't reach your server")
            Button("Try again") { app.connection.reconnect() }
                .font(.plex(.footnote, weight: .semibold))
                .foregroundStyle(.brand)
        }
        .font(.plex(.footnote))
        .foregroundStyle(.ink)
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, Spacing.s)
        .glassEffect(.regular, in: .capsule)
        .padding(.top, Spacing.xxs)
    }
}
