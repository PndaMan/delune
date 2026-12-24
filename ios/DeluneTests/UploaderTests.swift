import Foundation
import Testing

@testable import Delune

/// A server that takes uploads the way delune does. `answer` can script a piece's reply (nil: store it).
private final class UploadServer {
    var sessions = 0
    var stored: [Int: Data] = [:]
    var calls: [String] = []
    var pieces: [(index: Int, offset: Int64, size: Int)] = []
    var maxChunk: Int64 = 64 << 20
    var answer: (_ attempt: Int, _ index: Int, _ offset: Int64) -> UploadJob.Answer? = { _, _, _ in nil }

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
    job.piece = 1000
    job.minPiece = 100
    return job
}

/// Answer every step until the job finishes or fails, as the background session would. Returns the
/// last outcome, the waits asked for, and progress after each answer.
@discardableResult
private func drive(
    _ job: inout UploadJob, _ files: [Data], _ server: UploadServer, background: Bool = false, steps: Int = 1000
) -> (outcome: UploadJob.Outcome, waits: [Int], progress: [Double]) {
    var waits: [Int] = [], progress: [Double] = []
    for _ in 0..<steps {
        guard let step = job.next(background: background) else { return (.failed, waits, progress) }
        var body = Data()
        if case .piece(let index, let offset, let length) = step {
            body = files[index].subdata(in: Int(offset)..<Int(offset + length))
        }
        let outcome = job.record(step, server.reply(to: step, bytes: body), seconds: 1)
        progress.append(job.progress)
        switch outcome {
        case .carryOn(let wait): if wait > 0 { waits.append(wait) }
        case .finished, .failed: return (outcome, waits, progress)
        }
    }
    return (.carryOn(wait: 0), waits, progress)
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

    @Test func aDroppedPieceIsSentAgainFromWhereTheServerStopped() {
        let server = UploadServer()
        let flac = bytes(3000)
        // The answer to the second piece is lost on the way.
        server.answer = { attempt, _, _ in attempt == 2 ? .status(502, Data()) : nil }
        var upload = job([("a.flac", flac)])
        let run = drive(&upload, [flac], server)
        #expect(run.outcome == .finished)
        #expect(server.stored[0] == flac)
        #expect(run.waits == [1], "a moment's pause before trying again")
    }

    @Test func aConflictCarriesOnFromWhatTheServerHas() {
        let server = UploadServer()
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
        var upload = job([("a.flac", bytes(10))])
        #expect(drive(&upload, [bytes(10)], server).outcome == .failed)
        #expect(upload.failure == refusal.message)
        #expect(upload.next() == nil)
        #expect(server.pieces.count == 1, "a refusal isn't retried")
        #expect(!server.calls.contains("finish"))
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

    @Test func anEmptyFileStillGoesUpOnce() {
        let server = UploadServer()
        var upload = job([("empty.flac", Data()), ("b.flac", bytes(5))])
        #expect(drive(&upload, [Data(), bytes(5)], server).outcome == .finished)
        #expect(server.pieces.map(\.index) == [0, 1])
    }

    @Test func inTheBackgroundPiecesAreAsBigAsTheServerTakes() {
        let server = UploadServer()
        server.maxChunk = 4000
        let flac = bytes(10_000)
        var upload = job([("a.flac", flac)])
        #expect(drive(&upload, [flac], server, background: true).outcome == .finished)
        #expect(server.pieces.map(\.size) == [4000, 4000, 2000])
    }

    @Test func piecesGrowOnAFastConnection() {
        let server = UploadServer()
        var upload = job([("a.flac", bytes(100_000))])
        upload.pieceSeconds = 10
        _ = upload.record(.start, server.reply(to: .start, bytes: Data()))
        let first = upload.next()
        guard case .piece(_, _, let length) = first else { Issue.record("no piece"); return }
        _ = upload.record(first!, server.reply(to: first!, bytes: bytes(Int(length))), seconds: 1)
        #expect(upload.piece == 10_000, "1000 bytes a second, ten seconds' worth")
    }

    @Test func aSignedOutTokenAsksToSignInAgain() {
        var upload = job([("a.flac", bytes(10))])
        #expect(upload.record(.start, .status(401, Data())) == .failed)
        #expect(upload.failure == UploadJob.signedOut)
        #expect(upload.needsSignIn)
        upload.retry()
        #expect(!upload.needsSignIn)
        #expect(upload.next() == .start)
    }

    @Test func resumesFromTheSavedStateAfterARelaunch() throws {
        let root = FileManager.default.temporaryDirectory.appending(path: "upload-test-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let store = UploadStore(root: root)
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(5000)
        var upload = job([("a.flac", flac)])
        drive(&upload, [flac], server, steps: 3)
        store.save(upload)

        // The app is closed and opened again.
        var saved = try #require(store.load())
        #expect(saved == upload)
        #expect(saved.session == "s1")
        #expect(saved.offset == 2000)
        #expect(drive(&saved, [flac], server).outcome == .finished)
        #expect(server.sessions == 1, "the same upload carries on")
        #expect(server.stored[0] == flac)

        store.save(nil)
        #expect(store.load() == nil)
    }

    @Test func anUploadTheServerForgotStartsOver() {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(5000)
        var upload = job([("a.flac", flac)])
        drive(&upload, [flac], server, steps: 3)
        server.restart()
        server.answer = { attempt, _, _ in
            attempt == 3 ? .status(404, try! APIClient.encoder.encode(ServerError(code: "no-upload", message: "That upload has ended."))) : nil
        }
        #expect(drive(&upload, [flac], server).outcome == .finished)
        #expect(server.sessions == 2)
        #expect(server.stored[0] == flac)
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
