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

/// Music going up the way the web sends it: a session, each file in pieces, then finish. Proxies in
/// front of delune refuse big requests (Cloudflare stops at 100 MB) and cut off slow ones, so pieces
/// stay small and a piece that fails is sent again from where the server says it stopped.
///
/// This is only the bookkeeping: what to send next and what an answer means. It's saved after every
/// answer, so an upload carries on after the app is suspended, closed or relaunched.
struct UploadJob: Codable, Sendable, Equatable {
    struct File: Codable, Sendable, Equatable {
        /// The name it goes up as, and its name in the job's folder.
        var name: String
        var size: Int64
    }

    enum Step: Codable, Sendable, Equatable {
        case start
        case piece(index: Int, offset: Int64, length: Int64)
        case finish
    }

    enum Answer: Sendable, Equatable {
        /// No answer: the connection dropped or timed out.
        case dropped
        case status(Int, Data)
    }

    enum Outcome: Sendable, Equatable {
        /// Send `next()` again, after `wait` seconds when something went wrong.
        case carryOn(wait: Int)
        case finished
        case failed
    }

    static let keepsDropping = "Connection lost"
    static let signedOut = "Sign in to continue."

    /// Names the job's folder.
    var id: String = UUID().uuidString
    var title: String
    var files: [File]
    var details = FinishUpload()

    var session: String? = nil
    var maxChunk: Int64 = 64 << 20
    /// Where the next piece starts.
    var file = 0
    var offset: Int64 = 0
    var piece: Int64 = 8 << 20
    var failures = 0
    var failure: String? = nil
    /// The failure was a refused token: sign in again before trying again.
    var needsSignIn = false

    var minPiece: Int64 = 1 << 20
    /// Each piece aims to take about this long.
    var pieceSeconds: Double = 10
    var retries = 8

    var total: Int64 { files.reduce(0) { $0 + $1.size } }
    var sent: Int64 { files.prefix(min(file, files.count)).reduce(0) { $0 + $1.size } + offset }
    var progress: Double { total == 0 ? (file >= files.count ? 1 : 0) : min(1, Double(sent) / Double(total)) }

    /// What to send next; nil once it has failed. In the background each piece is as big as the
    /// server takes, since the phone wakes the app between pieces.
    func next(background: Bool = false) -> Step? {
        guard failure == nil else { return nil }
        guard session != nil else { return .start }
        guard file < files.count else { return .finish }
        let size = background ? maxPiece : piece
        return .piece(index: file, offset: offset, length: min(size, files[file].size - offset))
    }

    private var maxPiece: Int64 { max(minPiece, maxChunk) }

    /// Take the server's answer to `step`. `seconds` is how long a piece took, when known.
    mutating func record(_ step: Step, _ answer: Answer, seconds: Double? = nil) -> Outcome {
        guard failure == nil else { return .failed }
        let status: Int, data: Data
        switch answer {
        case .dropped: return dropped()
        case .status(let s, let d): (status, data) = (s, d)
        }
        if status == 401 {
            failure = Self.signedOut
            needsSignIn = true
            return .failed
        }
        switch step {
        case .start:
            guard status == 200, let started = try? APIClient.decoder.decode(UploadSession.self, from: data) else {
                return refusedOrDropped(status, data)
            }
            session = started.id
            maxChunk = started.maxChunk
            piece = min(piece, maxPiece)
            (file, offset) = (0, 0)
            return .carryOn(wait: 0)

        case .piece(let index, _, let length):
            guard index == file else { return .carryOn(wait: 0) }  // An answer we've moved past.
            if status == 200 || status == 409, let received = try? APIClient.decoder.decode(UploadReceived.self, from: data) {
                // 409: the server has a different amount than we thought; carry on from there.
                if status == 200 {
                    if let seconds, length > 0 {
                        let perSecond = Double(length) / max(0.2, seconds)
                        piece = max(minPiece, min(maxPiece, Int64(perSecond * pieceSeconds)))
                    }
                    failures = 0
                }
                offset = received.received
                if offset >= files[index].size {
                    (file, offset) = (index + 1, 0)
                }
                return .carryOn(wait: 0)
            }
            if status == 404 { return sessionGone() }
            return refusedOrDropped(status, data)

        case .finish:
            if status == 200 { return .finished }
            if status == 404 { return sessionGone() }
            return refusedOrDropped(status, data)
        }
    }

    /// Try again from where the server stopped.
    mutating func retry() {
        failure = nil
        needsSignIn = false
        failures = 0
    }

