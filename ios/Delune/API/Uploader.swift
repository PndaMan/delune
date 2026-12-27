import Foundation
#if canImport(CryptoKit)
import CryptoKit
#endif
#if canImport(UIKit)
import UIKit
import UserNotifications
#endif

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
    /// Each file's size: the server refuses to finish until every byte has arrived.
    var sizes: [Int64]? = nil
}

/// A finish refused because some file hasn't all arrived: how much of each has.
struct UploadIncomplete: Codable, Sendable, Equatable {
    var code: String
    var received: [Int64]
}

/// Music going up the way the web sends it: a session, each file in pieces, then finish. Proxies in
/// front of delune refuse big requests (Cloudflare stops at 100 MB), so a piece is at most what the
/// server takes, and a piece that fails is sent again from where the server says it stopped.
///
/// Every file is queued at once, each in its own lane: the phone sends them while the app is
/// suspended, and only wakes it when a lane needs its next piece (files bigger than one piece) or
/// everything is in and it's time to finish. The server takes files side by side; a file's own
/// pieces go one after another.
///
/// This is only the bookkeeping: what to send next and what an answer means. It's saved after every
/// answer, so an upload carries on after the app is suspended, closed or relaunched.
struct UploadJob: Codable, Sendable, Equatable {
    struct File: Codable, Sendable, Equatable {
        /// The name it goes up as, and its name in the job's folder.
        var name: String
        var size: Int64
    }

    enum Step: Codable, Sendable, Hashable {
        case start
        case piece(index: Int, offset: Int64, length: Int64)
        case finish

        var lane: Lane {
            switch self {
            case .start: .start
            case .piece(let index, _, _): .file(index)
            case .finish: .finish
            }
        }
    }

    /// At most one request on its way per lane.
    enum Lane: Codable, Sendable, Hashable {
        case start
        case file(Int)
        case finish
    }

    enum Answer: Sendable, Equatable {
        /// No answer: the connection dropped or timed out.
        case dropped
        case status(Int, Data)
    }

    enum Outcome: Sendable, Equatable {
        /// Queue `next()` again; a lane that went wrong waits `wait` seconds first.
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
    /// How much of each file the server has.
    var received: [Int64] = []
    /// How big a piece is: as big as the server takes, halved when pieces keep dropping.
    var piece: Int64 = 64 << 20
    /// Drops in a row, by lane.
    var failures: [Lane: Int] = [:]
    var failure: String? = nil
    /// The failure was a refused token: sign in again before trying again.
    var needsSignIn = false
    /// The server said it has the whole upload. Only then is it done. (Optional so an upload saved
    /// by an older build still reads.)
    var finished: Bool? = nil

    var minPiece: Int64 = 1 << 20
    var retries = 8

    var total: Int64 { files.reduce(0) { $0 + $1.size } }
    var sent: Int64 { files.indices.reduce(0) { $0 + has($1) } }
    var progress: Double { progress(arriving: 0) }

    /// Counting `arriving` bytes of pieces still on their way.
    /// Never all the way until the server has said it has everything: every byte sent isn't an
    /// upload finished.
    func progress(arriving: Int64) -> Double {
        if finished == true { return 1 }
        guard total > 0 else { return 0 }
        return min(Self.almost, Double(sent + max(0, arriving)) / Double(total))
    }

    /// As far as progress goes before the server has it all.
    static let almost = 0.99

    /// What finish sends: the details, and each file's size so the server can say what's missing.
    var finishBody: FinishUpload {
        var body = details
        body.sizes = files.map(\.size)
        return body
    }

    private func has(_ index: Int) -> Int64 {
        index < received.count ? min(received[index], files[index].size) : 0
    }

    /// An empty file is done without sending anything: the server skips empty files anyway.
    private func done(_ index: Int) -> Bool { has(index) >= files[index].size }

