import SwiftUI

extension View {
    /// The app's top bar, on every tab's root: tonight's moon and the wordmark (home), the bell
    /// (the inbox, with an unread dot) and the avatar menu, on Liquid Glass. `title` isn't shown on
    /// the bar (each page shows its own `PageTitle`); it names the back button of pushed screens.
    func deluneTopBar(_ title: String) -> some View {
        modifier(TopBarModifier(title: title))
    }
}

private struct TopBarModifier: ViewModifier {
    var title: String

    func body(content: Content) -> some View {
        content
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
                ToolbarItem(placement: .topBarTrailing) {
                    InboxBell()
                }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
                ToolbarItem(placement: .topBarTrailing) {
                    ProfileMenu(page: title)
                }
                .sharedBackgroundVisibility(.hidden)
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
                    .font(.plex(size: 18, weight: .semibold, relativeTo: .headline))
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
