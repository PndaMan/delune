import SwiftUI

extension EnvironmentValues {
    /// Inside a sheet (`glassSheet`) or a full-screen cover: a hunt pushes in its stack there
    /// instead of opening a second sheet on top.
    @Entry var inSheet = false
}

extension View {
    /// Opens a hunt from its status, where you are. A status that's only information (busy, nothing
    /// to choose) opens no sheet: `openAlbum` pushes the album page, which shows it inline (Apple
    /// Music shows a download where it is). A choice or a problem opens the one hunt sheet over the
    /// tabs (`HuntSheets`), sized to what's in it; inside a sheet already, the hunt pushes in that
    /// sheet's stack instead. Without `openAlbum` the sheet has no Open album, for a page that's
    /// already it.
    func huntSheet(_ hunt: Binding<Hunt?>, openAlbum: ((AlbumHit) -> Void)? = nil) -> some View {
        modifier(HuntPresenter(hunt: hunt, openAlbum: openAlbum))
    }
}

/// Every hunt opens through here: in place, the one sheet over the tabs, or a push when there's a
/// sheet up. `hunt` is only the tap; it's cleared at once.
private struct HuntPresenter: ViewModifier {
    @Binding var hunt: Hunt?
    var openAlbum: ((AlbumHit) -> Void)?

    @Environment(AppModel.self) private var app
    @Environment(\.inSheet) private var inSheet
    /// Find on Soulseek from the sheet: the results push on this page once it closes.
    @State private var finding: String?
    /// The hunt's page, pushed in this sheet's stack.
    @State private var pushed: Hunt?

    private var inASheet: Bool { inSheet || Router.shared.identify != nil }

    func body(content: Content) -> some View {
        content
            .navigationDestination(item: $pushed) { shown in
                HuntDetailView(huntID: shown.id, fallback: shown, openAlbum: openAlbum, asPage: true)
            }
            .findDestination($finding)
            .onChange(of: hunt?.id, initial: true) { _, id in
                guard id != nil, let shown = hunt else { return }
                hunt = nil
                open(shown)
            }
    }

    private func open(_ shown: Hunt) {
        let plan = HuntSheetPlan(hunt: shown, me: app.me, fetchWith: app.getting.fetchWith,
                                 canOpenAlbum: openAlbum != nil)
        switch plan.open {
        case .review(let job):
            Router.shared.openReview(job)
        case .inPlace:
            if let openAlbum {
                openAlbum(shown.albumHit)
            } else if inASheet {
                pushed = shown
            } else {
                Router.shared.push(.album(shown.albumHit))
            }
        case .sheet:
            if inASheet {
                pushed = shown
            } else {
                HuntSheets.shared.present(shown, behind: HuntBehind(openAlbum: openAlbum, find: { finding = $0 }))
            }
        }
    }
}

private struct HuntSheetHost: ViewModifier {
    @State private var sheets = HuntSheets.shared

    func body(content: Content) -> some View {
        content.fittedSheet(item: $sheets.open) { shown in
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