    /// The server forgot the upload (it restarted, or it sat idle for a day): start it over.
    private mutating func sessionGone() -> Outcome {
        session = nil
        (file, offset) = (0, 0)
        return dropped()
    }

    private mutating func refusedOrDropped(_ status: Int, _ data: Data) -> Outcome {
        guard [400, 403, 404, 413].contains(status) else { return dropped() }
        failure = APIClient.failure(status: status, data: data).localizedDescription
        return .failed
    }

    /// A dropped connection, a proxy's error, a timeout, or a piece still arriving: smaller pieces,
    /// and again after a moment.
    private mutating func dropped() -> Outcome {
        failures += 1
        if failures > retries {
            failure = Self.keepsDropping
            return .failed
        }
        piece = max(minPiece, piece / 2)
        return .carryOn(wait: min(30, 1 << min(failures - 1, 5)))
    }
}

/// Where an upload's files and its saved state live: Application Support, so the files outlast a
/// suspended app (temporary folders can be emptied) and stay out of backups.
struct UploadStore: Sendable {
    let root: URL

    static let standard: UploadStore = {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return UploadStore(root: support.appending(path: "add-music", directoryHint: .isDirectory))
    }()

    private var stateURL: URL { root.appending(path: "upload.json") }

    func folder(_ id: String) -> URL { root.appending(path: id, directoryHint: .isDirectory) }

    func makeFolder() throws -> (id: String, url: URL) {
        let id = UUID().uuidString
        var url = folder(id)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
        return (id, url)
    }

    func load() -> UploadJob? {
        guard let data = try? Data(contentsOf: stateURL) else { return nil }
        return try? JSONDecoder().decode(UploadJob.self, from: data)
    }

    func save(_ job: UploadJob?) {
        guard let job else {
            try? FileManager.default.removeItem(at: stateURL)
            return
        }
        guard let data = try? JSONEncoder().encode(job) else { return }
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try? data.write(to: stateURL, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    /// Remove every job's folder except `keeping`'s.
    func clean(keeping id: String?) {
        let fm = FileManager.default
        for url in (try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)) ?? []
        where url.hasDirectoryPath && url.lastPathComponent != id {
            try? fm.removeItem(at: url)
        }
    }
}

#if canImport(UIKit)
/// Sends the upload with a background URLSession, so it keeps going while the app is suspended or
/// closed: the phone sends each piece and wakes the app to queue the next. One request at a time,
/// each from a file.
final class BackgroundUploads: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    static let shared = BackgroundUploads()
    static let identifier = (Bundle.main.bundleIdentifier ?? "delune") + ".add-music"

    let store: UploadStore
    /// The upload changed (nil: none left); `finished` once the server has it all.
    var onChange: (@Sendable (_ job: UploadJob, _ finished: Bool) -> Void)?
    /// All the session's events have been delivered after a background wake.
    var onEventsDone: (@Sendable () -> Void)?

    private let lock = NSLock()
    private var job: UploadJob?
    private var bodies: [Int: Data] = [:]
    private var startedAt: [Int: Date] = [:]
    private var foreground = true

    private var session: URLSession!

    init(store: UploadStore = .standard) {
        self.store = store
        super.init()
        let config = URLSessionConfiguration.background(withIdentifier: Self.identifier)
        config.sessionSendsLaunchEvents = true
        config.isDiscretionary = false
        config.httpMaximumConnectionsPerHost = 1
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.timeoutIntervalForRequest = 300
        config.httpAdditionalHeaders = ["User-Agent": APIClient.userAgent]
        config.urlCache = nil
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        // Recreating the session with the same identifier reconnects to requests still on their way.
        session = URLSession(configuration: config, delegate: self, delegateQueue: queue)
    }

    /// At launch (or a background wake): pick up a saved upload, and send its next step unless a
    /// request is already on its way.
    func resume() {
        let saved = lock.withLock { () -> UploadJob? in
            if job == nil { job = store.load() }
            return job
        }
        store.clean(keeping: saved?.id)
        if let saved { onChange?(saved, false) }
        session.getAllTasks { [self] tasks in
            if tasks.isEmpty { send() }
        }
    }

    func begin(_ new: UploadJob) {
        lock.withLock { job = new }
        store.save(new)
        onChange?(new, false)
        session.getAllTasks { [self] tasks in
            tasks.forEach { $0.cancel() }
            send()
        }
    }

    func retry() {
        let retried = lock.withLock { () -> UploadJob? in
            job?.retry()
            return job
        }
        guard let retried else { return }
        store.save(retried)
        onChange?(retried, false)
        session.getAllTasks { [self] tasks in
            tasks.forEach { $0.cancel() }
            send()
        }
    }