    /// Everything to queue now, given the lanes with a request already on its way: the next piece of
    /// every file not in yet, then finish once they all are. Nothing once it has failed.
    func next(busy: Set<Lane> = []) -> [Step] {
        guard failure == nil else { return [] }
        guard session != nil else { return busy.contains(.start) ? [] : [.start] }
        var steps: [Step] = []
        for index in files.indices where !done(index) && !busy.contains(.file(index)) {
            let offset = has(index)
            steps.append(.piece(index: index, offset: offset, length: min(piece, files[index].size - offset)))
        }
        let filesBusy = busy.contains { if case .file = $0 { true } else { false } }
        if steps.isEmpty, !filesBusy, !busy.contains(.finish), files.indices.allSatisfy(done) {
            return [.finish]
        }
        return steps
    }

    /// An answer meant for an earlier server session (or a start we've had an answer to already):
    /// the upload has moved on, so it changes nothing.
    func isStale(_ step: Step, session sentFor: String?) -> Bool {
        if case .start = step { return session != nil }
        return session == nil || sentFor != session
    }

    /// Take the server's answer to `step`.
    mutating func record(_ step: Step, _ answer: Answer) -> Outcome {
        guard failure == nil else { return .failed }
        let status: Int, data: Data
        switch answer {
        case .dropped: return dropped(step.lane)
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
                return refusedOrDropped(step.lane, status, data)
            }
            session = started.id
            maxChunk = started.maxChunk
            piece = maxPiece
            received = Array(repeating: 0, count: files.count)
            failures = [:]
            return .carryOn(wait: 0)

        case .piece(let index, _, _):
            guard files.indices.contains(index) else { return .carryOn(wait: 0) }
            if status == 200 || status == 409, let got = try? APIClient.decoder.decode(UploadReceived.self, from: data) {
                // More than the file holds: what the server has isn't this file. Start over.
                if got.received > files[index].size { return sessionGone(step.lane) }
                // 409: the server has a different amount than we thought; carry on from there.
                if status == 200 {
                    failures[step.lane] = nil
                    if failures.isEmpty { piece = min(maxPiece, piece * 2) }
                }
                if received.count < files.count { received += Array(repeating: 0, count: files.count - received.count) }
                received[index] = got.received
                return .carryOn(wait: 0)
            }
            if status == 404 { return sessionGone(step.lane) }
            return refusedOrDropped(step.lane, status, data)

        case .finish:
            if status == 200 {
                finished = true
                return .finished
            }
            // Not all of it arrived: send what's missing, then finish again.
            if status == 409, let incomplete = try? APIClient.decoder.decode(UploadIncomplete.self, from: data) {
                let had = files.indices.map { $0 < incomplete.received.count ? incomplete.received[$0] : 0 }
                if files.indices.contains(where: { had[$0] > files[$0].size }) { return sessionGone(step.lane) }
                received = had
                return dropped(step.lane)
            }
            if status == 404 { return sessionGone(step.lane) }
            return refusedOrDropped(step.lane, status, data)
        }
    }

    /// Try again from where the server stopped.
    mutating func retry() {
        failure = nil
        needsSignIn = false
        failures = [:]
    }

    private var maxPiece: Int64 { max(minPiece, maxChunk) }

    private static func code(_ data: Data) -> String? {
        (try? APIClient.decoder.decode(ServerError.self, from: data))?.code
    }

    /// The server forgot the upload (it restarted, or it sat idle for a day): start it over.
    private mutating func sessionGone(_ lane: Lane) -> Outcome {
        session = nil
        received = []
        return dropped(lane)
    }

    /// A refusal from delune stops the upload; anything else (a proxy's error page, a request cut
    /// off on the way) is a drop, tried again.
    private mutating func refusedOrDropped(_ lane: Lane, _ status: Int, _ data: Data) -> Outcome {
        guard [400, 403, 404, 413].contains(status) else { return dropped(lane) }
        // A 400 is delune's only when it says why; "interrupted" means what arrived counts.
        if status == 400, Self.code(data).map({ $0 == "interrupted" }) ?? true { return dropped(lane) }
        failure = APIClient.failure(status: status, data: data).localizedDescription
        return .failed
    }

