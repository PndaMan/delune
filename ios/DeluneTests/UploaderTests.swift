import Foundation
import Testing
#if canImport(CryptoKit)
import CryptoKit
#endif

@testable import Delune

/// A server that takes uploads the way delune does. `answer` can script a piece's reply (nil: store it).
private final class UploadServer {
    var sessions = 0
    var stored: [Int: Data] = [:]
    var calls: [String] = []
    var pieces: [(index: Int, offset: Int64, size: Int)] = []
    var maxChunk: Int64 = 64 << 20
    var answer: (_ attempt: Int, _ index: Int, _ offset: Int64) -> UploadJob.Answer? = { _, _, _ in nil }
    /// Script a finish's reply (nil: answer as delune does).
    var finishAnswer: (_ attempt: Int) -> UploadJob.Answer? = { _ in nil }
    var finishes = 0
    /// Uploads made into downloads: a second for one session would be a duplicate.
    var made: [String] = []
    var session: String { "s\(sessions)" }

    /// Forget every session, as a restarted server does.
    func restart() { stored = [:] }

    func reply(to step: UploadJob.Step, bytes: Data) -> UploadJob.Answer {
        switch step {
        case .start:
            sessions += 1
            calls.append("start")
            return .status(200, try! APIClient.encoder.encode(UploadSession(id: "s\(sessions)", maxChunk: maxChunk)))
        case .finish:
            calls.append("finish")
            finishes += 1
            if let scripted = finishAnswer(finishes) { return scripted }
            // As delune does: told the sizes, a finish with any byte missing is refused with what's here.
            if let body = try? APIClient.decoder.decode(FinishUpload.self, from: bytes), let sizes = body.sizes {
                let here = (0..<max(sizes.count, (stored.keys.max() ?? -1) + 1)).map { Int64(stored[$0]?.count ?? 0) }
                let whole = here.indices.allSatisfy { here[$0] == ($0 < sizes.count ? sizes[$0] : 0) }
                if !whole {
                    return .status(409, try! APIClient.encoder.encode(UploadIncomplete(code: "incomplete", received: here)))
                }
            }
            if !made.contains(session) { made.append(session) }
            return .status(200, try! APIClient.encoder.encode(DemoFixtures.downloads[0]))
        case .piece(let index, let offset, _):
            pieces.append((index, offset, bytes.count))
            if let scripted = answer(pieces.count, index, offset) { return scripted }
            var file = stored[index] ?? Data()
            guard Int64(file.count) == offset else {
                return .status(409, try! APIClient.encoder.encode(UploadReceived(received: Int64(file.count))))
            }
            file.append(bytes)
            stored[index] = file
            return .status(200, try! APIClient.encoder.encode(UploadReceived(received: Int64(file.count))))
        }
    }
}

private func bytes(_ count: Int) -> Data { Data((0..<count).map { UInt8($0 % 251) }) }

private func job(_ files: [(String, Data)]) -> UploadJob {
    var job = UploadJob(title: "In Rainbows", files: files.map { UploadJob.File(name: $0.0, size: Int64($0.1.count)) })
    job.minPiece = 100
    return job
}

/// Answer everything queued, round by round, as the background session would: every lane's request
/// goes out together, and answers meant for a server session that has gone are dropped. Returns the
/// last outcome, the waits asked for, progress after each answer, and how many requests each round
/// queued.
@discardableResult
private func drive(
    _ job: inout UploadJob, _ files: [Data], _ server: UploadServer, rounds: Int = 1000
) -> (outcome: UploadJob.Outcome, waits: [Int], progress: [Double], queued: [Int]) {
    var waits: [Int] = [], progress: [Double] = [], queued: [Int] = []
    for _ in 0..<rounds {
        let steps = job.next()
        guard !steps.isEmpty else { return (job.failure == nil ? .carryOn(wait: 0) : .failed, waits, progress, queued) }
        queued.append(steps.count)
        let sentFor = job.session
        for step in steps {
            var body = Data()
            if case .piece(let index, let offset, let length) = step {
                body = files[index].subdata(in: Int(offset)..<Int(offset + length))
            }
            if case .finish = step { body = try! APIClient.encoder.encode(job.finishBody) }
            let answer = server.reply(to: step, bytes: body)
            guard !job.isStale(step, session: sentFor) else { continue }
            let outcome = job.record(step, answer)
            progress.append(job.progress)
            switch outcome {
            case .carryOn(let wait): if wait > 0 { waits.append(wait) }
            case .finished, .failed: return (outcome, waits, progress, queued)
            }
        }
    }
    return (.carryOn(wait: 0), waits, progress, queued)
}