    /// Stop and forget the upload, without telling `onChange`. Returns the server's session, for
    /// the caller to abandon.
    @discardableResult
    func cancel() -> String? {
        let gone = lock.withLock { () -> UploadJob? in
            defer { job = nil }
            return job
        }
        session.getAllTasks { $0.forEach { $0.cancel() } }
        store.save(nil)
        store.clean(keeping: nil)
        return gone?.session
    }

    func setForeground(_ value: Bool) {
        lock.withLock { foreground = value }
    }

    // MARK: Sending

    private func send(wait: Int = 0) {
        let (current, background) = lock.withLock { (job, !foreground) }
        guard let current, let step = current.next(background: background) else { return }
        guard let base = Store.server, let token = Store.token else {
            fail(UploadJob.signedOut, needsSignIn: true)
            return
        }
        let api = APIClient(base: base, token: token)
        let id = current.session?.pathEscaped ?? ""
        var request: URLRequest
        let body = store.folder(current.id).appending(path: ".body")
        do {
            switch step {
            case .start:
                request = api.request("POST", "/uploads/sessions")
                try Data().write(to: body)
            case .piece(let index, let offset, let length):
                let file = current.files[index]
                request = api.request("PUT", "/uploads/sessions/\(id)/files/\(index)", query: [
                    URLQueryItem(name: "name", value: file.name), URLQueryItem(name: "offset", value: String(offset)),
                ])
                request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
                let handle = try FileHandle(forReadingFrom: store.folder(current.id).appending(path: file.name))
                defer { try? handle.close() }
                try handle.seek(toOffset: UInt64(offset))
                try (handle.read(upToCount: Int(length)) ?? Data()).write(to: body)
            case .finish:
                request = api.request("POST", "/uploads/sessions/\(id)/finish")
                request.setValue("application/json", forHTTPHeaderField: "Content-Type")
                try APIClient.encoder.encode(current.details).write(to: body)
            }
        } catch {
            // The staged files are gone (the phone cleared them): nothing left to send.
            fail("Couldn't read those files.", needsSignIn: false)
            return
        }
        let task = session.uploadTask(with: request, fromFile: body)
        task.taskDescription = (try? JSONEncoder().encode(Tag(job: current.id, step: step))).flatMap { String(data: $0, encoding: .utf8) }
        let start = Date().addingTimeInterval(TimeInterval(wait))
        if wait > 0 { task.earliestBeginDate = start }
        lock.withLock { startedAt[task.taskIdentifier] = start }
        task.resume()
    }

    private func fail(_ message: String, needsSignIn: Bool) {
        let failed = lock.withLock { () -> UploadJob? in
            job?.failure = message
            job?.needsSignIn = needsSignIn
            return job
        }
        guard let failed else { return }
        store.save(failed)
        onChange?(failed, false)
    }

    /// Which upload and step a request was for, kept on the request so it survives a relaunch.
    private struct Tag: Codable {
        var job: String
        var step: UploadJob.Step
    }

    // MARK: URLSessionDataDelegate

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        lock.withLock { bodies[dataTask.taskIdentifier, default: Data()].append(data) }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
        let body = lock.withLock { () -> (Data, Date?) in
            (bodies.removeValue(forKey: task.taskIdentifier) ?? Data(), startedAt.removeValue(forKey: task.taskIdentifier))
        }
        if (error as? URLError)?.code == .cancelled { return }
        guard let description = task.taskDescription?.data(using: .utf8),
              let tag = try? JSONDecoder().decode(Tag.self, from: description)
        else { return }
        let step = tag.step
        let answer: UploadJob.Answer
        if error == nil, let http = task.response as? HTTPURLResponse {
            answer = .status(http.statusCode, body.0)
        } else {
            answer = .dropped
        }
        let seconds = body.1.map { Date().timeIntervalSince($0) }
        let result = lock.withLock { () -> (UploadJob, UploadJob.Outcome)? in
            guard var current = job, current.id == tag.job else { return nil }
            let outcome = current.record(step, answer, seconds: seconds)
            job = outcome == .finished ? nil : current
            return (current, outcome)
        }
        guard let result else { return }
        let (updated, outcome) = result
        switch outcome {
        case .finished:
            store.save(nil)
            store.clean(keeping: nil)
            onChange?(updated, true)
        case .failed:
            store.save(updated)
            onChange?(updated, false)
        case .carryOn(let wait):
            store.save(updated)
            onChange?(updated, false)
            send(wait: wait)
        }
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        onEventsDone?()
    }
}
#endif
