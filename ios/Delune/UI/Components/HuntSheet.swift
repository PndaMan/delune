import SwiftUI

extension EnvironmentValues {
    /// Inside a sheet (`glassSheet`) or a full-screen cover: a hunt pushes in its stack there
    /// instead of opening a second sheet on top.
    @Entry var inSheet = false
}

/// What the page behind a hunt's sheet does for it once the sheet closes: push the album, or
/// Soulseek's results for it (Apple Music hands off to the page behind a sheet the same way).
struct HuntBehind {
    var openAlbum: ((AlbumHit) -> Void)? = nil
    var find: ((String) -> Void)? = nil
}

extension View {
    /// A hunt's sheet over the page that opened it (Apple Music and the App Store show a download
    /// where you are, not in another tab). There's one sheet for every hunt (`HuntSheets`); inside a
    /// sheet already, the hunt pushes in that sheet's stack instead. `openAlbum` pushes the album in
    /// the stack behind the sheet; without it, the sheet has no Open album, for a page that's already it.
    func huntSheet(_ hunt: Binding<Hunt?>, openAlbum: ((AlbumHit) -> Void)? = nil) -> some View {
        modifier(HuntPresenter(hunt: hunt, openAlbum: openAlbum))
    }
}

/// Every hunt opens through here: the one sheet over the tabs, or a push when there's a sheet up.
private struct HuntPresenter: ViewModifier {
    @Binding var hunt: Hunt?
    var openAlbum: ((AlbumHit) -> Void)?

    @Environment(\.inSheet) private var inSheet
    /// Find on Soulseek from the sheet: the results push on this page once it closes.
    @State private var finding: String?

    func body(content: Content) -> some View {
        if inSheet || Router.shared.identify != nil {
            content.navigationDestination(item: $hunt) { shown in
                HuntDetailView(huntID: shown.id, fallback: shown, openAlbum: openAlbum, asPage: true)
            }
        } else {
            content
                .findDestination($finding)
                .onChange(of: hunt?.id, initial: true) { _, id in
                    guard id != nil, let shown = hunt else { return }
                    hunt = nil
                    HuntSheets.shared.present(shown, behind: HuntBehind(openAlbum: openAlbum, find: { finding = $0 }))
                }
        }
    }
}

/// The one hunt sheet, over the tab that's showing, so tapping a status never switches tabs.
@MainActor
@Observable
final class HuntSheets {
    static let shared = HuntSheets()

    /// The hunt whose sheet is open.
    var open: Hunt?
    /// The page that opened it.
    @ObservationIgnored private(set) var behind = HuntBehind()

    /// Its sheet, or its review once it's ready for someone who imports (Explore's picks, Upgrades).
    func show(_ hunt: Hunt) {
        guard !hunt.isPlaceholder else { return }
        if hunt.status == .review, AppModel.shared.me?.canImport ?? true, let job = hunt.downloadId {
            Router.shared.openReview(job)
        } else {
            present(hunt, behind: HuntBehind())
        }
    }

    /// Its sheet, with what the page behind it does for Open album and Find on Soulseek.
    func present(_ hunt: Hunt, behind: HuntBehind) {
        guard !hunt.isPlaceholder else { return }
        self.behind = behind
        open = hunt
    }
}

private struct HuntSheetHost: ViewModifier {
    @State private var sheets = HuntSheets.shared

    func body(content: Content) -> some View {
        content.glassSheet(item: $sheets.open, detents: [.medium, .large]) { shown in
            HuntDetailView(huntID: shown.id, fallback: shown, openAlbum: sheets.behind.openAlbum,
                           find: sheets.behind.find)
                .reportSheet("hunt")
        }
    }
}

extension View {
    /// Where `HuntSheets.shared` presents: once, over the tabs.
    func huntSheetHost() -> some View { modifier(HuntSheetHost()) }
}