/// The phone's background session, standing in: keeps what was handed to it, and answers when told.
private final class FakeTransport: UploadTransport, @unchecked Sendable {
    struct Sent {
        var id: Int
        var request: URLRequest
        var file: URL
        var body: Data
        var tag: String
        var wait: Int
        var step: UploadJob.Step { UploadQueue.Tag(tag)!.step }
    }

    let lock = NSLock()
    var next = 1
    var sent: [Sent] = []
    /// Still on their way.
    var live: [Int: String] = [:]
    var cancelled: [Int] = []
    /// Hold `live` answers until `flush()`, as the phone's session takes a moment to list its tasks.
    var holdListing = false
    private var held: [@Sendable ([Int: String]) -> Void] = []

    func upload(_ request: URLRequest, fromFile file: URL, tag: String, wait: Int) -> Int {
        lock.withLock {
            defer { next += 1 }
            sent.append(Sent(id: next, request: request, file: file, body: (try? Data(contentsOf: file)) ?? Data(), tag: tag, wait: wait))
            live[next] = tag
            return next
        }
    }

    func live(_ found: @escaping @Sendable ([Int: String]) -> Void) {
        let now = lock.withLock { () -> [Int: String]? in
            if holdListing { held.append(found); return nil }
            return live
        }
        if let now { found(now) }
    }

    func flush() {
        let (waiting, now) = lock.withLock { () -> ([@Sendable ([Int: String]) -> Void], [Int: String]) in
            defer { held = [] }
            return (held, live)
        }
        waiting.forEach { $0(now) }
    }

    func cancel(_ ids: [Int]) {
        lock.withLock {
            cancelled += ids
            ids.forEach { live[$0] = nil }
        }
    }

    /// The live requests for the job's files, by lane.
    func onTheirWay() -> [UploadJob.Lane] {
        lock.withLock { live.values.compactMap { UploadQueue.Tag($0)?.step.lane } }
    }

    /// The server's answer to request `id` arrives.
    @discardableResult
    func answer(_ id: Int, _ server: UploadServer, queue: UploadQueue) -> Bool {
        let request = lock.withLock { () -> Sent in
            live[id] = nil
            return sent.first { $0.id == id }!
        }
        return queue.completed(id, tag: request.tag, answer: server.reply(to: request.step, bytes: request.body))
    }

    /// Answer every request on its way, oldest first, until none are left. Returns true once finished.
    func answerAll(_ server: UploadServer, queue: UploadQueue, limit: Int = 100) -> Bool {
        for _ in 0..<limit {
            guard let id = lock.withLock({ live.keys.min() }) else { return false }
            if answer(id, server, queue: queue) { return true }
        }
        return false
    }
}

/// An upload's files staged in a folder of their own, as the copy-in leaves them.
private func staged(_ files: [(String, Data)], in store: UploadStore) throws -> UploadJob {
    let folder = try store.makeFolder()
    for (name, data) in files { try data.write(to: folder.url.appending(path: name)) }
    var upload = job(files)
    upload.id = folder.id
    return upload
}

private func tempStore() -> UploadStore {
    UploadStore(root: FileManager.default.temporaryDirectory.appending(path: "upload-test-\(UUID().uuidString)"))
}

private func queue(_ store: UploadStore, _ transport: FakeTransport) -> UploadQueue {
    UploadQueue(store: store, transport: transport, credentials: { (URL(string: "https://delune.test")!, "token") })
}

