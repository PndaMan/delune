import Foundation
import Testing

@testable import Delune

private func job(
    _ id: String, _ status: JobStatus, folder: String = "@@music\\Mitski", huntId: String? = nil,
    requestedBy: String? = "sam", waitingForSlot: Int? = nil
) -> DownloadJob {
    var job = DownloadJob(
        id: id, username: folder.isEmpty ? "" : "lowtide", folder: folder, title: id, parent: "Mitski", createdAt: 1,
        status: status, files: [], bytes: 0, totalBytes: 0, review: .waiting, requestedBy: requestedBy,
        importedTo: nil, importedAt: nil, priority: nil, waitingForSlot: waitingForSlot, error: nil)
    job.huntId = huntId
    return job
}

private func hunt(_ id: String, album: String, _ status: HuntStatus, downloadId: String? = nil, by: String = "sam") -> Hunt {
    var hunt = Hunt.placeholder(for: HuntRequest(artist: "Mitski", album: album), by: by)
    hunt.id = id
    hunt.status = status
    hunt.downloadId = downloadId
    return hunt
}

private func request(_ id: String, album: String, _ status: RequestStatus, by: String = "priya", downloadId: String? = nil) -> MusicRequest {
    MusicRequest(id: id, requestedBy: by, requestedAt: 1, title: album, artist: "Mitski", query: album, link: nil,
                 qualityLabel: nil, note: nil, status: status, decidedBy: "ada", decidedAt: 1, reason: nil,
                 downloadId: downloadId, wishlistId: nil)
}

// MARK: - One row per album

@Suite struct DownloadsDedupTests {
    @Test func aHuntsOwnDownloadIsTheHuntsRow() {
        let hunts = [hunt("h1", album: "Be the Cowboy", .downloading, downloadId: "j1")]
        let jobs = [job("j1", .downloading, huntId: "h1"), job("j2", .failed, huntId: "h1"), job("j3", .downloading)]
        let list = DownloadsList(active: jobs, ready: [], hunts: hunts, requests: [])
        #expect(list.hunts.map(\.id) == ["h1"])
        #expect(list.onTheWay.map(\.id) == ["j3"], "the hunt's download isn't a second row")
        #expect(list.failed.isEmpty, "a hunt's failed try doesn't fight the hunt under Failed")
    }

    @Test func anAlbumInReadyToCheckIsNotAlsoAHuntRow() {
        let ready = [job("j1", .ready, huntId: "h1")]
        let hunts = [hunt("h1", album: "Be the Cowboy", .review, downloadId: "j1"), hunt("h2", album: "Puberty 2", .searching)]
        let list = DownloadsList(active: ready, ready: ready, hunts: hunts, requests: [])
        #expect(list.ready.map(\.id) == ["j1"])
        #expect(list.hunts.map(\.id) == ["h2"])
        #expect(list.onTheWay.isEmpty)
    }

    @Test func anApprovedRequestFoldsIntoItsHuntOrDownload() {
        let hunts = [hunt("h1", album: "Be the Cowboy", .searching, by: "priya")]
        let jobs = [job("j9", .downloading, requestedBy: "priya")]
        let requests = [
            request("r1", album: "be the cowboy ", .searching),
            request("r2", album: "Puberty 2", .downloading, downloadId: "j9"),
            request("r3", album: "Laurel Hell", .pending),
            // Someone else's request for the same album isn't this hunt.
            request("r4", album: "Be the Cowboy", .searching, by: "maya"),
        ]
        let list = DownloadsList(active: jobs, ready: [], hunts: hunts, requests: requests)
        #expect(list.requests.map(\.id) == ["r3", "r4"])
        #expect(list.hunts.count == 1 && list.onTheWay.count == 1)
    }

    @Test func nothingAtAllIsEmpty() {
        #expect(DownloadsList(active: [], ready: [], hunts: [], requests: []).isEmpty)
    }
}

// MARK: - Paused is not failed

@MainActor @Suite struct PausedFailedTests {
    @Test func aPauseIsOnTheWayAndAFailureUnderFailed() {
        let list = DownloadsList(active: [job("p", .cancelled), job("f", .failed), job("d", .downloading)],
                                 ready: [], hunts: [], requests: [])
        #expect(list.onTheWay.map(\.id) == ["p", "d"])
        #expect(list.failed.map(\.id) == ["f"])
    }

