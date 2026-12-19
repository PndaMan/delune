import Foundation
import Observation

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

    private var app: AppModel { AppModel.shared }

    /// Everything still in flight or waiting, newest first.
    var active: [DownloadJob] {
        jobs.filter { $0.status != .imported }.sorted { $0.createdAt > $1.createdAt }
    }

    /// Ready for review, oldest first (first come, first reviewed).
    var readyForReview: [DownloadJob] {
        jobs.filter { $0.status == .ready }.sorted { $0.createdAt < $1.createdAt }
    }

    func reset() {
        ScreenCache.forget()
        jobs = []
        loaded = false
        speeds = [:]
        lastBytes = [:]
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
            let app = app
            async let measuring = try? app.api { try await $0.downloadSpeeds() }
            let fresh = try await app.api { try await $0.downloads() }
            // The server measures speed when it can (newer servers); otherwise estimate it here.
            if let measured = await measuring {
                speeds = measured
            } else {
                measure(fresh)
            }
            jobs = fresh.filter { Removals.shared.keeps($0.id) }
            loaded = true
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

    /// The job for exactly this folder from this person, if one is going (cancelled ones don't count).
    func job(for candidate: Candidate) -> DownloadJob? {
        jobs.first { $0.username == candidate.username && $0.folder == candidate.folder && $0.status != .cancelled }
    }

    func job(id: String) -> DownloadJob? { jobs.first { $0.id == id } }

    // MARK: Actions

    @discardableResult
    func start(_ candidate: Candidate, files: [CandidateFile]? = nil) async throws -> DownloadJob {
        let request = DownloadJobRequest(candidate: candidate, files: files)
        do {
            let job = try await app.api { try await $0.startDownload(request) }
            upsert(job)
            Haptics.success()
            Task { await PushManager.shared.askAfterFirstDownload() }
            return job
        } catch {
            Haptics.error()
            throw error
        }
    }

    func stop(_ job: DownloadJob) async {
        await act { try await $0.stop(job.id) }
    }

    func resume(_ job: DownloadJob) async {
        await act { try await $0.resume(job.id) }
    }

    func prioritise(_ job: DownloadJob) async {
        await act { try await $0.prioritise(job.id) }
    }

    /// Deletes the download and its files (or, once imported, just takes it off the list).
    func remove(_ job: DownloadJob) async {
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

    /// Yours, or anyone's when you may delete from the library (web: `canRemove`).
    func mayRemove(_ job: DownloadJob) -> Bool {
        app.me?.permissions.delete == true || job.requestedBy == app.me?.username
    }

    /// Imported and still listed under Recently imported, that you may take off the list.
    var clearableFinished: [DownloadJob] { jobs.filter { $0.status == .imported && mayRemove($0) } }
    /// Failed, that you may delete.
    var clearableFailed: [DownloadJob] { jobs.filter { $0.status == .failed && mayRemove($0) } }
    /// Running, that you may pause.
    var pausable: [DownloadJob] { jobs.filter { $0.isRunning && mayRemove($0) } }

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

    /// From a sheet or detail screen: let it leave first, so the row is seen going.
    func removeAfterTransition(_ job: DownloadJob) {
        Task {
            try? await Task.sleep(for: Removals.afterTransition)
            await remove(job)
        }
    }

    func anotherSource(_ job: DownloadJob) async {
        do {
            let next = try await app.api { try await $0.anotherSource(job.id) }
            upsert(next)
            Haptics.success()
        } catch {
            Haptics.error()
            self.error = APIError.message(error)
        }
        await refresh()
    }

    private func act(_ op: @Sendable (any DeluneAPI) async throws -> Void) async {
        do {
            try await app.api(op)
        } catch {
            Haptics.error()
            self.error = APIError.message(error)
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

/// One sentence on where a job is, as the web UI says it (web/src/lib/downloads.ts describeJob).
enum JobDescription {
    private static let audioExtensions: Set<String> = [
        "flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape", "dsf",
    ]

    static func isAudio(_ name: String) -> Bool {
        audioExtensions.contains((name as NSString).pathExtension.lowercased())
    }

    static func describe(_ job: DownloadJob) -> String {
        let tracks = job.files.filter { isAudio($0.name) }
        let done = tracks.filter { $0.status == .done }.count
        let active = job.files.first { ![.waiting, .done, .failed, .cancelled].contains($0.status) }
        switch job.status {
        case .ready:
            return job.review == .checking || job.review == .waiting ? "Checking the files" : "Ready for review"
        case .cancelled:
            return "Stopped"
        case .imported:
            return "In your library"
        case .failed:
            if let error = job.error { return error }
            let failed = job.files.filter { $0.status == .failed }
            let count = failed.count == 1 ? "1 file" : "\(failed.count) files"
            if let reason = failed.first?.error { return "\(count) couldn't be downloaded: \(reason)" }
            return "\(count) couldn't be downloaded"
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