@Suite struct UploaderTests {
    @Test func sendsEveryFileInPiecesThenFinishes() {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(2500), cover = bytes(300)
        var upload = job([("01 Song.flac", flac), ("cover.jpg", cover)])
        let run = drive(&upload, [flac, cover], server)
        #expect(run.outcome == .finished)
        #expect(server.stored[0] == flac)
        #expect(server.stored[1] == cover)
        #expect(server.pieces.allSatisfy { $0.size <= 1000 }, "no piece is bigger than the server takes")
        #expect(server.calls == ["start", "finish"])
        #expect(run.progress.last == 1)
        #expect(run.progress == run.progress.sorted(), "progress only moves forward")
    }

    @Test func everyFileIsQueuedAtOnce() {
        var upload = job([("01.flac", bytes(500)), ("02.flac", bytes(700)), ("03.flac", bytes(300))])
        #expect(upload.next() == [.start])
        #expect(upload.next(busy: [.start]).isEmpty, "one start at a time")
        _ = upload.record(.start, UploadServer().reply(to: .start, bytes: Data()))
        #expect(upload.next() == [
            .piece(index: 0, offset: 0, length: 500), .piece(index: 1, offset: 0, length: 700),
            .piece(index: 2, offset: 0, length: 300),
        ], "every file goes to the phone at once, each whole when the server takes it")
        #expect(upload.next(busy: [.file(1)]).map(\.lane) == [.file(0), .file(2)], "a lane on its way isn't queued twice")
    }

    @Test func finishWaitsForEveryFile() {
        let server = UploadServer()
        var upload = job([("01.flac", bytes(5)), ("02.flac", bytes(5))])
        _ = upload.record(.start, server.reply(to: .start, bytes: Data()))
        let first = UploadJob.Step.piece(index: 0, offset: 0, length: 5)
        _ = upload.record(first, server.reply(to: first, bytes: bytes(5)))
        #expect(upload.next(busy: [.file(1)]).isEmpty, "not while a file is on its way")
        let second = UploadJob.Step.piece(index: 1, offset: 0, length: 5)
        _ = upload.record(second, server.reply(to: second, bytes: bytes(5)))
        #expect(upload.next() == [.finish])
        #expect(upload.next(busy: [.finish]).isEmpty)
    }

    @Test func aBigFilesPiecesGoOneAfterAnother() {
        let server = UploadServer()
        server.maxChunk = 4000
        let big = bytes(10_000), small = bytes(100)
        var upload = job([("a.flac", big), ("b.flac", small)])
        let run = drive(&upload, [big, small], server)
        #expect(run.outcome == .finished)
        #expect(server.pieces.filter { $0.index == 0 }.map(\.size) == [4000, 4000, 2000])
        #expect(run.queued == [1, 2, 1, 1, 1], "start; both files; then the big one's next pieces; finish")
        #expect(server.stored[0] == big)
    }

    @Test func aDroppedPieceIsSentAgainFromWhereTheServerStopped() {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(3000)
        // The answer to the second piece is lost on the way.
        server.answer = { attempt, _, _ in attempt == 2 ? .status(502, Data()) : nil }
        var upload = job([("a.flac", flac)])
        let run = drive(&upload, [flac], server)
        #expect(run.outcome == .finished)
        #expect(server.stored[0] == flac)
        #expect(run.waits == [1], "a moment's pause before trying again")
    }

    @Test func piecesHalveWhenTheyDropAndGrowBack() {
        let server = UploadServer()
        server.maxChunk = 1000
        server.answer = { attempt, _, _ in attempt == 1 ? .dropped : nil }
        var upload = job([("a.flac", bytes(5000))])
        #expect(drive(&upload, [bytes(5000)], server).outcome == .finished)
        #expect(server.pieces.map(\.size) == [1000, 500, 1000, 1000, 1000, 1000, 500])
    }

    @Test func aConflictCarriesOnFromWhatTheServerHas() {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(1500)
        server.stored[0] = flac.prefix(700)
        var upload = job([("a.flac", flac)])
        #expect(drive(&upload, [flac], server).outcome == .finished)
        #expect(server.stored[0] == flac)
        #expect(server.pieces.first?.offset == 0)
        #expect(server.pieces.dropFirst().first?.offset == 700)
    }

    @Test func aRefusalStops() {
        let server = UploadServer()
        let refusal = ServerError(code: "too-big", message: "That's more than delune takes in one upload (20 GB).")
        server.answer = { _, _, _ in .status(413, try! APIClient.encoder.encode(refusal)) }
        var upload = job([("a.flac", bytes(10)), ("b.flac", bytes(10))])
        #expect(drive(&upload, [bytes(10), bytes(10)], server).outcome == .failed)
        #expect(upload.failure == refusal.message)
        #expect(upload.next().isEmpty)
        #expect(server.pieces.count == 1, "a refusal isn't retried")
        #expect(!server.calls.contains("finish"))
        // Answers still coming for the other files change nothing.
        #expect(upload.record(.piece(index: 1, offset: 0, length: 10), .dropped) == .failed)
    }

    @Test func aConnectionThatKeepsDroppingGivesUpThenTriesAgain() {
        let server = UploadServer()
        server.answer = { _, _, _ in .dropped }
        var upload = job([("a.flac", bytes(10))])
        upload.retries = 3
        let run = drive(&upload, [bytes(10)], server)
        #expect(run.outcome == .failed)
        #expect(upload.failure == UploadJob.keepsDropping)
        #expect(server.pieces.count == 4)
        #expect(run.waits == [1, 2, 4], "longer pauses each time")

        // Try again: carries on from the same place.
        server.answer = { _, _, _ in nil }
        upload.retry()
        #expect(upload.failure == nil)
        #expect(drive(&upload, [bytes(10)], server).outcome == .finished)
    }

    @Test func dropsCountByFile() {
        // A wobbly network drops one piece of each file: no single file keeps dropping.
        let server = UploadServer()
        let files = (0..<6).map { _ in bytes(10) }
        server.answer = { _, index, _ in server.pieces.filter { $0.index == index }.count == 1 ? .dropped : nil }
        var upload = job(files.enumerated().map { ("\($0.offset).flac", $0.element) })
        upload.retries = 2
        #expect(drive(&upload, files, server).outcome == .finished)
    }

    @Test func anEmptyFileIsntSent() {
        let server = UploadServer()
        var upload = job([("empty.flac", Data()), ("b.flac", bytes(5))])
        #expect(drive(&upload, [Data(), bytes(5)], server).outcome == .finished)
        #expect(server.pieces.map(\.index) == [1])
    }

    @Test func aSignedOutTokenAsksToSignInAgain() {
        var upload = job([("a.flac", bytes(10))])
        #expect(upload.record(.start, .status(401, Data())) == .failed)
        #expect(upload.failure == UploadJob.signedOut)
        #expect(upload.needsSignIn)
        upload.retry()
        #expect(!upload.needsSignIn)
        #expect(upload.next() == [.start])
    }

    @Test func resumesFromTheSavedStateAfterARelaunch() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(5000)
        var upload = job([("a.flac", flac)])
        drive(&upload, [flac], server, rounds: 3)
        store.save(upload)

        // The app is closed and opened again.
        var saved = try #require(store.load())
        #expect(saved == upload)
        #expect(saved.session == "s1")
        #expect(saved.received == [2000])
        #expect(drive(&saved, [flac], server).outcome == .finished)
        #expect(server.sessions == 1, "the same upload carries on")
        #expect(server.stored[0] == flac)

        store.save(nil)
        #expect(store.load() == nil)
    }

    @Test func anUploadTheServerForgotStartsOver() {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(5000), cover = bytes(3000)
        var upload = job([("a.flac", flac), ("cover.jpg", cover)])
        drive(&upload, [flac, cover], server, rounds: 3)
        server.restart()
        let gone = try! APIClient.encoder.encode(ServerError(code: "no-upload", message: "That upload has ended."))
        server.answer = { _, _, _ in server.sessions == 1 ? .status(404, gone) : nil }
        #expect(drive(&upload, [flac, cover], server).outcome == .finished)
        #expect(server.sessions == 2)
        #expect(server.stored[0] == flac)
        #expect(server.stored[1] == cover)
    }

    @Test func answersForAnOldSessionAreStale() {
        var upload = job([("a.flac", bytes(10))])
        #expect(!upload.isStale(.start, session: nil))
        upload.session = "s2"
        #expect(upload.isStale(.start, session: nil), "a second start's answer")
        #expect(upload.isStale(.piece(index: 0, offset: 0, length: 10), session: "s1"))
        #expect(!upload.isStale(.piece(index: 0, offset: 0, length: 10), session: "s2"))
        upload.session = nil
        #expect(upload.isStale(.finish, session: "s2"))
    }

    // MARK: The queue, with a stand-in for the phone's session

    @Test func theQueueHandsEveryFileToThePhoneAtOnce() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        let files = [("01.flac", bytes(400)), ("02.flac", bytes(600)), ("cover.jpg", bytes(50))]
        let upload = try staged(files, in: store)
        let uploads = queue(store, transport)
        uploads.begin(upload)
        #expect(transport.sent.map(\.step) == [.start])
        #expect(transport.sent[0].request.value(forHTTPHeaderField: "Authorization") == "Bearer token")

        transport.answer(1, server, queue: uploads)
        #expect(Set(transport.onTheirWay()) == [.file(0), .file(1), .file(2)], "all three at once")
        let folder = store.folder(upload.id)
        for sent in transport.sent.dropFirst() {
            guard case .piece(let index, _, _) = sent.step else { continue }
            #expect(sent.file == folder.appending(path: files[index].0), "a whole file goes from its staged copy")
            #expect(sent.request.url?.path == "/api/v1/uploads/sessions/s1/files/\(index)")
        }
        // Saved with every answer, so a relaunch picks it up.
        #expect(store.load()?.session == "s1")

        #expect(transport.answerAll(server, queue: uploads))
        #expect(transport.sent.last?.step == .finish)
        #expect(server.stored[1] == files[1].1)
        #expect(store.load() == nil)
        #expect(!FileManager.default.fileExists(atPath: folder.path), "the staged copies go once it's in")
    }

    @Test func aBigFileIsCutIntoPiecesOfItsOwn() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        server.maxChunk = 1000
        let big = bytes(2500)
        let uploads = queue(store, transport)
        uploads.begin(try staged([("a.flac", big)], in: store))
        #expect(transport.answerAll(server, queue: uploads))
        let pieces = transport.sent.filter { if case .piece = $0.step { true } else { false } }
        #expect(pieces.map(\.body.count) == [1000, 1000, 500])
        #expect(pieces.allSatisfy { $0.file.lastPathComponent == ".piece-0" })
        #expect(server.stored[0] == big)
    }

    @Test func progressCountsWhatIsOnItsWay() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        let uploads = queue(store, transport)
        let seen = Seen()
        uploads.onChange = { _, progress, _ in seen.add(progress) }
        uploads.begin(try staged([("a.flac", bytes(1000)), ("b.flac", bytes(1000))], in: store))
        transport.answer(1, server, queue: uploads)
        uploads.sent(2, bytes: 500)
        uploads.sent(3, bytes: 500)
        #expect(seen.last == 0.5)
        uploads.sent(99, bytes: 1000)
        #expect(seen.last == 0.5, "a request that isn't this upload's counts for nothing")
    }

    @Test func aRelaunchMatchesTheRequestsThePhoneKept() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        let files = [("01.flac", bytes(400)), ("02.flac", bytes(600)), ("03.flac", bytes(60))]
        let first = queue(store, transport)
        first.begin(try staged(files, in: store))
        transport.answer(1, server, queue: first)
        transport.answer(2, server, queue: first)  // 01 is in.
        // An old build's request, with a tag this one can't read.
        transport.live[90] = "old"

        // The app is closed; the phone keeps sending. It's relaunched for an answer, which can come
        // before the session has listed its requests.
        transport.holdListing = true
        let relaunched = queue(store, transport)
        relaunched.resume()
        let sentBefore = transport.sent.count
        transport.answer(3, server, queue: relaunched)  // 02 is in.
        #expect(transport.sent.count == sentBefore, "nothing is queued before the phone's requests are known")
        transport.holdListing = false
        transport.flush()
        #expect(transport.cancelled == [90])
        #expect(transport.onTheirWay() == [.file(2)], "03 is still on its way: not sent twice")
        #expect(transport.sent.count == sentBefore)

        #expect(transport.answerAll(server, queue: relaunched))
        #expect(server.calls == ["start", "finish"])
        #expect(server.pieces.map(\.index).sorted() == [0, 1, 2], "each file went up once")
    }

    @Test func aRelaunchQueuesWhatThePhoneLost() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        let first = queue(store, transport)
        first.begin(try staged([("01.flac", bytes(10)), ("02.flac", bytes(10))], in: store))
        transport.answer(1, server, queue: first)
        // The phone dropped what was on its way (the app was force-quit, which cancels it).
        transport.cancel(Array(transport.live.keys))

        let relaunched = queue(store, transport)
        relaunched.resume()
        #expect(Set(transport.onTheirWay()) == [.file(0), .file(1)])
        #expect(transport.answerAll(server, queue: relaunched))
        #expect(server.sessions == 1)
    }

    @Test func stoppingCancelsOnlyThatUpload() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        let uploads = queue(store, transport)
        uploads.begin(try staged([("01.flac", bytes(10))], in: store))
        transport.answer(1, server, queue: uploads)
        #expect(uploads.cancel() == "s1")
        #expect(transport.live.isEmpty)
        #expect(store.load() == nil)
        // A late answer for it changes nothing.
        #expect(!transport.answer(2, server, queue: uploads))
    }

    @Test func retryingStartsEveryLaneAgain() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        let transport = FakeTransport(), server = UploadServer()
        let uploads = queue(store, transport)
        uploads.begin(try staged([("01.flac", bytes(10)), ("02.flac", bytes(10))], in: store))
        transport.answer(1, server, queue: uploads)
        let refusal = try APIClient.encoder.encode(ServerError(code: "x", message: "No."))
        #expect(!uploads.completed(2, tag: transport.sent[1].tag, answer: .status(403, refusal)))
        #expect(uploads.current?.failure != nil)
        uploads.retry()
        #expect(transport.cancelled.contains(3), "what was still on its way starts over")
        #expect(Set(transport.onTheirWay()) == [.file(0), .file(1)])
        #expect(transport.answerAll(server, queue: uploads))
    }

    @Test func cleaningKeepsOnlyTheCurrentUpload() throws {
        let root = FileManager.default.temporaryDirectory.appending(path: "upload-test-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let store = UploadStore(root: root)
        let keep = try store.makeFolder(), old = try store.makeFolder()
        store.clean(keeping: keep.id)
        #expect(FileManager.default.fileExists(atPath: keep.url.path))
        #expect(!FileManager.default.fileExists(atPath: old.url.path))
    }

    #if canImport(UIKit)
    @Test func onlyLosslessMusicIsPicked() {
        for name in ["01 Song.flac", "Album.zip", "cover.JPG", "track.wav", "a.aiff", "b.m4a"] {
            #expect(AddMusicModel.keeps(name), "\(name)")
        }
        for name in ["01 Song.mp3", "a.ogg", "b.opus", "notes.txt", "._01 Song.flac", ".DS_Store"] {
            #expect(!AddMusicModel.keeps(name), "\(name)")
        }
    }
    #endif
}

