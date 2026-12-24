import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

@MainActor
@Observable
final class DownloadsModel {
    private(set) var jobs: [DownloadJob] = []
    private(set) var loaded = false
    /// Bytes per second per job, from the last two refreshes.
    private(set) var speeds: [String: Double] = [:]
    var error: String? = nil

    @ObservationIgnored private var lastBytes: [String: (bytes: Int64, at: Date)] = [:]
    @ObservationIgnored private var refreshing = false
    /// Something changed while a refresh was out: fetch once more when it's back.
    @ObservationIgnored private var refreshAgain = false
    /// When the list was last kept on disk: progress refreshes it often, the disk needn't follow.
    @ObservationIgnored private var savedAt = Date.distantPast
    /// How this reaches the server; tests give it their own.
    @ObservationIgnored var server = ServerRoute.app
    /// What each download placeholder asked for, so trying again sends it again.
    @ObservationIgnored private var asked: [String: DownloadJobRequest] = [:]
    /// Placeholders taken off before the server answered: the real job is stopped when it comes.
    @ObservationIgnored private var dropped: Set<String> = []
    /// Imported ones cleared from Downloads on this phone. History keeps them (Safari's history
    /// survives closing tabs), so Clear finished only hides them here.
    private(set) var hiddenFinished: Set<String> = Set(UserDefaults.standard.stringArray(forKey: DownloadsModel.hiddenKey) ?? [])
    private static let hiddenKey = "delune.downloads.hiddenFinished"

    private var app: AppModel { AppModel.shared }

    /// Everything still in flight or waiting, newest first.
    var active: [DownloadJob] {
        jobs.filter { $0.status != .imported }.sorted { $0.createdAt > $1.createdAt }
    }

    /// Ready for review, oldest first (first come, first reviewed).
    var readyForReview: [DownloadJob] {
        jobs.filter { $0.status == .ready }.sorted { $0.createdAt < $1.createdAt }
    }

    /// Imported lately and not cleared here: Ready to check's Recently imported.
    var recentlyImported: [DownloadJob] {
        jobs.filter { $0.status == .imported && !hiddenFinished.contains($0.id) }
    }

    func reset() {
        // Hidden ones stay hidden (ids are the server's; ones it forgets are pruned on load).
        ScreenCache.forget()
        jobs = []
        loaded = false
        speeds = [:]
        lastBytes = [:]
        asked = [:]
        dropped = []
    }

    func refresh() async {
        guard !refreshing else {
            refreshAgain = true
            return
        }
        refreshing = true
        defer { refreshing = false }
        // Last time's list shows at once while the fresh one loads.
        if !loaded, jobs.isEmpty, let saved = ScreenCache.load([DownloadJob].self, "downloads") {
            jobs = saved.filter { Removals.shared.keeps($0.id) }
            loaded = true
        }
        repeat {
            refreshAgain = false
            await load()
        } while refreshAgain
    }

    private func load() async {
        do {
            // The list and the speeds are asked for together.
            let server = server
            async let measuring = try? server.api { try await $0.downloadSpeeds() }
            let fresh = try await server.api { try await $0.downloads() }
            // The server measures speed when it can (newer servers); otherwise estimate it here.
            if let measured = await measuring {
                speeds = measured
            } else {
                measure(fresh)
            }
            jobs = merged(fresh.filter { Removals.shared.keeps($0.id) })
            loaded = true
            // Forget hidden ones the server has forgotten too, so the list stays small.
            let known = Set(fresh.map(\.id))
            if !hiddenFinished.isSubset(of: known) { setHidden(hiddenFinished.intersection(known)) }
            if savedAt.timeIntervalSinceNow < -30 {
                savedAt = Date()
                ScreenCache.save(fresh, "downloads")
            }
            error = nil
        } catch {
            if !loaded { self.error = APIError.message(error) }
        }
    }

    private func measure(_ fresh: [DownloadJob]) {
        let now = Date()
        var next: [String: Double] = [:]
        for job in fresh where job.status == .downloading {
            if let last = lastBytes[job.id] {
                let seconds = now.timeIntervalSince(last.at)
                if seconds > 0.5 {
                    let rate = Double(job.bytes - last.bytes) / seconds
                    // Smooth a little so the number doesn't jump about.
                    let previous = speeds[job.id] ?? rate
                    next[job.id] = max(0, previous * 0.4 + rate * 0.6)
                } else {
                    next[job.id] = speeds[job.id]
                }
            }
            if lastBytes[job.id] == nil || now.timeIntervalSince(lastBytes[job.id]!.at) > 0.5 {
                lastBytes[job.id] = (job.bytes, now)
            }
        }
        speeds = next
    }

