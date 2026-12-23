import Testing

@testable import Delune

// MARK: - The hunt sheet: one big button by state, the rest under ⋯, nothing said twice

@Suite struct HuntSheetTests {
    private let admin = Me(username: "sam", admin: true, permissions: .all, role: .admin, canImport: true,
                           mode: .navidrome, avatar: nil, token: nil)
    private let listener = Me(username: "sam", admin: false, permissions: Role.listener.permissions ?? .all, role: .listener,
                              canImport: false, mode: .navidrome, avatar: nil, token: nil)

    private func hunt(_ status: HuntStatus, options: Int = 0, noFlac: Bool = false) -> Hunt {
        var hunt = Hunt.placeholder(for: HuntRequest(artist: "Burial", album: "Untrue"), by: "sam")
        hunt.id = "h1"
        hunt.status = status
        hunt.noFlac = noFlac
        let candidate = Candidate(
            id: "c1", username: "lowtide", folder: "@@music\\Burial", title: "Untrue", parent: "Burial",
            files: [], audioFiles: 13, totalBytes: 1, durationSecs: 1, quality: nil, qualityLabel: "MP3 320",
            qualityRank: 0, mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0, queueLength: 0, peer: nil)
        hunt.options = Array(repeating: HuntOption(candidate: candidate, matched: 13, expected: 13, problems: []), count: options)
        return hunt
    }

    private func attempt(_ user: String, _ reason: String, external: String? = nil) -> HuntAttempt {
        HuntAttempt(username: user, folder: "", qualityLabel: "FLAC", jobId: "j-\(user)", outcome: .failed, reason: reason,
                    picked: false, startedAt: 0, external: external)
    }

    /// The SpotiFLAC miss from Aidan's screenshot: three people offline, one who stopped sharing,
    /// then the downloader, which found nothing.
    private var missed: Hunt {
        var hunt = hunt(.watching)
        let offline = { (user: String) in
            "Gave up after 5 tries: couldn't connect to \(user); they may be offline or behind a firewall"
        }
        hunt.attempts = [
            attempt("anna", offline("anna")), attempt("bob", offline("bob")), attempt("carl", offline("carl")),
            attempt("dave", "dave declined: File not shared."),
            attempt("SpotiFLAC", "SpotiFLAC stopped (exit 1). Last line: No results", external: "SpotiFLAC"),
        ]
        hunt.message = "SpotiFLAC: No results"
        hunt.fallbackTried = true
        return hunt
    }

    private func plan(_ hunt: Hunt, me: Me? = nil, fetchWith: String? = "SpotiFLAC", canOpenAlbum: Bool = false) -> HuntSheetPlan {
        HuntSheetPlan(hunt: hunt, me: me ?? admin, fetchWith: fetchWith, canOpenAlbum: canOpenAlbum)
    }

    // MARK: The one big button

    @Test func busyHuntsHaveNoBigButton() {
        for status in [HuntStatus.searching, .downloading, .checking] {
            #expect(plan(hunt(status)).primary == .none)
        }
        var placeholder = hunt(.watching)
        placeholder.id = StartKey.id("Burial", "Untrue")
        #expect(plan(placeholder).primary == .none)
    }

    @Test func copiesToPickAreTheListNotAButton() {
        let picks = plan(hunt(.needsPick, options: 2))
        #expect(picks.primary == .none)
        #expect(picks.status == "Pick a copy")
    }

    @Test func reviewAndFreeCopiesLead() {
        #expect(plan(hunt(.review)).primary == .review)
        var free = hunt(.watching)
        free.freeOffer = FreeOffer(source: "internet-archive", url: "https://archive.org/details/x", foundAt: 0)
        #expect(plan(free).primary == .getFree)
        #expect(plan(free).menu.contains(.notNow))
        free.freeOffer?.source = "bandcamp"
        #expect(plan(free).primary == .openBandcamp)
    }

    @Test func fetchLeadsUntilItMissesThenSearchAgainDoes() {
        let waiting = plan(hunt(.watching))
        #expect(waiting.primary == .fetch("SpotiFLAC"))
        #expect(waiting.menu == [.searchAgain, .findOnSoulseek, .stop])

        let after = plan(missed)
        #expect(after.primary == .searchAgain)
        #expect(after.menu == [.fetchAgain("SpotiFLAC"), .findOnSoulseek, .stop])
    }

