import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// What Split albums shows, shared by the list and an album's page so a fix shows on both.
@MainActor
@Observable
final class SplitAlbumsModel {
    @OnePerLaunch static var shared = SplitAlbumsModel()

    private(set) var report: LibrarySplits?
    private(set) var error: String?
    /// The server is checking again (pull to refresh, or its own result was old).
    private(set) var checking = false

    func load(_ app: AppModel, again: Bool = false) async {
        if again { checking = true }
        do {
            let fresh = try await app.api { try await $0.librarySplits(again: again) }
            withAnimation(.smooth) {
                report = fresh
                checking = fresh.checking == true
            }
            error = nil
        } catch {
            checking = false
            // The screen went away; anything else ends the loading with why.
            if Task.isCancelled { return }
            self.error = APIError.message(error)
        }
    }

    func finding(_ id: String) -> SplitFinding? { report?.findings.first { $0.id == id } }

    /// Fix one album: the row shows Fixing at once and the toast offers Undo. If it changed since
    /// the check, that album alone is checked again and leaves the list when it's already fixed.
    /// One spelt two ways keeps the name picked, `keep`.
    func fix(_ finding: SplitFinding, keep: String? = nil, after: String? = nil, _ app: AppModel) {
        LibraryJobs.shared.run([finding.id]) { try await $0.fixSplit(finding.id, keep: keep, after: after) } done: { _ in
            self.report?.findings.removeAll { $0.id == finding.id }
        } failed: { error in
            if error.code == "changed" { Task { await self.recheck(finding.id, app) } }
        }
    }

    /// Admins: every album listed, as one job with one Undo.
    func fixAll(_ findings: [SplitFinding], _ app: AppModel) {
        let ids = findings.map(\.id)
        LibraryJobs.shared.run(ids) { try await $0.fixSplitsAll(ids) } done: { _ in
            self.report?.findings.removeAll { ids.contains($0.id) }
        }
    }

    /// Checks one album again, so a stale row goes or shows what it is now.
    func recheck(_ id: String, _ app: AppModel) async {
        guard let fresh = try? await app.api({ try await $0.recheckSplit(id) }) else { return }
        withAnimation(.smooth) { report = fresh }
        if fresh.findings.contains(where: { $0.id == id }) == false { LibraryJobs.shared.clear(id) }
    }

    /// The split to show after `id` is fixed: the next one down the list not already fixing, else
    /// the one above, else none (back to the list). Mail's "show next message" after a delete.
    static func next(after id: String, in findings: [SplitFinding], skipping: (String) -> Bool = { _ in false }) -> SplitFinding? {
        guard let index = findings.firstIndex(where: { $0.id == id }) else { return nil }
        let ready = findings.map { $0.blocked == nil && !skipping($0.id) }
        let after = findings.indices[(index + 1)...].first { ready[$0] }
        return (after ?? findings.indices[..<index].last { ready[$0] }).map { findings[$0] }
    }

    /// Demo screens start from their fixture without a request.
    func reset() {
        report = nil
        error = nil
        checking = false
    }
}