    /// The server's list, with the placeholders it doesn't have yet: still starting, or didn't start.
    private func merged(_ fresh: [DownloadJob]) -> [DownloadJob] {
        let starts = Starts.shared
        let waiting = jobs.filter { job in
            job.isPlaceholder && (starts.isStarting(job.id) || job.status == .failed)
                && !fresh.contains { $0.username == job.username && $0.folder == job.folder && $0.createdAt >= job.createdAt }
        }
        return waiting + fresh
    }

    /// The job for exactly this folder from this person, if one is going (cancelled ones, and
    /// starts that didn't go, don't count: Download is offered again, with the reason).
    func job(for candidate: Candidate) -> DownloadJob? {
        jobs.first {
            $0.username == candidate.username && $0.folder == candidate.folder && $0.status != .cancelled
                && !($0.isPlaceholder && $0.status == .failed)
        }
    }

    /// Why the last Download of this folder didn't start, if it didn't.
    func reason(for candidate: Candidate) -> String? {
        Starts.shared.reason(DownloadJob.placeholderID(username: candidate.username, folder: candidate.folder))
    }

    /// Whether this folder's Download is on its way to the server.
    func isStarting(_ candidate: Candidate) -> Bool {
        Starts.shared.isStarting(DownloadJob.placeholderID(username: candidate.username, folder: candidate.folder))
    }

    func job(id: String) -> DownloadJob? { jobs.first { $0.id == id } }

    // MARK: Actions

    /// Shows the download as starting at once, then waits for the server's job. A refusal stays
    /// on the placeholder, with its reason, and is thrown. `begin` is the same without the wait.
    @discardableResult
    func start(
        _ candidate: Candidate, files: [CandidateFile]? = nil, target: TargetAlbum? = nil
    ) async throws -> DownloadJob {
        try await launch(DownloadJobRequest(candidate: candidate, files: files, target: target)).task.value.get()
    }

    /// Download without waiting: the placeholder job is returned at once. A refusal stays on it,
    /// as a failed job whose error is the reason; Resume or Download again sends it again.
    @discardableResult
    func begin(_ candidate: Candidate, files: [CandidateFile]? = nil) -> DownloadJob {
        launch(DownloadJobRequest(candidate: candidate, files: files)).placeholder
    }

    private func launch(
        _ request: DownloadJobRequest
    ) -> (placeholder: DownloadJob, task: Task<Result<DownloadJob, APIError>, Never>) {
        let placeholder = DownloadJob.placeholder(for: request, by: app.me?.username)
        let id = placeholder.id
        asked[id] = request
        dropped.remove(id)
        let server = server
        let task = Starts.shared.run(id, show: { self.place(placeholder) }) {
            try await server.api { try await $0.startDownload(request) }
        } done: { job in
            self.asked[id] = nil
            self.jobs.removeAll { $0.id == id }
            if self.dropped.remove(id) != nil {
                // Taken off while it was starting: stop the real one too.
                Task { try? await server.api { try await $0.stop(job.id) } }
                return
            }
            self.upsert(job)
            if server.isApp { Task { await PushManager.shared.askAfterFirstDownload() } }
        } failed: { error in
            if self.dropped.remove(id) != nil { return }
            self.markDidntStart(id, Starts.reason(error))
        }
        return (placeholder, task)
    }

    /// Puts a placeholder at the top, in place of an earlier one for the same thing.
    private func place(_ placeholder: DownloadJob) {
        jobs.removeAll { $0.id == placeholder.id }
        jobs.insert(placeholder, at: 0)
    }

    private func markDidntStart(_ id: String, _ reason: String) {
        guard let index = jobs.firstIndex(where: { $0.id == id }) else { return }
        jobs[index].status = .failed
        jobs[index].error = reason
    }

    /// Sends a placeholder that didn't start again.
    private func retry(_ placeholder: DownloadJob) {
        guard let request = asked[placeholder.id] else { return }
        _ = launch(request)
    }