    /// A dropped connection, a proxy's error, a timeout, or a piece still arriving: smaller pieces,
    /// and that lane again after a moment.
    private mutating func dropped(_ lane: Lane) -> Outcome {
        let count = (failures[lane] ?? 0) + 1
        failures[lane] = count
        if count > retries {
            failure = Self.keepsDropping
            return .failed
        }
        piece = max(minPiece, piece / 2)
        return .carryOn(wait: min(30, 1 << min(count - 1, 5)))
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

/// What carries the requests: a background URLSession on the phone, a stand-in in tests.
protocol UploadTransport: AnyObject, Sendable {
    /// Hand a request to the phone, to start after `wait` seconds. Returns its id.
    func upload(_ request: URLRequest, fromFile file: URL, tag: String, wait: Int) -> Int
    /// The requests still on their way, by id, with their tags.
    func live(_ found: @escaping @Sendable ([Int: String]) -> Void)
    /// Stop these requests; their answers never come.
    func cancel(_ ids: [Int])
}

/// Keeps an upload's requests queued: every lane with something to send has a request on its way.
/// Platform-free, so its decisions are tested with a stand-in transport.
final class UploadQueue: @unchecked Sendable {
    let store: UploadStore
    let transport: any UploadTransport
    private let credentials: @Sendable () -> (server: URL, token: String)?
    /// The upload changed, with its progress counting pieces on their way; `finished` once the
    /// server has it all.
    var onChange: (@Sendable (_ job: UploadJob, _ progress: Double, _ finished: Bool) -> Void)?

    private let lock = NSLock()
    private var job: UploadJob?
    /// The request on its way for each lane (`queuing` while it's being made).
    private var inFlight: [UploadJob.Lane: Int] = [:]
    /// Lanes that went wrong, and how long they wait before going again.
    private var waits: [UploadJob.Lane: Int] = [:]
    /// Bytes sent so far of pieces on their way, by request.
    private var arriving: [Int: Int64] = [:]
    private var reported = 0.0
    /// The requests the phone kept across a relaunch are matched to their lanes; nothing is queued
    /// before, or a lane would get a second request.
    private var reconciled = false

    private static let queuing = -1

    init(store: UploadStore, transport: any UploadTransport,
         credentials: @escaping @Sendable () -> (server: URL, token: String)? = {
             guard let server = Store.server, let token = Store.token else { return nil }
             return (server, token)
         }) {
        self.store = store
        self.transport = transport
        self.credentials = credentials
    }

    /// Which upload, server session and step a request was for, kept on the request so it survives
    /// a relaunch.
    struct Tag: Codable, Equatable {
        var job: String
        var session: String?
        var step: UploadJob.Step

        var text: String { (try? JSONEncoder().encode(self)).flatMap { String(data: $0, encoding: .utf8) } ?? "" }
        init(job: String, session: String?, step: UploadJob.Step) { (self.job, self.session, self.step) = (job, session, step) }
        init?(_ text: String?) {
            guard let data = text?.data(using: .utf8), let tag = try? JSONDecoder().decode(Tag.self, from: data) else { return nil }
            self = tag
        }
    }

    var current: UploadJob? { lock.withLock { job } }

    /// At launch, a background wake or coming back: pick up the saved upload, match it to the
    /// requests the phone still has, and queue whatever lane has nothing on its way.
    func resume() {
        let saved = lock.withLock { () -> UploadJob? in
            if job == nil { job = store.load() }
            return job
        }
        store.clean(keeping: saved?.id)
        if let saved { report(saved, finished: false, force: true) }
        guard !lock.withLock({ reconciled }) else { return pump() }
        transport.live { [self] tasks in
            var orphans: [Int] = []
            lock.withLock {
                guard !reconciled else { return }
                reconciled = true
                for (id, text) in tasks {
                    guard let job, let tag = Tag(text), tag.job == job.id else {
                        orphans.append(id)
                        continue
                    }
                    if inFlight[tag.step.lane] == nil { inFlight[tag.step.lane] = id }
                }
            }
            // Requests for an upload that's gone (stopped, or from an older build) go too.
            transport.cancel(orphans)
            pump()
        }
    }

    func begin(_ new: UploadJob) {
        lock.withLock {
            job = new
            (inFlight, waits, arriving, reported) = ([:], [:], [:], 0)
        }
        store.save(new)
        report(new, finished: false, force: true)
        restart()
    }

    func retry() {
        let retried = lock.withLock { () -> UploadJob? in
            job?.retry()
            (inFlight, waits, arriving) = ([:], [:], [:])
            return job
        }
        guard let retried else { return }
        store.save(retried)
        report(retried, finished: false, force: true)
        restart()
    }

    /// Stop and forget the upload, without telling `onChange`. Returns the server's session, for
    /// the caller to abandon.
    @discardableResult
    func cancel() -> String? {
        let gone = lock.withLock { () -> UploadJob? in
            defer { (job, inFlight, waits, arriving) = (nil, [:], [:], [:]) }
            return job
        }
        transport.live { [transport] tasks in
            transport.cancel(tasks.filter { Tag($0.value).map { $0.job == gone?.id } ?? true }.map(\.key))
        }
        store.save(nil)
        store.clean(keeping: nil)
        return gone?.session
    }

    /// Cancel every request on its way, then queue afresh.
    private func restart() {
        transport.live { [self] tasks in
            let mine = lock.withLock { () -> Set<Int> in
                reconciled = true
                return Set(inFlight.values)
            }
            transport.cancel(tasks.keys.filter { !mine.contains($0) })
            pump()
        }
    }

    // MARK: Answers

    /// Bytes of a piece have gone.
    func sent(_ id: Int, bytes: Int64) {
        let update = lock.withLock { () -> (UploadJob, Double)? in
            guard let job, inFlight.contains(where: { $0.value == id }) else { return nil }
            arriving[id] = bytes
            let progress = job.progress(arriving: arriving.values.reduce(0, +))
            guard progress - reported >= 0.01 else { return nil }
            reported = progress
            return (job, progress)
        }
        if let update { onChange?(update.0, update.1, false) }
    }

    /// A request finished. Returns true once the whole upload is in.
    @discardableResult
    func completed(_ id: Int, tag text: String?, answer: UploadJob.Answer) -> Bool {
        guard let tag = Tag(text) else { return false }
        let lane = tag.step.lane
        let result = lock.withLock { () -> (UploadJob, UploadJob.Outcome)? in
            if inFlight[lane] == id { inFlight[lane] = nil }
            arriving[id] = nil
            guard var current = job, current.id == tag.job else { return nil }
            if current.isStale(tag.step, session: tag.session) { return (current, .carryOn(wait: 0)) }
            let outcome = current.record(tag.step, answer)
            job = outcome == .finished ? nil : current
            if case .carryOn(let wait) = outcome, wait > 0 { waits[lane] = wait }
            return (current, outcome)
        }
        guard let result else { return false }
        let (updated, outcome) = result
        switch outcome {
        case .finished:
            store.save(nil)
            store.clean(keeping: nil)
            report(updated, finished: true, force: true)
            return true
        case .failed:
            store.save(updated)
            report(updated, finished: false, force: true)
        case .carryOn:
            store.save(updated)
            pump()
            report(updated, finished: false, force: updated.session != nil && tag.step == .start)
        }
        return false
    }

    private func report(_ job: UploadJob, finished: Bool, force: Bool) {
        let progress = finished ? 1 : lock.withLock { () -> Double? in
            let now = job.progress(arriving: arriving.values.reduce(0, +))
            guard force || abs(now - reported) >= 0.01 else { return nil }
            reported = now
            return now
        }
        if let progress { onChange?(job, progress, finished) }
    }

    // MARK: Sending

    /// Queue a request for every lane that has something to send and nothing on its way.
    private func pump() {
        let work = lock.withLock { () -> (UploadJob, [(UploadJob.Step, Int)])? in
            guard reconciled, let job else { return nil }
            let steps = job.next(busy: Set(inFlight.keys))
            for step in steps { inFlight[step.lane] = Self.queuing }
            return (job, steps.map { ($0, waits.removeValue(forKey: $0.lane) ?? 0) })
        }
        guard let work, !work.1.isEmpty else { return }
        let (sending, steps) = work
        guard let signedIn = credentials() else {
            fail(UploadJob.signedOut, needsSignIn: true)
            return
        }
        let api = APIClient(base: signedIn.server, token: signedIn.token)
        for (step, wait) in steps {
            let made: (URLRequest, URL)
            do {
                made = try Self.request(for: step, of: sending, api: api, store: store)
            } catch {
                // The staged files are gone (the phone cleared them): nothing left to send.
                fail("Couldn't read those files.", needsSignIn: false)
                return
            }
            let tag = Tag(job: sending.id, session: sending.session, step: step)
            let id = transport.upload(made.0, fromFile: made.1, tag: tag.text, wait: wait)
            lock.withLock {
                if inFlight[step.lane] == Self.queuing, job?.id == sending.id { inFlight[step.lane] = id }
            }
        }
    }

    /// The request for `step`, and the file its body comes from. A whole file goes straight from
    /// its staged copy; a piece of one is cut into a file of its own first.
    static func request(for step: UploadJob.Step, of job: UploadJob, api: APIClient, store: UploadStore) throws -> (URLRequest, URL) {
        let folder = store.folder(job.id)
        let id = job.session?.pathEscaped ?? ""
        switch step {
        case .start:
            let body = folder.appending(path: ".start")
            try Data().write(to: body)
            return (api.request("POST", "/uploads/sessions"), body)
        case .piece(let index, let offset, let length):
            let file = job.files[index]
            var request = api.request("PUT", "/uploads/sessions/\(id)/files/\(index)", query: [
                URLQueryItem(name: "name", value: file.name), URLQueryItem(name: "offset", value: String(offset)),
            ])
            request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
            let source = folder.appending(path: file.name)
            guard FileManager.default.fileExists(atPath: source.path) else { throw CocoaError(.fileNoSuchFile) }
            var body = source
            if offset != 0 || length != file.size {
                body = folder.appending(path: ".piece-\(index)")
                try copy(source, from: offset, length: length, to: body)
            }
            // The server checks the piece against this, so one damaged on the way is sent again.
            if let digest = try contentDigest(of: body) { request.setValue(digest, forHTTPHeaderField: "Content-Digest") }
            return (request, body)
        case .finish:
            var request = api.request("POST", "/uploads/sessions/\(id)/finish")
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            let body = folder.appending(path: ".finish")
            try APIClient.encoder.encode(job.finishBody).write(to: body)
            return (request, body)
        }
    }

    /// `sha-256=:<base64>:` of a file (RFC 9530), read a megabyte at a time. Nil where there's no
    /// CryptoKit (the Linux test build).
    static func contentDigest(of file: URL) throws -> String? {
        #if canImport(CryptoKit)
        let reading = try FileHandle(forReadingFrom: file)
        defer { try? reading.close() }
        var hash = SHA256()
        while let chunk = try reading.read(upToCount: 1 << 20), !chunk.isEmpty { hash.update(data: chunk) }
        return "sha-256=:\(Data(hash.finalize()).base64EncodedString()):"
        #else
        return nil
        #endif
    }

    /// `length` bytes of `source` from `offset`, a megabyte at a time.
    private static func copy(_ source: URL, from offset: Int64, length: Int64, to target: URL) throws {
        let reading = try FileHandle(forReadingFrom: source)
        defer { try? reading.close() }
        try reading.seek(toOffset: UInt64(offset))
        _ = FileManager.default.createFile(atPath: target.path, contents: nil)
        let writing = try FileHandle(forWritingTo: target)
        defer { try? writing.close() }
        try writing.truncate(atOffset: 0)
        var left = length
        while left > 0 {
            let chunk = try reading.read(upToCount: Int(min(left, 1 << 20))) ?? Data()
            guard !chunk.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
            try writing.write(contentsOf: chunk)
            left -= Int64(chunk.count)
        }
    }

    private func fail(_ message: String, needsSignIn: Bool) {
        let failed = lock.withLock { () -> UploadJob? in
            job?.failure = message
            job?.needsSignIn = needsSignIn
            inFlight = inFlight.filter { $0.value != Self.queuing }
            return job
        }
        guard let failed else { return }
        store.save(failed)
        report(failed, finished: false, force: true)
    }
}

#if canImport(UIKit)
/// Sends the upload with a background URLSession, so it keeps going while the app is suspended or
/// closed. Every file is handed over at once; the phone wakes the app only to queue a big file's
/// next piece or the finish.
final class BackgroundUploads: NSObject, URLSessionDataDelegate, UploadTransport, @unchecked Sendable {
    static let shared = BackgroundUploads()
    static let identifier = (Bundle.main.bundleIdentifier ?? "delune") + ".add-music"

    private(set) var queue: UploadQueue!
    private var session: URLSession!

    private let lock = NSLock()
    private var bodies: [Int: Data] = [:]
    private var foreground = true
    /// All the session's events have been delivered after a background wake.
    var onEventsDone: (@Sendable () -> Void)?
    /// A notification being posted: the wake isn't over until it's handed over.
    private let posting = DispatchGroup()

    init(store: UploadStore = .standard) {
        super.init()
        queue = UploadQueue(store: store, transport: self)
        let config = URLSessionConfiguration.background(withIdentifier: Self.identifier)
        config.sessionSendsLaunchEvents = true
        config.isDiscretionary = false
        config.httpMaximumConnectionsPerHost = 4
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.timeoutIntervalForRequest = 300
        config.httpAdditionalHeaders = ["User-Agent": APIClient.userAgent]
        config.urlCache = nil
        let delegateQueue = OperationQueue()
        delegateQueue.maxConcurrentOperationCount = 1
        // Recreating the session with the same identifier reconnects to requests still on their way.
        session = URLSession(configuration: config, delegate: self, delegateQueue: delegateQueue)
    }

    func setForeground(_ value: Bool) {
        lock.withLock { foreground = value }
    }

    // MARK: UploadTransport

    func upload(_ request: URLRequest, fromFile file: URL, tag: String, wait: Int) -> Int {
        let task = session.uploadTask(with: request, fromFile: file)
        task.taskDescription = tag
        if wait > 0 { task.earliestBeginDate = Date().addingTimeInterval(TimeInterval(wait)) }
        task.resume()
        return task.taskIdentifier
    }

    func live(_ found: @escaping @Sendable ([Int: String]) -> Void) {
        session.getAllTasks { tasks in
            var live: [Int: String] = [:]
            for task in tasks where task.state == .running || task.state == .suspended {
                live[task.taskIdentifier] = task.taskDescription ?? ""
            }
            found(live)
        }
    }

    func cancel(_ ids: [Int]) {
        guard !ids.isEmpty else { return }
        let wanted = Set(ids)
        session.getAllTasks { tasks in
            tasks.filter { wanted.contains($0.taskIdentifier) }.forEach { $0.cancel() }
        }
    }

    // MARK: URLSessionDataDelegate

    func urlSession(_ session: URLSession, task: URLSessionTask, didSendBodyData bytesSent: Int64,
                    totalBytesSent: Int64, totalBytesExpectedToSend: Int64) {
        queue.sent(task.taskIdentifier, bytes: totalBytesSent)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        lock.withLock { bodies[dataTask.taskIdentifier, default: Data()].append(data) }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
        let body = lock.withLock { bodies.removeValue(forKey: task.taskIdentifier) ?? Data() }
        if (error as? URLError)?.code == .cancelled { return }
        let answer: UploadJob.Answer
        if error == nil, let http = task.response as? HTTPURLResponse {
            answer = .status(http.statusCode, body)
        } else {
            answer = .dropped
        }
        let before = queue.current
        if queue.completed(task.taskIdentifier, tag: task.taskDescription, answer: answer), let before {
            announce(before)
        }
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        // Everything this wake needed is queued by now (answers come first, on the same queue);
        // a notification being posted gets handed over before the app is suspended again.
        let done = onEventsDone
        posting.notify(queue: .main) { done?() }
    }

    /// Done while the app was away: a notification, if they're allowed. In the app, the row going
    /// away says it.
    private func announce(_ job: UploadJob) {
        guard !lock.withLock({ foreground }) else { return }
        posting.enter()
        UNUserNotificationCenter.current().getNotificationSettings { [posting] settings in
            guard [.authorized, .provisional, .ephemeral].contains(settings.authorizationStatus),
                  settings.alertSetting == .enabled || settings.notificationCenterSetting == .enabled
            else { return posting.leave() }
            let content = UNMutableNotificationContent()
            content.title = job.title
            content.body = "Uploaded"
            content.threadIdentifier = "upload"
            content.userInfo = ["link": "/downloads", "kind": "upload"]
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "upload-\(job.id)", content: content, trigger: nil)) { _ in
                posting.leave()
            }
        }
    }
}
#endif
