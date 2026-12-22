import SwiftUI

extension View {
    /// A hunt's sheet over the page that opened it (Apple Music and the App Store show a download
    /// where you are, not in another tab). `openAlbum` pushes the album in the stack behind the
    /// sheet; without it, tapping the album only closes the sheet, for a page that's already it.
    func huntSheet(_ hunt: Binding<Hunt?>, openAlbum: ((AlbumHit) -> Void)? = nil) -> some View {
        glassSheet(item: hunt, detents: [.medium, .large]) { shown in
            HuntDetailView(huntID: shown.id, fallback: shown, openAlbum: openAlbum)
        }
    }
}

/// A hunt's sheet opened from a row that has no sheet of its own (Explore's picks, Upgrades): it
/// shows over the tab that's showing, so tapping a status never switches tabs.
@MainActor
@Observable
final class HuntSheets {
    static let shared = HuntSheets()

    /// The hunt whose sheet is open.
    var open: Hunt?

    /// Its sheet, or its review once it's ready for someone who imports.
    func show(_ hunt: Hunt) {
        guard !hunt.isPlaceholder else { return }
        if hunt.status == .review, AppModel.shared.me?.canImport ?? true, let job = hunt.downloadId {
            Router.shared.openReview(job)
        } else {
            open = hunt
        }
    }
}

private struct HuntSheetHost: ViewModifier {
    @State private var sheets = HuntSheets.shared

    func body(content: Content) -> some View {
        content.huntSheet($sheets.open)
    }
}

extension View {
    /// Where `HuntSheets.shared` presents: once, over the tabs.
    func huntSheetHost() -> some View { modifier(HuntSheetHost()) }
}
