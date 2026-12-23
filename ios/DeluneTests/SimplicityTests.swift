import Foundation
import Testing

@testable import Delune

// Simplicity audit G2: each error once, in plain words, and no confirm where Undo or a toast does.

private func failedJob(error: String?, files: [(String, String?)]) -> DownloadJob {
    DownloadJob(
        id: "j", username: "anna", folder: "@@music\\Mitski", title: "Be the Cowboy", parent: "Mitski", createdAt: 1,
        status: .failed,
        files: files.map { JobFile(path: $0.0, name: $0.0, size: 1, status: .failed, bytes: 0, placeInQueue: nil, error: $0.1) },
        bytes: 0, totalBytes: 0, review: .waiting, requestedBy: nil, importedTo: nil, importedAt: nil, priority: nil,
        waitingForSlot: nil, error: error)
}

@Suite struct JobReasonTests {
    @Test func soulseekFailuresReadAsPlainWords() {
        let cases: [(String, String)] = [
            ("gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall", "anna is offline"),
            ("gave up after 3 tries: bob didn't answer in time", "bob didn't answer"),
            ("gave up after 5 tries: carl accepted but never started sending", "carl never started sending"),
            ("gave up after 5 tries: the transfer from dave dropped (reset by peer)", "dave's connection dropped"),
            ("gave up after 5 tries: erin's upload failed", "erin couldn't send it"),
            ("gave up after 5 tries: the connection to finn closed", "finn hung up"),
            ("gus declined: File not shared", "gus stopped sharing it"),
            ("hal declined: Queue full", "hal's queue is full"),
            ("ivy declined: Too many megabytes", "ivy's queue is full"),
            ("jo declined: Banned", "jo doesn't share with you"),
            ("there's no Soulseek user called kim", "kim is gone"),
            ("not connected to Soulseek", "Soulseek isn't connected"),
            ("couldn't save the file: Permission denied (os error 13)", "Couldn't save to your music folder"),
            ("the download was abandoned", "Stopped"),
            ("delune restarted before this finished. Fetch it again.", "Interrupted by a restart"),
        ]
        for (raw, plain) in cases {
            #expect(JobReason.plain(raw) == plain, "\(raw)")
        }
    }

    @Test func anythingElsePassesThroughOnOneLine() {
        #expect(JobReason.plain("Can't reach your server.") == "Can't reach your server.")
        #expect(JobReason.plain("disk full\nmore detail") == "Disk full")
    }

    @Test func theHeaderSaysAFailureOnceAndFilesOnlyAddWhatDiffers() {
        let same = "gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall"
        let job = failedJob(error: nil, files: [("01 a.flac", same), ("02 b.flac", same), ("03 c.flac", "anna declined: File not shared")])
        #expect(JobDescription.describe(job) == "anna is offline")
        #expect(JobDescription.fileReason(job.files[0], in: job) == nil, "the header says it")
        #expect(JobDescription.fileReason(job.files[1], in: job) == nil)
        #expect(JobDescription.fileReason(job.files[2], in: job) == "anna stopped sharing it")
    }

    @Test func aJobsOwnErrorIsThePlainHeader() {
        let job = failedJob(error: "delune restarted before this finished. Fetch it again.", files: [("01 a.flac", nil)])
        #expect(JobDescription.describe(job) == "Interrupted by a restart")
        #expect(JobDescription.fileReason(job.files[0], in: job) == nil)
    }
}

@Suite struct RemovalToastTests {
    @Test func aFailedDeleteIsOneLine() {
        #expect(Removals.failureMessage("Couldn't remove", "Can't reach your server.") == "Couldn't remove. Can't reach your server.")
        #expect(Removals.failureMessage("Couldn't stop it.", "Not allowed") == "Couldn't stop it. Not allowed")
        #expect(Removals.failureMessage("", "Gone") == "Gone")
    }

    @MainActor @Test func aFailedDeletePutsTheRowBack() async {
        var rows = ["a"]
        let removed = await Removals.shared.run("Couldn't remove", id: "simplicity-a", take: { rows.removeAll() }, putBack: { rows = ["a"] }) {
            throw APIError.server(status: 500, code: "internal", message: "Something went wrong on your server.")
        }
        #expect(!removed)
        #expect(rows == ["a"], "the row comes back; a toast says why")
        #expect(Removals.shared.keeps("simplicity-a"))
    }
}

@Suite struct RepeatDownloadToastTests {
    @Test func theToastSaysWhatTheLibraryHas() {
        let holding = DemoFixtures.libraryHolding(artist: "Radiohead", album: "Kid A")
        let ask = RepeatDownload(album: "Kid A", fact: LibraryCopy.fact(holding)) {}
        #expect(ask.message == "In your library as FLAC 16/44.1")
    }
}