    /// Takes a placeholder off this phone. Still starting: the real job is stopped when it comes.
    private func drop(_ placeholder: DownloadJob) {
        let id = placeholder.id
        if Starts.shared.isStarting(id) { dropped.insert(id) } else { asked[id] = nil }
        Starts.shared.clear(id)
        withAnimation(.smooth) { jobs.removeAll { $0.id == id } }
    }

    func stop(_ job: DownloadJob) async {
        if job.isPlaceholder { return drop(job) }
        let id = job.id
        await flip(id, to: .cancelled) { try await $0.stop(id) }
    }

    func resume(_ job: DownloadJob) async {
        if job.isPlaceholder { return retry(job) }
        let id = job.id
        await flip(id, to: .queued) { try await $0.resume(id) }
    }

    /// Pause and Resume flip the row at once (optimistic, no spinner); a refusal puts it back and
    /// the toast says why.
    private func flip(_ id: String, to status: JobStatus, _ op: @Sendable (any DeluneAPI) async throws -> Void) async {
        let old = jobs.first { $0.id == id }?.status
        if let index = jobs.firstIndex(where: { $0.id == id }) {
            withAnimation(.smooth(duration: 0.2)) { jobs[index].status = status }
        }
        do {
            try await server.api(op)
        } catch {
            if let old, let index = jobs.firstIndex(where: { $0.id == id }) { jobs[index].status = old }
            Toasts.shared.error(APIError.message(error))
        }
        await refresh()
    }

    func prioritise(_ job: DownloadJob) async {
        if job.isPlaceholder { return }
        await act { try await $0.prioritise(job.id) }
    }

    /// Deletes the download and its files (or, once imported, just takes it off the list).
    func remove(_ job: DownloadJob) async {
        if job.isPlaceholder { return drop(job) }
        let id = job.id
        let before = jobs
        await Removals.shared.run(
            job.status == .imported ? "Couldn't remove" : "Couldn't delete", id: id,
            take: { jobs.removeAll { $0.id == id } },
            putBack: { jobs = before }
        ) {
            try await app.api { try await $0.removeDownload(id) }
        }
        await refresh()
    }

    /// The same, at once with Undo in a toast instead of a question first (round 9).
    func removeWithUndo(_ job: DownloadJob) {
        if job.isPlaceholder { return drop(job) }
        let id = job.id
        let before = jobs
        Removals.shared.runWithUndo(
            job.status == .imported ? "Removed" : "Deleted", id: id,
            take: { jobs.removeAll { $0.id == id } },
            putBack: { [weak self] in
                guard let self else { return }
                // Back where it was, keeping whatever else changed meanwhile.
                if !self.jobs.contains(where: { $0.id == id }), let old = before.first(where: { $0.id == id }) {
                    self.jobs.append(old)
                    self.jobs.sort { a, b in
                        (before.firstIndex { $0.id == a.id } ?? .max) < (before.firstIndex { $0.id == b.id } ?? .max)
                    }
                }
            },
            { [weak self] in
                guard let self else { return }
                try await self.app.api { try await $0.removeDownload(id) }
            },
            then: { [weak self] in await self?.refresh() }
        )
    }

    /// Yours, or anyone's when you may delete from the library (web: `canRemove`).
    func mayRemove(_ job: DownloadJob) -> Bool {
        app.me?.permissions.delete == true || job.requestedBy == app.me?.username
    }

    /// Imported and still listed under Recently imported. Clearing only hides them here.
    var clearableFinished: [DownloadJob] { recentlyImported }
    /// Failed, that you may delete.
    var clearableFailed: [DownloadJob] { jobs.filter { $0.status == .failed && mayRemove($0) } }
    /// Running, that you may pause and resume again (not ones the server fetched itself).
    var pausable: [DownloadJob] { jobs.filter { $0.controls.pause && mayRemove($0) } }

    /// Clear finished: off Downloads at once with Undo, still in History.
    func hideFinished(_ list: [DownloadJob]) {
        let ids = Set(list.map(\.id))
        guard !ids.isEmpty else { return }
        Removals.shared.runWithUndo(
            "Cleared", id: "hide-\(ids.sorted().joined(separator: ","))",
            take: { setHidden(hiddenFinished.union(ids)) },
            putBack: { [weak self] in
                guard let self else { return }
                self.setHidden(self.hiddenFinished.subtracting(ids))
            },
            {}
        )
    }