private final class Seen: @unchecked Sendable {
    private let lock = NSLock()
    private var values: [Double] = []
    func add(_ value: Double) { lock.withLock { values.append(value) } }
    var last: Double? { lock.withLock { values.last } }
}

/// What can go wrong with one request on its way, as the phone sees it.
enum UploadFault: String, CaseIterable, Sendable {
    case dropped, serverError, badGateway, unavailable, timedOut, interrupted, busy, badChecksum

    var answer: UploadJob.Answer {
        let said = { (code: String) in try! APIClient.encoder.encode(ServerError(code: code, message: code)) }
        switch self {
        case .dropped: return .dropped
        case .serverError: return .status(500, Data())
        case .badGateway: return .status(502, Data())
        case .unavailable: return .status(503, Data())
        case .timedOut: return .status(504, Data())
        // The server keeps what arrived of a piece cut off, and says it was cut off.
        case .interrupted: return .status(400, said("interrupted"))
        case .busy: return .status(409, said("busy"))
        case .badChecksum: return .status(422, said("bad-checksum"))
        }
    }
}

/// Every fault, at several points of uploads of several shapes: the upload always ends whole on
/// the server, made into one download, and never looks done before the server says it has it all.
@Suite struct UploadFaultTests {
    static let shapes: [[Int]] = [[3000], [500, 2500, 0], [1000], [10, 10, 10, 10]]

