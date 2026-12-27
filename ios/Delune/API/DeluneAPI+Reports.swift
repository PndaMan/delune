import Foundation

// Problem reports: what the app saw goes to the paired server, for whoever fixes delune
// (Reports/, docs/book/src/use/problem-reports.md).

extension DeluneAPI {
    func sendReport(_ report: NewReport) async throws { try await call("POST", "/reports", body: report) }

    /// Whether this server keeps reports; an older one has no such route. nil when it didn't say.
    func keepsReports() async -> Bool? {
        do {
            // There's never a report called this: any answer in delune's own words means the route is there.
            _ = try await exchange("GET", "/reports/check", query: [], body: nil, slow: false)
            return true
        } catch {
            let error = APIError.from(error)
            if error.needsNewerServer { return false }
            return error.code == nil ? nil : true
        }
    }
}

extension APIClient {
    /// Every fixed word in the server's paths. In a problem report any other part of a path reads `*`, so
    /// a word missing here costs a little detail and never shows an id or a name.
    static let pathWords = Set("""
        accept-faults account album albums all another-source apns appearance approval artist artwork \
        automation avatar avatars bandcamp batch chat check checks city classify clear concerts connect cover \
        decision defaults detect devices diagnostics diary digest dismiss download downloads events explore \
        external favourites fetch files finish fix fix-all folder follows free get health history hunts \
        ignore image import import-options jobs join lastfm library listenbrainz lyrics messages missing music naming \
        navidrome navidrome-admin notifications options pair pair-codes password pause-all permissions pick \
        picks picture playlists port preferences preview prioritise purchases quota radar rating read recent \
        refresh release reports requests rescan restore resume retry review role rooms run saved search seeds \
        server services session sessions settings setup shares sharing shelf sign-out-others songs soulseek \
        soundcloud sources spectrogram speeds splits stats stop storage sync tags test tidy tokens track \
        trash undismiss undo unplayed upgrades uploads users wishlist
        """.split(separator: " ").map(String.init))
}
