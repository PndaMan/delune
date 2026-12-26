import Testing

@testable import Delune

// MARK: - Status sheets: information stays in place, a sheet only for a choice or a problem, and
// one look that tells progress from a failure (TestFlight build 50: "majority empty space and some
// weird layout that doesnt relate to if its an error or not").

@Suite struct StatusLookTests {
    private let admin = Me(username: "sam", admin: true, permissions: .all, role: .admin, canImport: true,
                           mode: .navidrome, avatar: nil, token: nil)
    private let listener = Me(username: "sam", admin: false, permissions: Role.listener.permissions ?? .all, role: .listener,
                              canImport: false, mode: .navidrome, avatar: nil, token: nil)

    private func hunt(_ status: HuntStatus, options: Int = 0, noFlac: Bool = false) -> Hunt {
        var hunt = Hunt.placeholder(for: HuntRequest(artist: "Michael Heinkel", album: "Eigenwerke 1980-1983"), by: "sam")
        hunt.id = "h1"
        hunt.status = status
        hunt.noFlac = noFlac
        let candidate = Candidate(
            id: "c1", username: "lowtide", folder: "@@music\\Heinkel", title: "Eigenwerke", parent: "Michael Heinkel",
            files: [], audioFiles: 16, totalBytes: 1, durationSecs: 1, quality: nil, qualityLabel: "MP3 320",
            qualityRank: 0, mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0, queueLength: 0, peer: nil)
        hunt.options = Array(repeating: HuntOption(candidate: candidate, matched: 16, expected: 16, problems: []), count: options)
        return hunt
    }

    private func job(_ status: JobStatus, done: Int = 1, of total: Int = 16, bytes: Int64 = 0, totalBytes: Int64 = 0,
                     waitingForSlot: Int? = nil, error: String? = nil, review: ReviewState = .waiting) -> DownloadJob {
        let files = (0..<total).map { i in
            JobFile(path: "f\(i).flac", name: "\(i + 1). Track.flac", size: 1,
                    status: i < done ? .done : (status == .failed ? .failed : .transferring), bytes: 0, placeInQueue: nil,
                    error: nil)
        }
        return DownloadJob(
            id: "j1", username: "Crazy Frog", folder: "@@music\\Heinkel", title: "Eigenwerke 1980-1983",
            parent: "Michael Heinkel", createdAt: 1, status: status, files: files, bytes: bytes, totalBytes: totalBytes,
            review: review, requestedBy: nil, importedTo: nil, importedAt: nil, priority: nil,
            waitingForSlot: waitingForSlot, error: error)
    }

    private func plan(_ hunt: Hunt, me: Me? = nil, fetchWith: String? = "SpotiFLAC", job: DownloadJob? = nil) -> HuntSheetPlan {
        HuntSheetPlan(hunt: hunt, me: me ?? admin, fetchWith: fetchWith, job: job)
    }

    // MARK: Where a tap goes

    @Test func aBusyHuntOpensNoSheet() {
        // Aidan's screenshot: a download under way, shown in a half-empty sheet.
        for status in [HuntStatus.searching, .downloading, .checking] {
            #expect(plan(hunt(status)).open == .inPlace, "\(status)")
        }
        var placeholder = hunt(.searching)
        placeholder.id = StartKey.id("Michael Heinkel", "Eigenwerke 1980-1983")
        #expect(plan(placeholder).open == .inPlace)
    }

    @Test func aChoiceOrAProblemOpensTheSheet() {
        #expect(plan(hunt(.needsPick, options: 2)).open == .sheet, "copies to pick")
        #expect(plan(hunt(.watching, options: 2, noFlac: true)).open == .sheet, "a lossy copy to get")
        #expect(plan(hunt(.watching)).open == .sheet, "Fetch with is a choice")
        var free = hunt(.watching)
        free.freeOffer = FreeOffer(source: "internet-archive", url: "https://archive.org/details/x", foundAt: 0)
        #expect(plan(free).open == .sheet)
        var refused = hunt(.watching)
        refused.reason = "Soulseek isn't connected."
        #expect(plan(refused, fetchWith: nil).open == .sheet)
    }

    @Test func readyOpensItsReview() {
        var ready = hunt(.review)
        ready.downloadId = "j1"
        #expect(plan(ready).open == .review("j1"))
        #expect(plan(ready, me: listener, fetchWith: nil).open != .review("j1"), "someone who can't import has no review")
    }

    @Test func aListenerWithNothingToDoStaysInPlace() {
        #expect(plan(hunt(.needsPick, options: 2), me: listener, fetchWith: nil).open == .inPlace)
    }

    // MARK: The one look

    @Test func progressLooksLikeProgress() {
        let running = job(.downloading, done: 3, of: 16)
        var downloading = hunt(.downloading)
        downloading.downloadId = "j1"
        let shown = plan(downloading, job: running)
        #expect(shown.look == .progress(StatusProgress(done: 3, total: 16, fraction: 3.0 / 16.0)))
        #expect(shown.title == "Downloading")
        #expect(shown.detail == "From Crazy Frog")
        #expect(shown.look.tone == .busy)
        #expect(shown.look.symbol == nil, "progress draws a bar, not a mark")
    }

