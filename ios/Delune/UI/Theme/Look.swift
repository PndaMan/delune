import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
    import UIKit
#endif

/// Which dark sky the app is drawn in. Blue hour is the only light one.
enum Sky: Sendable, Equatable {
    case night, midnight, forest
}

extension ThemeChoice {
    /// The colour scheme to force, or nil to follow the device.
    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .blueHour: .light
        case .night, .midnight, .forest: .dark
        }
    }

    /// The dark palette this theme uses whenever it's dark (System at night included).
    var sky: Sky {
        switch self {
        case .midnight: .midnight
        case .forest: .forest
        case .system, .night, .blueHour: .night
        }
    }

    #if canImport(UIKit)
    var interfaceStyle: UIUserInterfaceStyle {
        switch colorScheme {
        case .light: .light
        case .dark: .dark
        default: .unspecified
        }
    }
    #endif
}

/// The look in use: the account's theme and accent, remembered on the phone so the app opens in the
/// right one before the server answers.
///
/// Palette colours read it, so every view that draws with them redraws when it changes. Light and
/// dark come from the colour scheme where a colour is drawn, so System follows the phone live.
@Observable
final class Look: @unchecked Sendable {
    // Read from any palette lookup; only changed on the main actor.
    static let shared = Look()

    private(set) var choice: AppearanceChoice

    @ObservationIgnored private let defaults: UserDefaults?
    static let storageKey = "delune.appearance"

    /// `defaults` nil saves nothing (the demo).
    init(defaults: UserDefaults?, fallback: AppearanceChoice = .standard) {
        self.defaults = defaults
        choice = defaults.flatMap(Self.saved(in:)) ?? fallback
    }

    private convenience init() {
        if DemoMode.isOn {
            self.init(defaults: nil, fallback: DemoMode.appearance)
        } else {
            self.init(defaults: .standard)
        }
    }

    var colorScheme: ColorScheme? { choice.theme.colorScheme }
    var sky: Sky { choice.theme.sky }
    var accent: AccentChoice { choice.accent }

    /// Switch to `next` everywhere at once, and remember it for the next launch.
    @MainActor
    func apply(_ next: AppearanceChoice) {
        guard next != choice else { return }
        let schemeChanged = next.theme.colorScheme != choice.theme.colorScheme
        choice = next
        if let defaults, let data = try? JSONEncoder().encode(next) {
            defaults.set(data, forKey: Self.storageKey)
        }
        if schemeChanged { updateWindows(animated: true) }
    }

    /// Every window (sheets and alerts included) in this look's colour scheme. SwiftUI's
    /// `preferredColorScheme(nil)` doesn't always hand a window back to the system, so set it here too.
    @MainActor
    func updateWindows(animated: Bool = false) {
        #if canImport(UIKit)
        let style = choice.theme.interfaceStyle
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows where window.overrideUserInterfaceStyle != style {
                if animated {
                    UIView.transition(with: window, duration: 0.3, options: .transitionCrossDissolve) {
                        window.overrideUserInterfaceStyle = style
                    }
                } else {
                    window.overrideUserInterfaceStyle = style
                }
            }
        }
        #endif
    }

    private static func saved(in defaults: UserDefaults) -> AppearanceChoice? {
        guard let data = defaults.data(forKey: storageKey) else { return nil }
        return try? JSONDecoder().decode(AppearanceChoice.self, from: data)
    }
}
