import SwiftUI

extension View {
    /// The app's top bar, on every tab's root: tonight's moon and the wordmark (home) and the bell
    /// (the inbox, with an unread dot), on Liquid Glass. Profile is a tab, so no avatar here. `title` isn't shown on
    /// the bar (each page shows its own `PageTitle`); it names the back button of pushed screens.
    func deluneTopBar(_ title: String) -> some View {
        modifier(TopBarModifier(title: title, more: EmptyView()))
    }

    /// The same bar with a ⋯ menu before the bell: the page's secondary actions, so none of them
    /// sit beside the big title.
    func deluneTopBar<More: View>(_ title: String, @ViewBuilder more: () -> More) -> some View {
        modifier(TopBarModifier(title: title, more: more()))
    }
}

private struct TopBarModifier<More: View>: ViewModifier {
    var title: String
    var more: More
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .top, spacing: 0) {
                if app.connection.showsBanner {
                    OfflineBanner()
                        .transition(.move(edge: .top).combined(with: .opacity))
                }
            }
            .animation(.smooth, value: app.connection.showsBanner)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    BrandMark()
                }
                .sharedBackgroundVisibility(.hidden)
                // Keeps the inline title off the bar; the page shows it big instead.
                ToolbarItem(placement: .principal) {
                    Color.clear.frame(width: 1, height: 1).accessibilityHidden(true)
                }
                .sharedBackgroundVisibility(.hidden)
                if More.self != EmptyView.self {
                    ToolbarItem(placement: .topBarTrailing) {
                        MoreMenu { more }
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    InboxBell()
                }
                if router.sheet != .profile {
                    ToolbarItem(placement: .topBarTrailing) {
                        ProfileButton()
                    }
                    .sharedBackgroundVisibility(.hidden)
                }
            }
    }
}

/// The ⋯ button every screen uses for its secondary actions, in the bar. Order inside: what you
/// do next, then where it leads, then a divider and anything destructive last.
struct MoreMenu<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        Menu {
            content
        } label: {
            Image(systemName: "ellipsis")
        }
        .accessibilityLabel("More")
    }
}

/// The same ⋯ at the end of a row: the row's own actions, with a 44 pt tap area.
struct RowMoreMenu<Content: View>: View {
    /// What the row is, for VoiceOver ("More for Punisher").
    var subject: String
    @ViewBuilder var content: Content

    var body: some View {
        Menu {
            content
        } label: {
            Image(systemName: "ellipsis")
                .font(.glyph(.body, weight: .semibold))
                .foregroundStyle(.ink)
                .hitTarget()
        }
        .accessibilityLabel("More for \(subject)")
    }
}

/// Your picture: opens Profile, with settings, People, Library, Diary and devices.
struct ProfileButton: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    var body: some View {
        if let me = app.me {
            Button { router.openProfile() } label: {
                AvatarView(username: me.username, version: me.avatar, size: 32)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Profile")
        }
    }
}

/// Tonight's moon and "delune". Tapping it goes back to Search's home.
struct BrandMark: View {
    @Environment(Router.self) private var router

    var body: some View {
        Button { router.goHome() } label: {
            HStack(spacing: Spacing.xs) {
                MoonView.tonight(size: 22, minimum: 0.18)
                Text("delune")
                    .font(.plex(.headline))
                    .tracking(-0.2)
                    .foregroundStyle(.ink)
            }
            .fixedSize()
        }
        .buttonStyle(.plain)
        .accessibilityLabel("delune")
        .accessibilityHint("Goes to search")
    }
}

/// The bell: opens the inbox. A dot, not a count, when something's unread.
struct InboxBell: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    var body: some View {
        let unread = app.inbox.unread
        Button { router.present(.inbox) } label: {
            Image(systemName: "bell")
                .overlay(alignment: .topTrailing) {
                    if unread > 0 { UnreadDot().offset(x: 2, y: -1) }
                }
        }
        .accessibilityLabel(unread > 0 ? "Notifications, \(unread) unread" : "Notifications")
    }
}

#Preview {
    NavigationStack {
        ScrollView {
            PageTitle("Downloads").padding(.horizontal, Spacing.page)
        }
        .nightSky()
        .deluneTopBar("Downloads")
    }
    .environment(AppModel.shared)
    .environment(Router.shared)
}
