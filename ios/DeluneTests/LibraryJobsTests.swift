import Foundation
import Testing

@testable import Delune

/// The demo server, holding fixes until `release()` and refusing those whose "METHOD /path"
/// starts with `refuse`.
private final class FixServer: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://fixing.invalid")!
    let token: String? = "fixing"
    let refuse: String?
    private let gate = AsyncStream<Void>.makeStream()
    private let held: Bool

    init(held: Bool = false, refuse: String? = nil) {
        self.held = held
        self.refuse = refuse
    }

    func release() { gate.continuation.finish() }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        if held, method == "POST" { for await _ in gate.stream {} }
        if let refuse, "\(method) \(path)".hasPrefix(refuse) {
            throw APIError.server(status: 409, code: "changed", message: "It changed since the check. Check again.")
        }
        return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

/// What a job's callbacks saw.
@MainActor
private final class Seen {
    var done = false
    var code: String?
    var progress: [CheckProgress?] = []
}

/// Library fixes: the row goes to Fixing before the server answers, the job's end clears it, and
/// a refusal stays on the row with why. (Serialized: they share `LibraryJobs.shared`.)
@MainActor
@Suite(.serialized) struct LibraryJobsTests {
    private func jobs(_ server: FixServer) -> LibraryJobs {
        let jobs = LibraryJobs.shared
        jobs.server = ServerRoute(client: server)
        return jobs
    }

    @Test func aRowIsFixingBeforeTheServerAnswers() async throws {
        let server = FixServer(held: true)
        let jobs = jobs(server)
        let ended = jobs.ended
        let seen = Seen()
        let task = jobs.run(["dup-kid-a"], toast: false) { try await $0.fixHealth("dup-kid-a") } done: { _ in seen.done = true }
        #expect(jobs.isFixing("dup-kid-a"), "at once, not when the job ends")
        #expect(!seen.done)

        server.release()
        let job = try #require(await task.value)
        #expect(job.state == .done)
        #expect(job.batch != nil, "the toast's Undo")
        #expect(!jobs.isFixing("dup-kid-a"))
        #expect(seen.done)
        #expect(jobs.ended == ended + 1, "screens read the library again")
    }

    @Test func aRefusedFixKeepsItsRowWithWhy() async throws {
        let jobs = jobs(FixServer(refuse: "POST /library/splits/fix"))
        let seen = Seen()
        let task = jobs.run(["wywh"], toast: false) { try await $0.fixSplit("wywh") } failed: { seen.code = $0.code }
        #expect(await task.value == nil)
        #expect(!jobs.isFixing("wywh"))
        #expect(jobs.reason("wywh") == "It changed since the check. Check again.")
        #expect(seen.code == "changed", "the list checks that album again")
        jobs.clear("wywh")
    }

    @Test func undoIsAJobThatPutsEverythingBack() async throws {
        let job = try await ServerRoute(client: FixServer()).api { try await $0.jobEnded(try await $0.restoreTrash("batch-1")) }
        #expect(job.state == .done)
        #expect(job.left.isEmpty)
    }

    @Test func aRunningJobSaysHowFarItHasGot() async throws {
        let json = DemoFixtures.job("fix-all", "Fixing 12 albums", state: "running")
            .replacingOccurrences(of: #""progress":null"#, with: #""progress":{"done":5,"total":12}"#)
        let job = try APIClient.decoder.decode(LibraryJob.self, from: Data(json.utf8))
        let seen = Seen()
        let ended = try await ServerRoute(client: FixServer()).api { api in
            try await api.jobEnded(job) { job in await MainActor.run { seen.progress.append(job.progress) } }
        }
        #expect(ended.state == .done)
        #expect(seen.progress == [CheckProgress(done: 5, total: 12)])
    }

    @Test func afterAFixTheNextSplitShows() {
        func split(_ id: String, blocked: SplitBlocked? = nil) -> SplitFinding {
            SplitFinding(id: id, artist: "A", album: id, folders: [], tracks: 2, pieces: 2, differs: [], blocked: blocked, changes: [])
        }
        let list = [split("a"), split("b"), split("c", blocked: .otherAlbum), split("d")]
        #expect(SplitAlbumsModel.next(after: "a", in: list)?.id == "b")
        #expect(SplitAlbumsModel.next(after: "b", in: list)?.id == "d", "past one it can't fix")
        #expect(SplitAlbumsModel.next(after: "d", in: list)?.id == "b", "the last goes back up")
        #expect(SplitAlbumsModel.next(after: "a", in: list) { $0 == "b" }?.id == "d", "past one already fixing")
        #expect(SplitAlbumsModel.next(after: "a", in: [split("a")]) == nil, "the only one: back to the list")
    }

    @Test func oldLibraryCheckLinksLandOnTheLibraryPage() {
        #expect(Destination.from(link: "/settings/library-check") == .settingsSection(.libraryHub))
        #expect(Destination.from(link: "delune://open/settings/library-check") == .settingsSection(.libraryHub))
    }
}
