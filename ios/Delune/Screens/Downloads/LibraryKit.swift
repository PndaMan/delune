import SwiftUI
import UIKit

// Small pieces the Downloads, Review, Inbox, History and Settings screens share.

/// A Soulseek user who isn't a delune person: their initial on the tertiary ink, like a monogram in
/// Messages (web: SharerAvatar, iOS: SharerMark).
struct SharerDot: View {
    var username: String
    var size: CGFloat = 22

    var body: some View {
        let initial = username.first(where: { $0.isLetter || $0.isNumber }).map { String($0).uppercased() } ?? "?"
        Text(initial)
            .font(.plex(size: size * 0.5, weight: .semibold, relativeTo: .caption)) // type-scale: fixed
            .foregroundStyle(.ground)
            .frame(width: size, height: size)
            .background(Color.inkTertiary, in: Circle())
            .accessibilityHidden(true)
    }
}

extension View {
    /// A title row at the top of a flat list.
    func titleRow() -> some View {
        flatListRow().listRowSeparator(.hidden)
    }
}

/// One line of state: an icon and a few words in a colour (statuses, verdicts).
struct StatusLine: View {
    var text: String
    var systemImage: String?
    var color: Color = .inkSecondary
    var spinning = false
    var lineLimit = 2
    /// Footnote under a row's lines; a sheet's header sets its own.
    var role: TypeRole = .footnote

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            if spinning {
                InlineSpinner(.mini, tint: color)
                    .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 3 }
            } else if let systemImage {
                Image(systemName: systemImage).font(.glyph(.caption, weight: .semibold))
            }
            Text(text).lineLimit(lineLimit)
        }
        .font(.plex(role))
        .foregroundStyle(color)
    }
}

/// Paints the tab bar's badges in the brand colour. SwiftUI's `.badge` draws them system red and the
/// appearance proxy doesn't reach iOS 26's bar, so this sets each tab item directly, again whenever
/// `count` or the accent changes (SwiftUI may rebuild the item then).
struct TabBadgeTint: UIViewRepresentable {
    var count: Int
    /// Repaints when the accent changes too.
    var accent: AccentChoice = Look.shared.accent

    func makeUIView(context: Context) -> TintView { TintView() }

    func updateUIView(_ view: TintView, context: Context) {
        view.apply()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            view.apply()
        }
    }

    final class TintView: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            apply()
            Task { @MainActor [weak self] in
                try? await Task.sleep(for: .milliseconds(500))
                self?.apply()
            }
        }

        func apply() {
            guard let root = window?.rootViewController, let bar = Self.tabBarController(in: root) else { return }
            let palette = Palette.current
            let brand = palette.brand.uiColor, onBrand = palette.onBrand.uiColor
            let appearance = bar.tabBar.standardAppearance.copy()
            for layout in [appearance.stackedLayoutAppearance, appearance.inlineLayoutAppearance, appearance.compactInlineLayoutAppearance] {
                for state in [layout.normal, layout.selected] {
                    state.badgeBackgroundColor = brand
                    state.badgeTextAttributes = [.foregroundColor: onBrand]
                }
            }
            for item in bar.tabBar.items ?? [] {
                item.badgeColor = brand
                item.setBadgeTextAttributes([.foregroundColor: onBrand], for: .normal)
                item.setBadgeTextAttributes([.foregroundColor: onBrand], for: .selected)
                item.standardAppearance = appearance
                item.scrollEdgeAppearance = appearance
            }
        }

        private static func tabBarController(in controller: UIViewController) -> UITabBarController? {
            if let bar = controller as? UITabBarController { return bar }
            for child in controller.children {
                if let found = tabBarController(in: child) { return found }
            }
            if let presented = controller.presentedViewController, let found = tabBarController(in: presented) {
                return found
            }
            return nil
        }
    }
}

/// A text field on the night sky: surface fill, hairline edge, brand ring while focused.
struct FieldStyle: ViewModifier {
    var focused = false
    var height: CGFloat = 50

    func body(content: Content) -> some View {
        content
            .font(.plex(.rowTitle, weight: .regular))
            .foregroundStyle(.ink)
            .tint(.brand)
            .padding(.horizontal, Spacing.m)
            .frame(height: height)
            .background(Color.surface.opacity(0.7), in: RoundedRectangle(cornerRadius: Radius.xl, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: Radius.xl, style: .continuous)
                    .strokeBorder(focused ? Color.brand.opacity(0.5) : Color.fieldBorder, lineWidth: 1)
            )
            .shadow(color: focused ? Color.brand.opacity(0.16) : .clear, radius: 6)
            .animation(.smooth(duration: 0.2), value: focused)
    }
}

extension View {
    func deluneField(focused: Bool = false, height: CGFloat = 50) -> some View {
        modifier(FieldStyle(focused: focused, height: height))
    }
}