    private func check(_ fault: UploadFault, at attempt: Int, shape: [Int]) {
        let server = UploadServer()
        server.maxChunk = 1000
        let files = shape.map { bytes($0) }
        server.answer = { n, _, _ in n == attempt ? fault.answer : nil }
        var upload = job(files.enumerated().map { ("\($0.offset + 1).flac", $0.element) })
        let run = drive(&upload, files, server)
        let label = "\(fault) at piece \(attempt), files \(shape)"
        #expect(run.outcome == .finished, "\(label)")
        for (index, file) in files.enumerated() where !file.isEmpty {
            #expect(server.stored[index] == file, "\(label): file \(index) whole")
        }
        #expect(server.made.count == 1, "\(label): one download")
        #expect(run.progress.dropLast().allSatisfy { $0 < 1 }, "\(label): not done before the server says so")
        #expect(run.progress.last == 1, "\(label)")
    }

    @Test(arguments: UploadFault.allCases, [1, 2, 3])
    func aFaultOnAPieceIsGotOver(_ fault: UploadFault, attempt: Int) {
        for shape in Self.shapes { check(fault, at: attempt, shape: shape) }
    }

    @Test(arguments: UploadFault.allCases)
    func aFaultOnTheFinishIsGotOver(_ fault: UploadFault) {
        let server = UploadServer()
        let flac = bytes(2000)
        server.finishAnswer = { n in n == 1 ? fault.answer : nil }
        var upload = job([("01.flac", flac)])
        let run = drive(&upload, [flac], server)
        #expect(run.outcome == .finished, "\(fault)")
        #expect(server.made.count == 1)
        #expect(server.sessions == 1, "\(fault): the same upload, not a second")
        #expect(run.progress.dropLast().allSatisfy { $0 < 1 })
    }

