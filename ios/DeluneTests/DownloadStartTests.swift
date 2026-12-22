import Foundation
import Testing

@testable import Delune

/// The demo server, except that every change (anything but GET) waits until the test lets it
/// through, and then fails with `failure` when one is set. Reads answer at once.
private final class HeldDownloads: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://held.invalid")!
    let token: String? = "held"

    private let lock = NSLock()
    private var open = false
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var failing: APIError?
    private var sent: [String] = []

    var failure: APIError? {
        get { lock.withLock { failing } }
        set { lock.withLock { failing = newValue } }
    }

    /// Changes that reached the server, as "POST /downloads".
    var changes: [String] { lock.withLock { sent } }

    func release() {
        let woken = lock.withLock { () -> [CheckedContinuation<Void, Never>] in
            open = true
            defer { waiting = [] }
            return waiting
        }
        for continuation in woken { continuation.resume() }
    }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        if method != "GET" {
            lock.withLock { sent.append("\(method) \(path)") }
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                let go = lock.withLock { () -> Bool in
                    if open { return true }
                    waiting.append(continuation)
                    return false
                }
                if go { continuation.resume() }
            }
            if let error = failure { throw error }
        }
        return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

/// Waits (up to two seconds) for something the background task does.
@MainActor
private func eventually(_ condition: @MainActor () -> Bool) async -> Bool {
    for _ in 0..<200 {
        if condition() { return true }
        try? await Task.sleep(for: .milliseconds(10))
    }
    return condition()
}

/// A Soulseek folder to download, nobody's in the demo.
private func folder(_ title: String) -> Candidate {
    let folder = "@@music\\Held\\\(title) [FLAC]"
    let files = (1...3).map { i in
        CandidateFile(path: "\(folder)\\0\(i) - Track \(i).flac", name: "0\(i) - Track \(i).flac", size: 30_000_000,
                      audio: true, quality: nil, qualityLabel: "FLAC", durationSecs: 240)
    }
    return Candidate(
        id: "heldshare\u{1F}\(folder)", username: "heldshare", folder: folder, title: "\(title) [FLAC]", parent: "Held",
        files: files, audioFiles: files.count, totalBytes: 90_000_000, durationSecs: 720, quality: nil,
        qualityLabel: "FLAC", qualityRank: 0, mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0,
        queueLength: 0, peer: nil)
}

/// Download and Try someone else show at once; a refusal stays with its reason.
/// (Serialized: they share `Starts.shared`, as `StartTests` does.)
@MainActor
@Suite(.serialized) struct DownloadStartTests {
    private func downloads(_ server: HeldDownloads) -> DownloadsModel {
        let model = DownloadsModel()
        model.server = ServerRoute(client: server)
        return model
    }

    @Test func aDownloadShowsBeforeTheServerAnswersThenBecomesTheRealOne() async {
        let server = HeldDownloads()
        let model = downloads(server)
        let candidate = folder("First Light")

        let placeholder = model.begin(candidate)
        #expect(placeholder.isPlaceholder)
        #expect(model.job(for: candidate)?.id == placeholder.id, "there before the server has answered")
        #expect(model.active.first?.id == placeholder.id)
        #expect(JobDescription.describe(placeholder) == "Starting")
        #expect(placeholder.files.count == 3)
        #expect(placeholder.files.first?.name == "01 - Track 1.flac")
        #expect(model.isStarting(candidate))
        #expect(await eventually { server.changes == ["POST /downloads"] }, "sent in the background")

        server.release()
        #expect(await eventually { !model.isStarting(candidate) })
        #expect(model.job(id: placeholder.id) == nil, "the placeholder gave way")
        #expect(model.jobs.contains { !$0.isPlaceholder })
        #expect(model.reason(for: candidate) == nil)
    }

    @Test func aRefusedDownloadStaysWithItsReason() async {
        let server = HeldDownloads()
        server.failure = .offline
        let model = downloads(server)
        let candidate = folder("Second Light")
        let placeholder = model.begin(candidate)

        server.release()
        #expect(await eventually { !model.isStarting(candidate) })
        let failed = model.job(id: placeholder.id)
        #expect(failed?.status == .failed, "kept, not taken away")
        #expect(failed.map(JobDescription.describe) == "Can't reach your server.")
        #expect(model.reason(for: candidate) == "Can't reach your server.")
        #expect(model.job(for: candidate) == nil, "Download is offered again")

        await model.refresh()
        #expect(model.job(id: placeholder.id)?.status == .failed, "a refresh keeps it")

        await model.remove(failed!)
        #expect(model.job(id: placeholder.id) == nil)
        #expect(model.reason(for: candidate) == nil)
    }

    @Test func startStillThrowsWhyForCallersThatWait() async {
        let server = HeldDownloads()
        server.failure = .server(status: 403, code: "over-quota", message: "You're over your quota.")
        server.release()
        let model = downloads(server)
        do {
            try await model.start(folder("Third Light"))
            Issue.record("the caller should hear why")
        } catch {
            #expect(APIError.from(error).code == "over-quota")
        }
    }

    @Test func anotherSourceShowsAtOnceAndARefusalKeepsTheReason() async throws {
        let server = HeldDownloads()
        server.failure = .server(status: 404, code: "nobody-else", message: "Nobody else has it.")
        let model = downloads(server)
        await model.refresh()
        let stopped = try #require(model.jobs.first { $0.isStopped })

        model.anotherSource(stopped)
        let placeholder = try #require(model.job(id: DownloadJob.anotherSourceID(stopped.id)))
        #expect(JobDescription.describe(placeholder) == "Starting")
        #expect(placeholder.title == stopped.title)
        #expect(Starts.shared.isStarting(stopped.id))

        server.release()
        #expect(await eventually { !Starts.shared.isStarting(stopped.id) })
        #expect(model.job(id: placeholder.id) == nil, "nobody else: the placeholder goes")
        #expect(model.job(id: stopped.id) != nil, "the stopped one stays")
        #expect(Starts.shared.reason(stopped.id) == "Nobody else has it.")
        #expect(model.error == nil, "the reason shows on the row, not a banner nobody sees")
    }
}
