import SwiftUI

/// The avatar in the top bar, with Soulseek's state as its dot. Tapping it opens a small glass
/// popover: who you are, how Soulseek is doing (for people who manage delune), and where to go.
struct ProfileMenu: View {
    /// The page whose top bar this is. The demo opens the menu on Downloads only.
    var page = ""

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var open = false

    var body: some View {
        let me = app.me
        Button {
            open = true
        } label: {
            AvatarView(username: me?.username ?? "?", version: me?.avatar, size: 34, status: statusColor)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(me.map { "\($0.username), menu" } ?? "Menu")
        .popover(isPresented: $open, arrowEdge: .top) {
            ProfileCard(close: { open = false })
                .presentationCompactAdaptation(.popover)
        }
        .sensoryFeedback(.selection, trigger: open) { _, now in now }
        // Every tab's bar has this button, so the Review badge is brand purple from launch.
        .background(TabBadgeTint(count: app.downloads.readyForReview.count))
        .task {
            if DemoMode.screen == .profileMenu, page == "Downloads" {
                try? await Task.sleep(for: .milliseconds(600))
                open = true
            }
        }
    }

    private var statusColor: Color? {
        guard app.canManage, let state = app.soulseek?.state else { return nil }
        return ProfileCard.color(for: state)
    }
}

private struct ProfileCard: View {
    var close: () -> Void

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var confirmingSignOut = false

    static func color(for state: SoulseekState) -> Color {
        switch state {
        case .online: .statusGood
        case .connecting, .reconnecting, .unknown: .statusWait
        case .stopped, .notConfigured: .statusBad
        }
    }

    private var canSignOut: Bool { app.me?.mode == .navidrome && !Store.pairedWithCode }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            identity
                .padding(.horizontal, Spacing.m)
                .padding(.top, Spacing.m)
                .padding(.bottom, Spacing.s)

            if app.canManage, let soulseek = app.soulseek {
                HStack(spacing: Spacing.s) {
                    MoonView(
                        illumination: soulseek.state == .online ? 1 : 0.3, size: 20,
                        glow: soulseek.state == .online)
                    Text(soulseekLine(soulseek))
                        .font(.plex(.detail))
                        .foregroundStyle(soulseek.state == .online ? Color.inkSecondary : Self.color(for: soulseek.state))
                        .lineLimit(2)
                }
                .padding(.horizontal, Spacing.m)
                .padding(.bottom, Spacing.s)
            }

            Divider().overlay(Color.hairline)

            item("History", "clock.arrow.circlepath") { router.present(.history) }
            item("Settings", "slider.horizontal.3") { router.go(.tab(.settings)) }
            if app.canManage {
                item("Pair a phone", "iphone") {
                    router.go(.tab(.settings))
                    SettingsNavigation.shared.pairing = true
                }
            }
            if canSignOut {
                Divider().overlay(Color.hairline)
                Button { confirmingSignOut = true } label: {
                    row("Sign out", "rectangle.portrait.and.arrow.right", tint: .ink)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.bottom, Spacing.xs)
        .frame(width: 268)
        .confirmationDialog("Sign out of delune?", isPresented: $confirmingSignOut, titleVisibility: .visible) {
            Button("Sign out", role: .destructive) {
                close()
                Task { await app.signOut() }
            }
        }
    }

    private func soulseekLine(_ status: SoulseekStatus) -> String {
        switch status.state {
        case .online: status.username.map { "Connected to Soulseek as \($0)" } ?? "Connected to Soulseek"
        case .notConfigured: "Soulseek isn't set up"
        default: "Soulseek: \(status.summary.lowercased())"
        }
    }

    private var identity: some View {
        let me = app.me
        let name = me.map { $0.mode == .open ? "delune" : $0.username } ?? ""
        return HStack(spacing: Spacing.s) {
            AvatarView(username: me?.username ?? "?", version: me?.avatar, size: 48)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).plexStyle(.headline).foregroundStyle(.ink).lineLimit(1)
                if let me, me.mode != .open {
                    Text(me.admin ? "Admin" : "Member")
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                }
            }
        }
    }

    private func item(_ title: String, _ icon: String, action: @escaping () -> Void) -> some View {
        Button {
            close()
            action()
        } label: {
            row(title, icon, tint: .ink)
        }
        .buttonStyle(.plain)
    }

    private func row(_ title: String, _ icon: String, tint: Color) -> some View {
        HStack(spacing: 14) {
            Image(systemName: icon)
                .font(.system(size: 16))
                .foregroundStyle(tint == .ink ? Color.inkSecondary : tint)
                .frame(width: 22)
            Text(title).font(.plex(.rowTitle)).foregroundStyle(tint)
            Spacer()
        }
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, 11)
        .contentShape(Rectangle())
    }
}
