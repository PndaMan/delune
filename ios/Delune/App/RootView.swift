import SwiftUI

struct RootView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    var body: some View {
        Group {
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
    }
}

private struct MainTabs: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    var body: some View {
        @Bindable var router = router
        TabView(selection: $router.tab) {
            SearchView()
                .tabItem { Label("Search", systemImage: "magnifyingglass") }
                .tag(AppTab.search)
            DownloadsView()
                .tabItem { Label("Downloads", systemImage: "arrow.down.circle") }
                .tag(AppTab.downloads)
                .badge(app.downloads.active.filter(\.isRunning).count)
            ReviewListView()
                .tabItem { Label("Review", systemImage: "checkmark.seal") }
                .tag(AppTab.review)
                .badge(app.downloads.readyForReview.count)
            InboxView()
                .tabItem { Label("Inbox", systemImage: "bell") }
                .tag(AppTab.inbox)
                .badge(app.inbox.unread)
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if app.connection.showsBanner {
                OfflineBanner()
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.smooth, value: app.connection.showsBanner)
        .sheet(isPresented: $router.showingWishlist) {
            WishlistView()
        }
        .sheet(isPresented: $router.showingSettings) {
            SettingsView()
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
    }
}

/// Thin, quiet, never blocking.
private struct OfflineBanner: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "wifi.slash")
            Text("Can't reach your server")
            Spacer(minLength: 0)
            Button("Retry") { app.connection.reconnect() }
                .font(.footnote.weight(.semibold))
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(.bar)
    }
}