    @Test func aPauseReadsPaused() {
        #expect(JobDescription.describe(job("p", .cancelled)) == "Paused")
        #if canImport(SwiftUI)
        #expect(HistoryScreen.outcome(job("p", .cancelled)).0 == "Paused")
        #endif
    }

    #if canImport(SwiftUI)
    @Test func historysFailedFilterLeavesPausesOut() {
        let (_, paused) = HistoryScreen.outcome(job("p", .cancelled))
        let (_, failed) = HistoryScreen.outcome(job("f", .failed))
        #expect(!HistoryScreen.isProblem(paused))
        #expect(HistoryScreen.isProblem(failed))
    }
    #endif
}

// MARK: - Retry gating: ▶ resumes a pause, ↻ tries a failure again, never a dead button

@Suite struct JobControlsTests {
    @Test func aPausedSoulseekDownloadResumes() {
        let controls = job("p", .cancelled).controls
        #expect(controls.resume && !controls.tryAgain && !controls.pause)
        #expect(controls.anotherSource && controls.findAnother)
    }

    @Test func aFailedSoulseekDownloadTriesAgain() {
        let controls = job("f", .failed).controls
        #expect(controls.tryAgain && !controls.resume)
    }

    @Test func aDownloadTheServerFetchedHasNoPauseItCantUndo() {
        let running = job("free", .downloading, folder: "").controls
        #expect(!running.pause, "Resume would need a Soulseek folder")
        let failed = job("free", .failed, folder: "").controls
        #expect(!failed.tryAgain && !failed.resume && !failed.anotherSource)
        #expect(failed.findAnother)
    }

    @Test func aHuntsDownloadLeavesSomeoneElseToTheHunt() {
        #expect(!job("h", .failed, huntId: "h1").controls.anotherSource)
    }

    @Test func startNextOnlyWhenWaitingBehindOthers() {
        #expect(job("q", .queued, waitingForSlot: 3).controls.startNext)
        #expect(!job("q", .queued, waitingForSlot: 1).controls.startNext)
        #expect(!job("d", .downloading).controls.startNext)
    }
}

// MARK: - The widget doesn't freeze on old progress

@Suite struct WidgetStaleTests {
    private var snapshot: WidgetSnapshot {
        var snapshot = WidgetSnapshot.preview
        snapshot.updatedAt = Date(timeIntervalSince1970: 1_000_000)
        return snapshot
    }

    @Test func freshProgressStays() {
        let soon = snapshot.updatedAt.addingTimeInterval(60)
        #expect(snapshot.asOf(soon).downloads == snapshot.downloads)
        #expect(!snapshot.downloads.isEmpty)
    }

    @Test func oldProgressGoesButReadyToCheckStays() {
        let later = snapshot.updatedAt.addingTimeInterval(WidgetSnapshot.downloadsLast + 1)
        #expect(snapshot.asOf(later).downloads.isEmpty)
        #expect(snapshot.asOf(later).readyToCheck == snapshot.readyToCheck)
    }
}

// MARK: - A failed fetch puts the picks back, with why

@Suite struct FetchMissedTests {
    @Test func aNeedsPickHuntSaysTheDownloaderMissed() {
        var missed = hunt("h", album: "Untrue", .needsPick)
        missed.message = "Not found with Lidarr"
        #expect(missed.missedLine == "Lidarr couldn't find it")
        missed.status = .watching
        #expect(missed.missedLine == nil, "the reason line under the status says it then")
        var other = hunt("h2", album: "Untrue", .needsPick)
        other.message = "3 close copies"
        #expect(other.missedLine == nil)
    }

    @Test func theStatusSaysNotFoundAndTheReasonSaysWhyInPlainWords() {
        var missed = hunt("h", album: "Untrue", .watching)
        missed.attempts = [HuntAttempt(username: "spotty", folder: "", qualityLabel: nil, jobId: "j1", outcome: .failed,
                                       reason: "spotty stopped (exit 1). Last line: No results", picked: false,
                                       startedAt: 0, external: "spotty")]
        missed.message = "spotty: No results"
        #expect(missed.label == "Not found", "the status comes from the state alone")
        #expect(missed.plainMissed == "spotty couldn't find it")
        missed.message = nil
        #expect(missed.label == "Not found")
        #expect(missed.plainMissed == "spotty couldn't find it", "nothing said, so it found nothing")
        missed.message = "spotty: login expired"
        #expect(missed.plainMissed == "spotty failed: login expired")
        missed.status = .needsPick
        missed.message = "spotty: No results"
        #expect(missed.missedLine == "spotty couldn't find it")
    }
}
