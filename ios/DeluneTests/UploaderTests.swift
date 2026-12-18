import Foundation
import Testing

@testable import Delune

/// A server that takes uploads, with pieces answered by `answer` (the default stores them).
private final class UploadServer: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "https://music.example")!
    let token: String? = "t"
    private let lock = NSLock()
    private var stored: [Int: Data] = [:]
    private(set) var calls: [String] = []
    private(set) var pieces: [(index: Int, offset: Int64, size: Int)] = []
    var maxChunk: Int64 = 64 << 20
    /// Return nil to store the piece as a real server would.
    var answer: (_ attempt: Int, _ index: Int, _ offset: Int64, _ bytes: Data) -> (Int, Data)? = { _, _, _, _ in nil }

    func file(_ index: Int) -> Data { lock.withLock { stored[index] ?? Data() } }

    func exchange(_ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool) async throws
        -> (status: Int, data: Data)
    {
        lock.withLock { calls.append("\(method) \(path)") }
        switch (method, path) {
        case ("POST", "/uploads/sessions"):
            return (200, try APIClient.encoder.encode(UploadSession(id: "s1", maxChunk: maxChunk)))
        case ("POST", "/uploads/sessions/s1/finish"):
            return (200, try APIClient.encoder.encode(DemoFixtures.downloads[0]))
        case ("DELETE", "/uploads/sessions/s1"):
            return (204, Data())
        default:
            throw APIError.server(status: 404, code: "http", message: "")
        }
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }

    func sendPiece(_ path: String, query: [URLQueryItem], bytes: Data) async throws -> (status: Int, data: Data) {
        let index = Int(path.split(separator: "/").last!)!
        let offset = Int64(query.first { $0.name == "offset" }!.value!)!
        #expect(query.first { $0.name == "name" }?.value?.isEmpty == false)
        let attempt = lock.withLock {
            pieces.append((index, offset, bytes.count))
            return pieces.count
        }
        if let scripted = answer(attempt, index, offset, bytes) { return scripted }
        return lock.withLock {
            var file = stored[index] ?? Data()
            guard Int64(file.count) == offset else {
                return (409, try! APIClient.encoder.encode(UploadReceived(received: Int64(file.count))))
            }
            file.append(bytes)
            stored[index] = file
            return (200, try! APIClient.encoder.encode(UploadReceived(received: Int64(file.count))))
        }
    }
}

private func bytes(_ count: Int) -> Data { Data((0..<count).map { UInt8($0 % 251) }) }

private func uploader(_ server: UploadServer) -> Uploader {
    var uploader = Uploader(api: server)
    uploader.firstPiece = 1000
    uploader.minPiece = 100
    uploader.pause = { _ in }
    return uploader
}

@Suite struct UploaderTests {
    @Test func sendsEveryFileInPiecesThenFinishes() async throws {
        let server = UploadServer()
        server.maxChunk = 1000
        let flac = bytes(2500), cover = bytes(300)
        let shares = Shares()
        let job = try await uploader(server).send([.bytes("01 Song.flac", flac), .bytes("cover.jpg", cover)]) {
            shares.add($0)
        }
        #expect(job.id == DemoFixtures.downloads[0].id)
        #expect(server.file(0) == flac)
        #expect(server.file(1) == cover)
        #expect(server.pieces.allSatisfy { $0.size <= 1000 }, "no piece is bigger than the server takes")
        #expect(server.calls == ["POST /uploads/sessions", "POST /uploads/sessions/s1/finish"])
        #expect(shares.values.last == 1)
        #expect(shares.values == shares.values.sorted(), "progress only moves forward")
    }

    @Test func aDroppedPieceIsSentAgainFromWhereTheServerStopped() async throws {
        let server = UploadServer()
        let flac = bytes(3000)
        // The answer to the second piece is lost on the way.
        server.answer = { attempt, _, _, _ in attempt == 2 ? (502, Data()) : nil }
        _ = try await uploader(server).send([.bytes("a.flac", flac)])
        #expect(server.file(0) == flac)
        #expect(server.pieces.count >= 3)
    }

    @Test func aConflictCarriesOnFromWhatTheServerHas() async throws {
        let server = UploadServer()
        let flac = bytes(1500)
        // The server already has 700 bytes from an earlier try.
        _ = try await server.sendPiece("/uploads/sessions/s1/files/0", query: [
            URLQueryItem(name: "name", value: "a.flac"), URLQueryItem(name: "offset", value: "0"),
        ], bytes: flac.prefix(700))
        let uploader = uploader(server)
        _ = try await uploader.send([.bytes("a.flac", flac)])
        #expect(server.file(0) == flac)
    }

    @Test func aRefusalStopsAndLeavesNothingBehind() async throws {
        let server = UploadServer()
        server.answer = { _, _, _, _ in
            (413, try! APIClient.encoder.encode(ServerError(code: "too-big", message: "That's more than delune takes in one upload (20 GB).")))
        }
        await #expect(throws: Uploader.Failure.refused("That's more than delune takes in one upload (20 GB).")) {
            _ = try await uploader(server).send([.bytes("a.flac", bytes(10))])
        }
        #expect(server.pieces.count == 1, "a refusal isn't retried")
        // The session is abandoned in the background.
        for _ in 0..<50 where !server.calls.contains("DELETE /uploads/sessions/s1") {
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(server.calls.contains("DELETE /uploads/sessions/s1"))
        #expect(!server.calls.contains("POST /uploads/sessions/s1/finish"))
    }

    @Test func aConnectionThatKeepsDroppingGivesUp() async throws {
        let server = UploadServer()
        server.answer = { _, _, _, _ in (0, Data()) }
        var uploader = uploader(server)
        uploader.retries = 3
        await #expect(throws: Uploader.Failure.keepsDropping) {
            _ = try await uploader.send([.bytes("a.flac", bytes(10))])
        }
        #expect(server.pieces.count == 4)
    }

    @Test func anEmptyFileStillGoesUpOnce() async throws {
        let server = UploadServer()
        _ = try await uploader(server).send([.bytes("empty.flac", Data()), .bytes("b.flac", bytes(5))])
        #expect(server.pieces.map(\.index) == [0, 1])
    }

    @Test func onlyLosslessMusicIsPicked() {
        for name in ["01 Song.flac", "Album.zip", "cover.JPG", "track.wav", "a.aiff", "b.m4a"] {
            #expect(AddMusicModel.keeps(name), "\(name)")
        }
        for name in ["01 Song.mp3", "a.ogg", "b.opus", "notes.txt", "._01 Song.flac", ".DS_Store"] {
            #expect(!AddMusicModel.keeps(name), "\(name)")
        }
    }
}

private final class Shares: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: [Double] = []
    var values: [Double] { lock.withLock { stored } }
    func add(_ value: Double) { lock.withLock { stored.append(value) } }
}
