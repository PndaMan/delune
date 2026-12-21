import SwiftUI
import UIKit

// Small pieces the Downloads, Review, Inbox, History and Settings screens share.

extension String {
    /// "maya" → "Maya": people by their first name.
    var firstName: String {
        guard let first = first else { return self }
        return first.uppercased() + dropFirst()
    }
}

enum When {
    /// "just now", "5 min ago", "3 h ago", else "12 Dec" (web: notifications and health).
    static func short(_ unix: Int64, now: Date = Date()) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        let seconds = now.timeIntervalSince(date)
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(Int(seconds / 60)) min ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3600)) h ago" }
        return date.formatted(.dateTime.day().month(.abbreviated))
    }

    /// "Today", "Yesterday", "Monday" within a week, else "12 December".
    static func day(_ unix: Int64, now: Date = Date(), calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        if calendar.isDate(date, inSameDayAs: now) { return "Today" }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
            return "Yesterday"
        }
        if let week = calendar.date(byAdding: .day, value: -6, to: calendar.startOfDay(for: now)), date >= week {
            return date.formatted(.dateTime.weekday(.wide))
        }
        return date.formatted(.dateTime.day().month(.wide))
    }

    /// The start of that day, for grouping.
    static func dayKey(_ unix: Int64, calendar: Calendar = .current) -> Date {
        calendar.startOfDay(for: Date(timeIntervalSince1970: TimeInterval(unix)))
    }
}

/// A Soulseek user who isn't a delune person: their initial on a colour from their name
/// (web: SharerAvatar, hue = hash mod 360).
struct SharerDot: View {
    var username: String
    var size: CGFloat = 22

    static func hue(_ username: String) -> Double {
        var hash: UInt32 = 0
        for scalar in username.unicodeScalars { hash = hash &* 31 &+ scalar.value }
        return Double(hash % 360) / 360
    }

    var body: some View {
        let initial = username.first(where: { $0.isLetter || $0.isNumber }).map { String($0).uppercased() } ?? "?"
        Text(initial)
            .font(.plex(size: size * 0.5, weight: .semibold, relativeTo: .caption)) // type-scale: fixed
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Color(hue: Self.hue(username), saturation: 0.45, brightness: 0.62), in: Circle())
            .accessibilityHidden(true)
    }
}

/// The page title on pushed screens: big in the content, not repeated in the bar. The nav title
/// still names the back button.
struct DetailPageModifier: ViewModifier {
    var title: String

    func body(content: Content) -> some View {
        content
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Color.clear.frame(width: 1, height: 1).accessibilityHidden(true)
                }
                .sharedBackgroundVisibility(.hidden)
            }
    }
}

extension View {
    func detailPage(_ title: String) -> some View { modifier(DetailPageModifier(title: title)) }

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
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            if spinning {
                ProgressView().controlSize(.mini).tint(color)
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