    private func setHidden(_ ids: Set<String>) {
        hiddenFinished = ids
        UserDefaults.standard.set(ids.sorted(), forKey: Self.hiddenKey)
    }

    /// Takes every one of `list` off at once; any the server keeps come back.
    func clear(_ list: [DownloadJob]) async {
        let ids = Set(list.map(\.id))
        guard !ids.isEmpty else { return }
        let before = jobs
        await Removals.shared.run(
            "Couldn't clear them all", id: "clear-\(ids.sorted().joined(separator: ","))",
            take: { jobs.removeAll { ids.contains($0.id) } },
            putBack: { jobs = before }
        ) {
            var failure: (any Error)?
            for id in ids {
                do {
                    try await app.api { try await $0.removeDownload(id) }
                } catch let error where !APIError.from(error).isNotFound {
                    failure = failure ?? error
                }
            }
            if let failure { throw failure }
        }
        await refresh()
    }

    /// Pauses everything running that you may pause, keeping what's arrived.
    func pauseAll() async {
        let ids = pausable.map(\.id)
        guard !ids.isEmpty else { return }
        await act { api in
            for id in ids { try await api.stop(id) }
        }
    }

    /// Clears every one of `list` at once with Undo (Mail clearing a folder); the server hears
    /// when the toast goes, and any it keeps come back.
    func clearWithUndo(_ list: [DownloadJob], message: String = "Cleared") {
        let ids = Set(list.map(\.id))
        guard !ids.isEmpty else { return }
        let before = jobs
        Removals.shared.runWithUndo(
            message, id: "clear-\(ids.sorted().joined(separator: ","))",
            take: { for id in ids { Removals.shared.hold(id) }; jobs.removeAll { ids.contains($0.id) } },
            putBack: { [weak self] in
                guard let self else { return }
                for id in ids { Removals.shared.release(id) }
                let present = Set(self.jobs.map(\.id))
                self.jobs.append(contentsOf: before.filter { ids.contains($0.id) && !present.contains($0.id) })
                self.jobs.sort { a, b in
                    (before.firstIndex { $0.id == a.id } ?? .max) < (before.firstIndex { $0.id == b.id } ?? .max)
                }
            },
            { [weak self] in
                guard let self else { return }
                defer { for id in ids { Removals.shared.release(id) } }
                var failure: (any Error)?
                for id in ids {
                    do {
                        try await self.app.api { try await $0.removeDownload(id) }
                    } catch let error where !APIError.from(error).isNotFound {
                        failure = failure ?? error
                    }
                }
                if let failure { throw failure }
            },
            then: { [weak self] in await self?.refresh() }
        )
    }

    /// Someone else's copy of a stopped download, without waiting: a placeholder shows at once
    /// while the server looks. If nobody else has it, the placeholder goes and the reason stays
    /// on `job`'s id in `Starts` (and in `error`, for today's banner).
    func anotherSource(_ job: DownloadJob) {
        if job.isPlaceholder { return retry(job) }
        let from = job.id
        var placeholder = job
        placeholder.id = DownloadJob.anotherSourceID(from)
        placeholder.username = ""
        placeholder.status = .queued
        placeholder.error = nil
        placeholder.files = job.files.map { file in
            var file = file
            file.status = .waiting
            file.bytes = 0
            file.error = nil
            file.placeInQueue = nil
            return file
        }
        placeholder.bytes = 0
        placeholder.review = .waiting
        placeholder.waitingForSlot = nil
        placeholder.createdAt = Int64(Date().timeIntervalSince1970)
        let id = placeholder.id
        let server = server
        Starts.shared.run(from, show: { self.place(placeholder) }) {
            try await server.api { try await $0.anotherSource(from) }
        } done: { next in
            self.jobs.removeAll { $0.id == id }
            self.upsert(next)
            Task { await self.refresh() }
        } failed: { _ in
            // The reason stays on the row (`StartStatus` under `from`).
            self.jobs.removeAll { $0.id == id }
        }
    }

    /// Pause all and Start next: a refusal says why in a toast, as Pause and Resume do.
    private func act(_ op: @Sendable (any DeluneAPI) async throws -> Void) async {
        do {
            try await server.api(op)
        } catch {
            Toasts.shared.error(APIError.message(error))
        }
        await refresh()
    }

