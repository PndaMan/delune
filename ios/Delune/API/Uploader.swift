import Foundation

/// `POST /api/v1/uploads/sessions`: where to send pieces, and how big one may be.
struct UploadSession: Codable, Sendable, Equatable {
    var id: String
    var maxChunk: Int64
}

/// How much of a file the server has.
struct UploadReceived: Codable, Sendable, Equatable {
    var received: Int64
}

/// `POST /api/v1/uploads/sessions/{id}/finish`. Without a title and artist the server names the
/// upload from the files' tags.
struct FinishUpload: Codable, Sendable, Equatable {
    var title: String? = nil
    var artist: String? = nil
    var follow: Bool = false
}

/// One file to send: its name and a way to read a piece of it.
struct UploadSource: Sendable {
    var name: String
    var size: Int64
    var read: @Sendable (_ offset: Int64, _ length: Int) throws -> Data

    /// A file on this phone. It's read a piece at a time, never all at once.
    static func file(_ url: URL, name: String? = nil) throws -> UploadSource {
        let size = (try url.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) ?? 0
        return UploadSource(name: name ?? url.lastPathComponent, size: size) { offset, length in
            let handle = try FileHandle(forReadingFrom: url)
            defer { try? handle.close() }
            try handle.seek(toOffset: UInt64(offset))
            return try handle.read(upToCount: length) ?? Data()
        }
    }

    static func bytes(_ name: String, _ data: Data) -> UploadSource {
        UploadSource(name: name, size: Int64(data.count)) { offset, length in
            let start = Int(offset)
            return data.subdata(in: start..<min(data.count, start + length))
        }
    }
}

/// Sends music to delune the way the web does: a session, each file in pieces, then finish.
/// Proxies in front of delune refuse big requests (Cloudflare stops at 100 MB) and cut off slow
/// ones, so pieces stay small and a piece that fails is sent again from where the server says it
/// stopped.
struct Uploader: Sendable {
    let api: any DeluneAPI
    var firstPiece: Int64 = 8 << 20
    var minPiece: Int64 = 1 << 20
    /// Each piece aims to take about this long.
    var pieceSeconds: Double = 10
    var retries = 8
    var pause: @Sendable (Duration) async throws -> Void = { try await Task.sleep(for: $0) }

    enum Failure: Error, LocalizedError, Equatable {
        case refused(String)
        case keepsDropping

        var errorDescription: String? {
            switch self {
            case .refused(let message): message
            case .keepsDropping: "The connection keeps dropping. Try again."
            }
        }
    }

    /// Sends `files` and returns the download they became. `progress` gets the share sent, 0 to 1.
    func send(
        _ files: [UploadSource], details: FinishUpload = FinishUpload(),
        progress: @escaping @Sendable (Double) -> Void = { _ in }
    ) async throws -> DownloadJob {
        let session: UploadSession = try await api.send("POST", "/uploads/sessions")
        do {
            try await sendFiles(files, session: session, progress: progress)
            progress(1)
            return try await api.send("POST", "/uploads/sessions/\(session.id.pathEscaped)/finish", body: details)
        } catch {
            // Leave nothing half-sent on the server. Best effort: it forgets idle sessions anyway.
            let api = self.api
            Task.detached { try? await api.call("DELETE", "/uploads/sessions/\(session.id.pathEscaped)") }
            throw error
        }
    }

    private func sendFiles(
        _ files: [UploadSource], session: UploadSession, progress: @escaping @Sendable (Double) -> Void
    ) async throws {
        let total = max(1, files.reduce(Int64(0)) { $0 + $1.size })
        let maxPiece = max(minPiece, session.maxChunk)
        var piece = min(firstPiece, maxPiece)
        var done: Int64 = 0
        for (index, file) in files.enumerated() {
            var offset: Int64 = 0
            var failures = 0
            // An empty file still goes up once, so the server knows of it.
            repeat {
                try Task.checkCancellation()
                let length = Int(min(piece, file.size - offset))
                let bytes = try file.read(offset, length)
                let path = "/uploads/sessions/\(session.id.pathEscaped)/files/\(index)"
                let query = [URLQueryItem(name: "name", value: file.name), URLQueryItem(name: "offset", value: String(offset))]
                let started = ContinuousClock.now
                var answer: (status: Int, data: Data)? = nil
                do {
                    answer = try await api.sendPiece(path, query: query, bytes: bytes)
                } catch let error as APIError where error == .unauthorized || error == .cancelled {
                    throw error
                } catch is CancellationError {
                    throw CancellationError()
                } catch {
                    answer = nil  // Dropped: try again below.
                }
                if let answer, answer.status == 200 || answer.status == 409,
                   let received = try? APIClient.decoder.decode(UploadReceived.self, from: answer.data) {
                    // 409: the server has a different amount than we thought; carry on from there.
                    if answer.status == 200 {
                        let elapsed = max(0.2, Self.seconds(ContinuousClock.now - started))
                        let perSecond = Double(length) / elapsed
                        piece = max(minPiece, min(maxPiece, Int64(perSecond * pieceSeconds)))
                        failures = 0
                    }
                    done += received.received - offset
                    offset = received.received
                    progress(Double(done) / Double(total))
                    if file.size == 0 { break }
                    continue
                }
                if let answer, [400, 401, 403, 404, 413].contains(answer.status) {
                    if answer.status == 401 { throw APIError.unauthorized }
                    let message = APIClient.failure(status: answer.status, data: answer.data).localizedDescription
                    throw Failure.refused(message)
                }
                // A dropped connection, a proxy's error, a timeout, or the last try still arriving:
                // smaller pieces, and again after a moment.
                failures += 1
                if failures > retries { throw Failure.keepsDropping }
                piece = max(minPiece, piece / 2)
                try await pause(.seconds(min(30, 1 << min(failures - 1, 5))))
            } while offset < file.size
        }
    }

    private static func seconds(_ duration: Duration) -> Double {
        let parts = duration.components
        return Double(parts.seconds) + Double(parts.attoseconds) / 1e18
    }
}
