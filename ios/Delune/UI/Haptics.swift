import UIKit

/// The app's haptic map (docs/ui-rounds/round-9/feedback.md). Five feelings, each with the meaning
/// Apple gives it, played sparingly: nothing plays on an ordinary tap, a navigation or a scroll.
///
/// - `success`: an async result worth feeling landed: an import finished, a hunt found its album,
///   pairing worked, a review was accepted.
/// - `warning`: it finished, but not as hoped: a partial album, nothing found, a copy that's lossy.
/// - `error`: the call failed and the screen says why.
/// - `selection`: a picker, a segmented control or a toggle moved to a new value.
/// - `impact`: something physical: a swipe past its threshold, a drag that snapped, a row leaving
///   or a download starting under the finger.
///
/// SwiftUI views may use `.sensoryFeedback` with the same five (`web/test/feedback.test.ts` checks).
@MainActor
enum Haptics {
    static func success() { UINotificationFeedbackGenerator().notificationOccurred(.success) }
    static func warning() { UINotificationFeedbackGenerator().notificationOccurred(.warning) }
    static func error() { UINotificationFeedbackGenerator().notificationOccurred(.error) }
    static func selection() { UISelectionFeedbackGenerator().selectionChanged() }
    static func impact(_ weight: Weight = .light) { UIImpactFeedbackGenerator(style: weight.style).impactOccurred() }

    /// The old name for `impact()`, kept for a file an open PR is editing; the check counts its uses down.
    static func light() { impact() }

    enum Weight {
        case light, medium

        var style: UIImpactFeedbackGenerator.FeedbackStyle {
            switch self {
            case .light: .light
            case .medium: .medium
            }
        }
    }
}
