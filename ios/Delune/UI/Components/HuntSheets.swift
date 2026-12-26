import Observation

/// What the page behind a hunt's sheet does for it once the sheet closes: push the album, or
/// Soulseek's results for it (Apple Music hands off to the page behind a sheet the same way).
struct HuntBehind {
    var openAlbum: ((AlbumHit) -> Void)? = nil
    var find: ((String) -> Void)? = nil
}

/// The one hunt sheet, over the tab that's showing, so tapping a status never switches tabs.
@MainActor
@Observable
final class HuntSheets {
    @OnePerLaunch static var shared = HuntSheets()

    /// The hunt whose sheet is open.
    var open: Hunt?
    /// The page that opened it.
    @ObservationIgnored private(set) var behind = HuntBehind()

    /// From a status with no page of its own behind it (Explore's cards): its review once it's
    /// ready for someone who imports, the album page pushed where you are when the status is only
    /// information, else its sheet.
    func show(_ hunt: Hunt) {
        guard !hunt.isPlaceholder else { return }
        let app = AppModel.shared
        let plan = HuntSheetPlan(hunt: hunt, me: app.me, fetchWith: app.getting.fetchWith)
        switch plan.open {
        case .review(let job): Router.shared.openReview(job)
        case .inPlace: Router.shared.push(.album(hunt.albumHit))
        case .sheet: present(hunt, behind: HuntBehind())
        }
    }

    /// Its sheet, with what the page behind it does for Open album and Find on Soulseek.
    func present(_ hunt: Hunt, behind: HuntBehind) {
        guard !hunt.isPlaceholder else { return }
        self.behind = behind
        open = hunt
    }
}
