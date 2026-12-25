import Foundation
import Testing

@testable import Delune

/// Answers `/library/checks` with whatever it's told to, held back until `release` when asked.
private final class LightsServer: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://lights.invalid")!
    let token: String? = "lights"
    private let lock = NSLock()
    private var answers: [Result<String, APIError>]
    private var gates: [Int: AsyncStream<Void>]
    private var seen = 0

    init(_ answers: [Result<String, APIError>], held: [Int: AsyncStream<Void>] = [:]) {
        self.answers = answers
        gates = held
    }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        guard path.hasPrefix("/library/checks") else {
            return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
        }
        let (answer, gate) = lock.withLock {
            seen += 1
            return (answers.count > 1 ? answers.removeFirst() : answers[0], gates[seen])
        }
        if let gate { for await _ in gate {} }
        return (200, Data(try answer.get().utf8))
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

/// Library's lights: a tick only for a check that was done, and Fix all only once they all were.
@MainActor
@Suite(.serialized) struct LibraryChecksTests {
    private func check(_ found: Int, checking: Bool = false, at: Int? = 1, error: String? = nil) -> LibraryCheck {
        LibraryCheck(found: found, checking: checking, progress: checking ? CheckProgress(done: 42, total: 100) : nil,
                     checkedAt: at.map(Int64.init), error: error)
    }

    private func light(_ check: LibraryCheck?, again: Bool = false, unanswered: Bool = false) -> CheckLight {
        .of(check, again: again, unanswered: unanswered)
    }

    private func json(_ checks: [String], fixable: Int) -> Result<String, APIError> {
        let names = ["duplicates", "split_albums", "mixed_quality", "tags"]
        let lights = zip(names, checks).map { "\"\($0)\":\($1)" }.joined(separator: ",")
        let ids = (0..<fixable).map { "\"f\($0)\"" }.joined(separator: ",")
        return .success("{\(lights),\"fixable\":[\(ids)],\"changes\":[]}")
    }

    private let done = #"{"found":3,"checking":false,"checked_at":1}"#
    private let first = #"{"found":2,"checking":true,"progress":{"done":1,"total":2}}"#
    private let quietly = #"{"found":3,"checking":true,"progress":{"done":1,"total":2},"checked_at":1}"#

    private func model(_ server: LightsServer) -> LibraryChecksModel {
        let model = LibraryChecksModel()
        model.server = ServerRoute(client: server)
        return model
    }

    @Test func aTickIsOnlyForACheckThatWasDone() {
        #expect(light(check(0)) == .clear)
        #expect(light(check(4)) == .found(4))
        #expect(light(check(0, checking: true, at: nil)) == .reading(found: 0, progress: CheckProgress(done: 42, total: 100)))
        #expect(light(check(0, at: nil, error: "Couldn't reach Deezer.")) == .failed(found: 0))
        #expect(light(check(5, error: "Couldn't reach Deezer.")) == .failed(found: 5), "what the one before found still shows")
        #expect(light(check(0, error: "Can't read the music folder.")) == .failed(found: 0), "an old tick is no tick")
        #expect(light(nil) == .reading(found: 0, progress: nil), "not asked yet")
        #expect(light(nil, unanswered: true) == .failed(found: 0))
        #expect(light(check(0, checking: true, at: nil), unanswered: true) == .failed(found: 0), "no ring for ever")
    }

    @Test func anAnswerStaysWhileTheServerLooksAgainByItself() {
        #expect(light(check(4, checking: true)) == .found(4))
        #expect(light(check(0, checking: true)) == .clear)
        #expect(light(check(4, checking: true), again: true) == .reading(found: 4, progress: CheckProgress(done: 42, total: 100)))
    }

    @Test func aRingNeverSaysAHundred() {
        #expect(CheckProgress(done: 1512, total: 1512).percent == "99%")
        #expect(CheckProgress(done: 640, total: 1512).percent == "42%")
    }

    @Test func fixAllWaitsForEveryLight() async {
        let model = model(LightsServer([
            json([done, done, done, first], fixable: 9), json([done, done, done, done], fixable: 12),
            json([quietly, quietly, quietly, quietly], fixable: 12), json([done, done, done, done], fixable: 12),
        ]))
        await model.load()
        #expect(model.fixable.isEmpty, "one is still being read")
        await model.load()
        #expect(model.fixable.count == 12)
        await model.load(again: true)
        #expect(model.fixable.isEmpty, "asked to check again")
        #expect(model.light(\.duplicates) == .reading(found: 3, progress: CheckProgress(done: 1, total: 2)))
        await model.load()
        #expect(model.fixable.count == 12)
        #expect(model.light(\.duplicates) == .found(3))
    }

    @Test func fixAllFixesWhatItAskedAbout() async {
        let model = model(LightsServer([json([done, done, done, done], fixable: 12), json([done, done, done, done], fixable: 14)]))
        await model.load()
        model.ask()
        await model.load()
        #expect(model.fixable.count == 14)
        #expect(model.asking.count == 12, "a check that ended while the question was up doesn't add to the answer")
    }

    @Test func aServerThatStopsAnsweringSaysSoAndComesBack() async {
        let broken = APIClient.failure(status: 502, data: Data("<html>".utf8))
        let model = model(LightsServer([.failure(broken), json([done, done, done, done], fixable: 1)]))
        await model.load()
        #expect(model.light(\.tags) == .failed(found: 0))
        #expect(!model.outdated)
        await model.load()
        #expect(model.light(\.tags) == .found(3))
    }

    @Test func anOlderServerCountsFromItsListsAndStillUndoes() async {
        let model = model(LightsServer([.failure(APIClient.failure(status: 404, data: Data()))]))
        await model.load()
        #expect(model.outdated)
        #expect(model.light(\.duplicates) == .found(4))
        #expect(model.light(\.mixedQuality) == .found(2))
        #expect(model.light(\.splitAlbums) == .found(model.checks?.splitAlbums?.found ?? 0))
        #expect(model.light(\.tags) == .off, "only its own page asks")
        #expect(model.fixable.isEmpty)
        #expect(model.checks?.changes.first?.label == "Merged Blonde by Frank Ocean")
    }

    @Test func aLateAnswerDoesntUndoANewerOne() async {
        let gate = AsyncStream<Void>.makeStream()
        let model = model(LightsServer([json([done, done, done, done], fixable: 12), json([done, done, done, done], fixable: 11)],
                                       held: [1: gate.stream]))
        let early = Task { await model.load() }
        while model.asked < 1 { await Task.yield() }
        // The server has the first question before the second goes out.
        try? await Task.sleep(for: .milliseconds(50))
        await model.load()
        #expect(model.fixable.count == 11)
        gate.continuation.finish()
        await early.value
        #expect(model.fixable.count == 11)
    }

    @Test func fixAllSaysWhatItLeftAlone() throws {
        func job(_ fixed: Int, _ skipped: Int) throws -> LibraryJob {
            try APIClient.decoder.decode(LibraryJob.self, from: Data(#"""
            {"id": "j", "kind": "fix-all", "state": "done", "label": "Kept the best copy of Kid A by Radiohead", "items": [],
             "fixed": \#(fixed), "skipped": \#(skipped), "left": []}
            """#.utf8))
        }
        #expect(LibraryJobs.message(try job(12, 0)) == "Fixed 12 albums")
        #expect(LibraryJobs.message(try job(11, 1)) == "Fixed 11 of 12 albums")
        #expect(LibraryJobs.message(try job(1, 0)) == "Kept the best copy of Kid A by Radiohead")
    }
}
