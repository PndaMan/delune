import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Library fixes on the phone, the way Downloads starts a hunt: the rows go to Fixing at once, the
/// server runs the fix as a job, and the person may leave the screen. When the job ends a toast
/// says what changed, with Undo (the job's trash batch); a failure puts the row back with why.
///
///     LibraryJobs.shared.run([finding.id]) { try await $0.fixHealth(finding.id) } done: { _ in
///         report?.findings.removeAll { $0.id == finding.id }
///     }
@MainActor
@Observable
final class LibraryJobs {
    @OnePerLaunch static var shared = LibraryJobs()

    var server = ServerRoute.app
    /// Findings, albums or batches a job is working on.
    private(set) var fixing: Set<String> = []
    /// Why a fix didn't go, by finding id. Cleared when it's tried again.
    private(set) var reasons: [String: String] = [:]
    /// How far a running job has got, by its first id.
    private var running: [String: CheckProgress] = [:]
    /// Counts jobs that ended, so screens showing the library read it again.
    private(set) var ended = 0

    func isFixing(_ id: String) -> Bool { fixing.contains(id) }
    /// How far the job started with `id` first has got, once the server says.
    func progress(_ id: String) -> CheckProgress? { running[id] }
    func reason(_ id: String) -> String? { reasons[id] }
    func clear(_ id: String) { reasons[id] = nil }

    /// Marks `ids` as fixing at once, starts the job and follows it to the end in a task of its
    /// own. `toast`: say what it did, with Undo.
    @discardableResult
    func run(
        _ ids: [String],
        toast: Bool = true,
        _ start: @escaping @Sendable (any DeluneAPI) async throws -> LibraryJob,
        done: @escaping @MainActor (LibraryJob) -> Void = { _ in },
        failed: @escaping @MainActor (APIError) -> Void = { _ in }
    ) -> Task<LibraryJob?, Never> {
        withAnimation(.smooth) {
            for id in ids {
                fixing.insert(id)
                reasons[id] = nil
            }
        }
        Haptics.impact()
        let server = server
        return Task { @MainActor in
            do {
                let job = try await server.api { api in
                    try await api.jobEnded(try await start(api)) { job in await self.follow(ids.first, job.progress) }
                }
                withAnimation(.smooth) {
                    self.fixing.subtract(ids)
                    self.follow(ids.first, nil)
                    done(job)
                }
                self.ended += 1
                Haptics.success()
                if toast { self.announce(job) }
                return job
            } catch {
                let error = APIError.from(error)
                withAnimation(.smooth) {
                    self.fixing.subtract(ids)
                    self.follow(ids.first, nil)
                    for id in ids { self.reasons[id] = APIError.message(error) }
                    failed(error)
                }
                self.ended += 1
                Haptics.error()
                return nil
            }
        }
    }

    private func follow(_ id: String?, _ progress: CheckProgress?) {
        if let id { running[id] = progress }
    }

    /// Puts a job's changes back. Undoing twice is harmless: the second changes nothing.
    func undo(_ batch: String) {
        run([batch], toast: false) { try await $0.restoreTrash(batch) } done: { job in
            if !job.left.isEmpty {
                Toasts.shared.show("\(Format.plural(job.left.count, "file")) couldn't go back")
            }
        } failed: { error in
            Toasts.shared.error(APIError.message(error))
        }
    }

    /// What a finished job did, with Undo.
    private func announce(_ job: LibraryJob) {
        guard let batch = job.batch, job.fixed > 0 else {
            if job.skipped > 0 { Toasts.shared.show("Changed since the check, so left alone") }
            return
        }
        Toasts.shared.show(Self.message(job), action: ("Undo", { [weak self] in self?.undo(batch) }))
    }

    /// "Kept the best copy of Kid A by Radiohead", or "Tidied 12 albums" for several. Fix all says how
    /// many it left alone.
    static func message(_ job: LibraryJob) -> String {
        if job.kind == "fix-all", job.fixed + job.skipped > 1 {
            let all = Format.plural(job.fixed + job.skipped, "album")
            return job.skipped > 0 ? "Fixed \(job.fixed) of \(all)" : "Fixed \(all)"
        }
        return job.fixed > 1 ? "Tidied \(Format.plural(job.fixed, "album"))" : job.label
    }

    /// Demo screens: rows that are fixing, without a server.
    func pretend(_ ids: [String], _ progress: CheckProgress? = nil) {
        fixing.formUnion(ids)
        follow(ids.first, progress)
    }
}