    /// The finish went through, and its answer was lost: delune answers the finish sent again with
    /// the same download.
    @Test func aFinishWhoseAnswerWasLostIsTheSameUpload() {
        let server = UploadServer()
        let flac = bytes(2000)
        server.finishAnswer = { n in
            guard n == 1 else { return nil }
            server.made.append(server.session)
            return .dropped
        }
        var upload = job([("01.flac", flac)])
        #expect(drive(&upload, [flac], server).outcome == .finished)
        #expect(server.made == ["s1"])
        #expect(server.calls == ["start", "finish", "finish"])
    }

    /// The server is missing some of a file it said it had: the finish is refused with what's
    /// there, the rest goes up, and only then is it done.
    @Test(arguments: [0, 1, 999, 1999])
    func aPartialUploadIsNeverDone(_ kept: Int) {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(2000), cover = bytes(300)
        var upload = job([("01.flac", flac), ("cover.jpg", cover)])
        server.finishAnswer = { n in
            if n == 1 { server.stored[0] = flac.prefix(kept) }
            return nil
        }
        let run = drive(&upload, [flac, cover], server)
        #expect(run.outcome == .finished)
        #expect(server.stored[0] == flac, "the missing part went up again")
        #expect(server.calls.filter { $0 == "finish" }.count == 2)
        #expect(run.progress.dropLast().allSatisfy { $0 < 1 })
    }