    private func upsert(_ job: DownloadJob) {
        if let index = jobs.firstIndex(where: { $0.id == job.id }) {
            jobs[index] = job
        } else {
            jobs.insert(job, at: 0)
        }
    }
}

extension DownloadJob {
    /// Shown before the server has made it: a Download still starting, or one that didn't start.
    var isPlaceholder: Bool { StartKey.isPlaceholder(id) }

    static func placeholderID(username: String, folder: String) -> String {
        StartKey.id("download", username, folder)
    }

    static func anotherSourceID(_ from: String) -> String { StartKey.id("another", from) }

    /// The placeholder for a download about to start.
    static func placeholder(for request: DownloadJobRequest, by username: String?) -> DownloadJob {
        let files = request.files.map { file in
            let name = file.path.split(whereSeparator: { $0 == "\\" || $0 == "/" }).last.map(String.init)
            return JobFile(path: file.path, name: name ?? file.path, size: file.size, status: .waiting, bytes: 0)
        }
        return DownloadJob(
            id: placeholderID(username: request.username, folder: request.folder), username: request.username,
            folder: request.folder, title: request.title, parent: request.parent,
            createdAt: Int64(Date().timeIntervalSince1970), status: .queued, files: files, bytes: 0,
            totalBytes: request.files.reduce(0) { $0 + $1.size }, review: .waiting, requestedBy: username,
            importedTo: nil, importedAt: nil, priority: nil, waitingForSlot: nil, error: nil)
    }
}

/// One sentence on where a job is, as the web UI says it (web/src/lib/downloads.ts describeJob).
enum JobDescription {
    private static let audioExtensions: Set<String> = [
        "flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape", "dsf",
    ]

    static func isAudio(_ name: String) -> Bool {
        audioExtensions.contains((name as NSString).pathExtension.lowercased())
    }

    static func describe(_ job: DownloadJob) -> String {
        if job.isPlaceholder { return job.status == .failed ? job.error.map(JobReason.plain) ?? "Didn't start" : "Starting" }
        let tracks = job.files.filter { isAudio($0.name) }
        let done = tracks.filter { $0.status == .done }.count
        let active = job.files.first { ![.waiting, .done, .failed, .cancelled].contains($0.status) }
        switch job.status {
        case .ready:
            return job.review == .checking || job.review == .waiting ? "Checking the files" : "Ready for review"
        case .cancelled:
            return "Paused"
        case .imported:
            return "In your library"
        case .failed:
            if let error = job.error { return JobReason.plain(error) }
            // Web: describeJob. The first file's reason, else just how many.
            let failed = job.files.filter { $0.status == .failed }
            return failed.first?.error.map(JobReason.plain) ?? "\(Format.plural(failed.count, "file")) failed"
        case .downloading:
            return "Track \(min(done + 1, max(tracks.count, 1))) of \(max(tracks.count, 1)) from \(job.username)"
        case .queued:
            if let place = job.waitingForSlot {
                return place == 1 ? "Next up" : "Number \(place) in line"
            }
            guard let file = active, file.status != .connecting, file.status != .waiting else {
                return "Connecting to \(job.username)"
            }
            if file.status == .queued {
                return file.placeInQueue.map { "Number \($0) in \(job.username)'s queue" } ?? "In \(job.username)'s queue"
            }
            return "\(job.username) is about to start"
        case .unknown:
            return ""
        }
    }
}

extension JobDescription {
    /// A file's own reason, in plain words, only when the header doesn't already say it (simplicity
    /// audit D6): five files that failed the same way show "Failed" and nothing more.
    static func fileReason(_ file: JobFile, in job: DownloadJob) -> String? {
        guard let error = file.error?.trimmingCharacters(in: .whitespacesAndNewlines), !error.isEmpty else { return nil }
        let plain = JobReason.plain(error)
        return plain == describe(job) ? nil : plain
    }
}