    @Test func bytesFillTheBarWhenKnown() {
        let running = job(.downloading, done: 3, of: 16, bytes: 50, totalBytes: 200)
        #expect(running.trackProgress == StatusProgress(done: 3, total: 16, fraction: 0.25))
        #expect(running.trackProgress?.count == "3 of 16")
    }

    @Test func unknownProgressIsASpinner() {
        #expect(plan(hunt(.searching)).look == .progress(nil))
        #expect(job(.queued, done: 0, waitingForSlot: 3).look == .progress(nil))
    }

    @Test func aFailureLooksLikeAFailureAndSaysItOnce() {
        var refused = hunt(.watching)
        refused.reason = "It isn't on Deezer, so there's nothing to hand over."
        let shown = plan(refused)
        #expect(shown.look == .failed)
        #expect(shown.look.tone == .danger)
        #expect(shown.look.symbol == "exclamationmark.triangle.fill")
        #expect(shown.title == "Not on Deezer")
        #expect(shown.detail == nil, "one plain sentence")
    }

    @Test func aMissNeedsYouInOrange() {
        var missed = hunt(.watching)
        missed.attempts = [HuntAttempt(username: "SpotiFLAC", folder: "", qualityLabel: nil, jobId: "j", outcome: .failed,
                                       reason: "SpotiFLAC stopped (exit 1). Last line: No results", picked: false,
                                       startedAt: 0, external: "SpotiFLAC")]
        missed.message = "SpotiFLAC: No results"
        missed.fallbackTried = true
        let shown = plan(missed)
        #expect(shown.look == .attention(symbol: StatusLook.failedSymbol))
        #expect(shown.look.tone == .warning)
        #expect(shown.title == "Not found")
        #expect(shown.detail == "SpotiFLAC couldn't find it")
    }

    @Test func picksFreeCopiesAndWaitingEachHaveTheirLook() {
        #expect(plan(hunt(.needsPick, options: 2)).look.tone == .warning)
        #expect(plan(hunt(.needsPick, options: 2), me: listener, fetchWith: nil).look.tone == .quiet,
                "a pick someone else makes is quiet")
        var free = hunt(.watching)
        free.freeOffer = FreeOffer(source: "internet-archive", url: "https://archive.org/details/x", foundAt: 0)
        #expect(plan(free).look.tone == .good)
        #expect(plan(hunt(.watching)).look == .quiet(symbol: "clock"))
        #expect(plan(hunt(.watching, options: 2, noFlac: true)).look.tone == .warning)
    }

    @Test func titleAndDetailNeverRepeat() {
        var refused = hunt(.watching)
        refused.reason = "Your server is busy. Try again in a moment."
        var noted = hunt(.watching)
        noted.message = "Nobody is sharing it yet"
        for fixture in [refused, noted, hunt(.needsPick, options: 2), hunt(.downloading), hunt(.review), hunt(.searching)] {
            let shown = plan(fixture)
            #expect(shown.title.lowercased() != shown.detail?.lowercased(), "\(fixture.status)")
            #expect(!shown.title.isEmpty)
        }
    }

    // MARK: A download's page

    @Test func aDownloadsLookByState() {
        let running = job(.downloading, done: 5, of: 12)
        #expect(running.look == .progress(StatusProgress(done: 5, total: 12, fraction: 5.0 / 12.0)))
        #expect(running.statusTitle == "Downloading")
        #expect(running.statusDetail == "From Crazy Frog")

        let queued = job(.queued, done: 0, waitingForSlot: 3)
        #expect(queued.statusTitle == "Waiting")
        #expect(queued.statusDetail == "Number 3 in line")

        let failed = job(.failed, done: 3, error: "gave up after 5 tries: couldn't connect to Crazy Frog; they may be offline or behind a firewall")
        #expect(failed.look == .failed)
        #expect(failed.statusTitle == "Crazy Frog is offline")
        #expect(failed.statusDetail == nil)

        #expect(job(.ready, done: 16, review: .ready).look == .good(symbol: "checkmark.circle.fill"))
        #expect(job(.ready, done: 16, review: .checking).look == .progress(nil))
        #expect(job(.imported, done: 16, review: .ready).look.tone == .good)
        #expect(job(.cancelled).look.tone == .quiet)
    }

    @Test func oneMarkForAFailureEverywhere() {
        #expect(StatusLook.failedSymbol == "exclamationmark.triangle.fill")
        #expect(StatusLook.failed.symbol == StatusLook.failedSymbol)
    }

    // MARK: ⋯

    @Test func menuItemsSayWhatTheyDo() {
        #expect(HuntSheetPlan.MenuItem.fetchAgain("SpotiFLAC").title == "Try SpotiFLAC again")
        #expect(HuntSheetPlan.MenuItem.stop.title == "Stop")
        #expect(HuntSheetPlan.MenuItem.findOnSoulseek.systemImage == "magnifyingglass")
    }
}
