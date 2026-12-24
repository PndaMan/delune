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