/// Soulseek's and the server's download failures in a few plain words ("anna is offline").
/// Local to Downloads for now; it folds into the shared PlainReason once that lands (audit S8).
enum JobReason {
    private static let rules: [(pattern: String, plain: @Sendable (String) -> String)] = [
        (#"^couldn't connect to (.+?)(;.*)?$"#, { "\($0) is offline" }),
        (#"^(.+?) didn't answer in time"#, { "\($0) didn't answer" }),
        (#"^(.+?) accepted but never started sending"#, { "\($0) never started sending" }),
        (#"^the transfer from (.+?) dropped"#, { "\($0)'s connection dropped" }),
        (#"^(.+?)'s upload failed"#, { "\($0) couldn't send it" }),
        (#"^the connection to (.+?) closed"#, { "\($0) hung up" }),
        (#"^(.+?) declined: file not shared"#, { "\($0) stopped sharing it" }),
        (#"^(.+?) declined: (too many files|too many megabytes|queue full)"#, { "\($0)'s queue is full" }),
        (#"^(.+?) declined: banned"#, { "\($0) doesn't share with you" }),
        (#"^there's no soulseek user called (.+?)\.?$"#, { "\($0) is gone" }),
    ]

    private static let fixed: [(prefix: String, plain: String)] = [
        ("not connected to soulseek", "Soulseek isn't connected"),
        ("soulseek-unavailable", "Soulseek isn't connected"),
        ("couldn't save the file", "Couldn't save to your music folder"),
        ("the download was abandoned", "Stopped"),
        ("delune restarted before this finished", "Interrupted by a restart"),
        ("a file couldn't be downloaded", "A track failed"),
    ]

    static func plain(_ raw: String) -> String {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        // "gave up after 5 tries: <why>": the count says nothing a person can act on.
        if let gaveUp = text.range(of: #"^gave up[^:]*:\s*"#, options: [.regularExpression, .caseInsensitive]) {
            text = String(text[gaveUp.upperBound...])
        }
        let lower = text.lowercased()
        for rule in fixed where lower.hasPrefix(rule.prefix) { return rule.plain }
        for rule in rules {
            guard let regex = try? NSRegularExpression(pattern: rule.pattern, options: [.caseInsensitive]),
                  let match = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)),
                  let name = Range(match.range(at: 1), in: text)
            else { continue }
            return rule.plain(String(text[name]))
        }
        // Anything else as it came, capitalised and on one line.
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
        return line.prefix(1).uppercased() + line.dropFirst()
    }
}

/// Downloads' sections with one row per album (Apple Music has one download state per album).
/// A hunt's own download shows as the hunt's row, an album in Ready to check isn't also a hunt
/// row, and an approved request folds into the hunt or download it started.
struct DownloadsList: Equatable {
    var ready: [DownloadJob] = []
    var hunts: [Hunt] = []
    /// Downloading, queued and paused: a pause is not a failure.
    var onTheWay: [DownloadJob] = []
    var failed: [DownloadJob] = []
    var requests: [MusicRequest] = []

    var isEmpty: Bool { ready.isEmpty && hunts.isEmpty && onTheWay.isEmpty && failed.isEmpty && requests.isEmpty }

    /// `active` is every job not yet imported, `hunts` the hunts still going, `requests` the ones
    /// Downloads would show (`RequestsModel.current`).
    init(active: [DownloadJob], ready: [DownloadJob], hunts: [Hunt], requests: [MusicRequest]) {
        self.ready = ready
        let readyIDs = Set(ready.map(\.id))
        // In Ready to check already: its Review is there.
        self.hunts = hunts.filter { hunt in hunt.downloadId.map { !readyIDs.contains($0) } ?? true }
        let huntIDs = Set(hunts.map(\.id))
        let huntJobs = Set(hunts.compactMap(\.downloadId))
        let own = active.filter { job in
            job.status != .ready && !huntJobs.contains(job.id) && !(job.huntId.map(huntIDs.contains) ?? false)
        }
        onTheWay = own.filter { $0.status != .failed }
        failed = own.filter { $0.status == .failed }
        let jobIDs = Set(active.map(\.id))
        self.requests = requests.filter { request in
            if let id = request.downloadId, jobIDs.contains(id) || huntJobs.contains(id) { return false }
            return !hunts.contains { Self.started(request, hunt: $0) }
        }
    }

    /// The hunt an approved request started: the requester's, for the same album (server: requests.rs hunted_by).
    static func started(_ request: MusicRequest, hunt: Hunt) -> Bool {
        guard request.status != .pending, request.status != .declined else { return false }
        let same = { (a: String, b: String) in a.trimmingCharacters(in: .whitespaces).caseInsensitiveCompare(b) == .orderedSame }
        return hunt.requestedBy == request.requestedBy && same(request.title, hunt.album)
            && request.artist.map { same($0, hunt.artist) } ?? false
    }
}