    @Test func finishSaysEachFilesSize() throws {
        var upload = job([("01.flac", bytes(5)), ("empty.flac", Data()), ("cover.jpg", bytes(7))])
        upload.details.title = "Glass Hours"
        #expect(upload.finishBody.sizes == [5, 0, 7])
        #expect(upload.finishBody.title == "Glass Hours")
        let sent = try APIClient.decoder.decode(FinishUpload.self, from: APIClient.encoder.encode(upload.finishBody))
        #expect(sent.sizes == [5, 0, 7])
    }

    /// The server has more of a file than the file holds: what it has isn't this file, so the
    /// upload starts over.
    @Test func aServerWithMoreThanTheFileStartsOver() {
        let server = UploadServer()
        let flac = bytes(100)
        server.answer = { n, _, _ in
            n == 1 ? .status(409, try! APIClient.encoder.encode(UploadReceived(received: 5000))) : nil
        }
        var upload = job([("01.flac", flac)])
        #expect(drive(&upload, [flac], server).outcome == .finished)
        #expect(server.sessions == 2)
        #expect(server.stored[0] == flac)
    }

    /// Everything sent, the finish never answered: it isn't done, and in the end says so.
    @Test func everyByteSentIsNotDone() {
        let server = UploadServer()
        server.finishAnswer = { _ in .dropped }
        var upload = job([("01.flac", bytes(100))])
        upload.retries = 3
        let run = drive(&upload, [bytes(100)], server)
        #expect(run.outcome == .failed)
        #expect(upload.failure == UploadJob.keepsDropping)
        #expect(run.progress.allSatisfy { $0 < 1 })
        #expect(upload.progress < 1)
    }