    @Test func withoutADownloaderSearchAgainLeads() {
        let waiting = plan(hunt(.watching), fetchWith: nil)
        #expect(waiting.primary == .searchAgain)
        #expect(!waiting.menu.contains(.searchAgain), "never the big button and a menu item at once")
    }

    @Test func lossyOnlyIsOneTap() {
        let lossy = plan(hunt(.watching, options: 2, noFlac: true))
        #expect(lossy.primary == .getLossy)
        #expect(!lossy.menu.contains(.getLossy))
        #expect(lossy.menu.contains(.fetch("SpotiFLAC")), "a FLAC from the downloader still waits under ⋯")
    }

    @Test func aListenerGetsNoButtonsTheServerWouldRefuse() {
        // People who may only ask have no downloader either (`GetAbilities.fetchWith`).
        let theirs = plan(hunt(.needsPick, options: 2), me: listener, fetchWith: nil)
        #expect(theirs.primary == .none)
        #expect(theirs.menu == [.stop])
        #expect(theirs.status == "Being looked at")
        #expect(plan(missed, me: listener, fetchWith: nil).tried.isEmpty, "the copies tried are for people who pick")
    }

    @Test func openAlbumOnlyAwayFromItsPage() {
        #expect(plan(hunt(.watching), canOpenAlbum: true).menu.contains(.openAlbum))
        #expect(!plan(hunt(.watching)).menu.contains(.openAlbum))
    }

    // MARK: One status line, one reason line

    @Test func theMissSaysNotFoundOnceAndWhyOnce() {
        let after = plan(missed)
        #expect(after.status == "Not found")
        #expect(after.reason == HuntSheetPlan.Reason(text: "SpotiFLAC couldn't find it", failed: false))
    }

    @Test func theCopyCountIsNeverALine() {
        var tried = hunt(.watching)
        tried.message = "5 copies didn't work out"
        #expect(plan(tried).reason == nil)
    }

    @Test func aRefusedTapIsTheReasonInPlainWords() {
        var refused = hunt(.watching)
        refused.reason = "It isn't on Deezer, so there's nothing to hand over."
        refused.message = refused.reason
        #expect(plan(refused).reason == HuntSheetPlan.Reason(text: "Not on Deezer", failed: true))
    }

    // MARK: Tried copies

    @Test func triedCopiesGroupByReason() {
        let after = plan(missed)
        #expect(after.triedCount == 5)
        #expect(after.tried == [
            HuntSheetPlan.Tried(names: ["anna", "bob", "carl"], why: "offline"),
            HuntSheetPlan.Tried(names: ["dave"], why: "stopped sharing it"),
            HuntSheetPlan.Tried(names: ["SpotiFLAC"], why: ""),
        ], "the downloader's reason is the line under the status already")
    }

    @Test func noTextRunShowsTwice() {
        var free = hunt(.watching)
        free.freeOffer = FreeOffer(source: "internet-archive", url: "https://archive.org/details/x", foundAt: 0)
        free.message = "Nobody is sharing it yet"
        var refused = missed
        refused.reason = "Your server is busy. Try again in a moment."
        var counted = hunt(.watching)
        counted.message = "5 copies didn't work out"
        counted.attempts = (1...5).map { attempt("user\($0)", "user\($0) declined: Queue full") }
        for fixture in [missed, refused, counted, free, hunt(.needsPick, options: 2), hunt(.downloading), hunt(.review)] {
            let shown = plan(fixture)
            var runs = [fixture.album, fixture.artist, shown.status]
            if let reason = shown.reason { runs.append(reason.text) }
            if shown.triedCount > 0 { runs.append("Tried \(Format.plural(shown.triedCount, "copy", "copies"))") }
            runs += shown.tried.map { "\($0.names.joined(separator: ", ")) \($0.why)" }
            let lowered = runs.map { $0.lowercased() }
            #expect(Set(lowered).count == lowered.count, "\(fixture.status): \(runs)")
        }
    }
}