    /// Refusals stop the upload with the server's words, and never look done.
    @Test(arguments: [(403, "not-allowed"), (413, "too-big"), (400, "upload-failed")])
    func aRefusalIsNotDone(_ status: Int, _ code: String) {
        let refusal = try! APIClient.encoder.encode(ServerError(code: code, message: "No."))
        for step in [UploadJob.Step.start, .piece(index: 0, offset: 0, length: 10), .finish] {
            let server = UploadServer()
            var upload = job([("01.flac", bytes(10))])
            switch step {
            case .start:
                #expect(upload.record(.start, .status(status, refusal)) == .failed)
            case .piece:
                server.answer = { _, _, _ in .status(status, refusal) }
                #expect(drive(&upload, [bytes(10)], server).outcome == .failed)
            case .finish:
                server.finishAnswer = { _ in .status(status, refusal) }
                #expect(drive(&upload, [bytes(10)], server).outcome == .failed)
            }
            #expect(upload.failure == "No.", "\(status) on \(step)")
            #expect(upload.progress < 1)
            #expect(server.made.isEmpty)
        }
    }

    /// A job saved by an older build, without the newer fields, still reads.
    @Test func anUploadSavedByAnOlderBuildStillReads() throws {
        let old = #"{"id":"a","title":"Glass Hours","files":[{"name":"01.flac","size":5}],"details":{"follow":false},"maxChunk":1000,"received":[2],"piece":1000,"failures":[],"needsSignIn":false,"minPiece":100,"retries":8,"session":"s1"}"#
        let job = try JSONDecoder().decode(UploadJob.self, from: Data(old.utf8))
        #expect(job.session == "s1")
        #expect(job.progress < 1)
        #expect(job.next() == [.piece(index: 0, offset: 2, length: 3)])
    }

    #if canImport(CryptoKit)
    /// Every piece says its checksum, so one damaged on the way is let go and sent again.
    @Test func everyPieceSaysItsChecksum() throws {
        let store = tempStore()
        defer { try? FileManager.default.removeItem(at: store.root) }
        var upload = try staged([("01.flac", bytes(2500)), ("cover.jpg", bytes(10))], in: store)
        upload.session = "s1"
        upload.maxChunk = 1000
        upload.piece = 1000
        upload.received = [0, 0]
        let api = APIClient(base: URL(string: "https://delune.test")!, token: "token")
        for step in [UploadJob.Step.piece(index: 0, offset: 1000, length: 1000), .piece(index: 1, offset: 0, length: 10)] {
            let (request, body) = try UploadQueue.request(for: step, of: upload, api: api, store: store)
            let data = try Data(contentsOf: body)
            let expected = "sha-256=:\(Data(SHA256.hash(data: data)).base64EncodedString()):"
            #expect(request.value(forHTTPHeaderField: "Content-Digest") == expected)
        }
    }
    #endif
}
