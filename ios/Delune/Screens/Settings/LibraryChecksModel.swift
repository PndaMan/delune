import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// What a check's row on Library shows.
enum CheckLight: Equatable {
    /// Nothing to say: an older server's check that only its own page asks for.
    case off
    /// Being read: how many so far, and how far it has got once that's known.
    case reading(found: Int, progress: CheckProgress?)
    case found(Int)
    /// Really checked, and nothing to fix.
    case clear
    /// It couldn't be checked. `found` is from the check before, if there was one.
    case failed(found: Int)

    /// A check that has an answer keeps showing it while the server looks again by itself, as its page does.
    /// `again`: someone asked for a new one. `unanswered`: the server didn't, so nobody knows how it's going.
    static func of(_ check: LibraryCheck?, again: Bool, unanswered: Bool) -> CheckLight {
        guard let check else { return unanswered ? .failed(found: 0) : .reading(found: 0, progress: nil) }
        if check.checking == true, check.checkedAt == nil || again {
            return unanswered ? .failed(found: check.found) : .reading(found: check.found, progress: check.progress)
        }
        if check.error != nil || check.checkedAt == nil { return .failed(found: check.found) }
        return check.found > 0 ? .found(check.found) : .clear
    }

    /// After the row's title, for VoiceOver.
    var spoken: String? {
        switch self {
        case .off: nil
        case .reading(let found, _) where found > 0: "checking, \(found.formatted()) found so far"
        case .reading(_, let progress): progress.map { "checking, \($0.percent)" } ?? "checking"
        case .found(let count): "\(count.formatted()) found"
        case .clear: "nothing to fix"
        case .failed(let found) where found > 0: "check failed, \(found.formatted()) found before"
        case .failed: "check failed"
        }
    }
}

extension LibraryChecks {
    /// From an older server's lists. Nil when it answered neither.
    init?(health: LibraryHealthReport?, splits: LibrarySplits?) {
        guard health != nil || splits != nil else { return nil }
        func check(_ list: some BackgroundCheck, _ found: Int) -> LibraryCheck {
            LibraryCheck(found: found, checking: list.checking, progress: list.progress, checkedAt: list.checkedAt, error: list.error)
        }
        let changes = (health?.trash ?? []).map { RecentChange(id: $0.id, createdAt: $0.createdAt, label: $0.label, mayUndo: $0.mayUndo) }
        self.init(
            albums: health.flatMap { $0.checkedAt == nil ? nil : $0.albums },
            duplicates: health.map { check($0, $0.checkedAt == nil ? $0.partialDuplicates.count : $0.duplicates.count) },
            splitAlbums: splits.map { check($0, $0.findings.count) },
            mixedQuality: health.map { check($0, $0.mixedQuality.count) },
            fixable: [], changes: changes, ignored: health?.ignored)
    }
}

extension CheckProgress {
    /// "42%". Never 100 while it's still going.
    var percent: String { "\(min(99, Int(fraction * 100)))%" }
}

/// Library's lights: how every check stands, in one small answer from the server's last checks.
@MainActor
@Observable
final class LibraryChecksModel {
    @OnePerLaunch static var shared = LibraryChecksModel()
    /// The one Fix all job in `LibraryJobs`, while it runs.
    static let fixAllID = "fix-all"

    var server = ServerRoute.app
    private(set) var checks: LibraryChecks?
    /// The server didn't answer the last time it was asked.
    private(set) var unanswered = false
    /// The server is from before this page's answer: no Fix all, and no light for tags and covers.
    private(set) var outdated = false
    /// Check again was asked for, and isn't done.
    private(set) var again = false
    /// Answers can come out of order, and only the last one asked for counts.
    @ObservationIgnored private(set) var asked = 0
    @ObservationIgnored private var answered = 0

    func load(again: Bool = false) async {
        asked += 1
        let turn = asked
        if again { self.again = true }
        do {
            let fresh = try await server.api { try await $0.libraryChecks(again: again) }
            show(fresh, turn)
        } catch {
            // The screen went away.
            if Task.isCancelled { return }
            guard APIError.from(error).needsNewerServer else {
                if turn > answered {
                    answered = turn
                    unanswered = true
                    self.again = false
                }
                return
            }
            outdated = true
            // What the page always asked it: the lists behind three of the lights, and Recent changes. Tags and
            // covers waits for its own page, and there's no Fix all.
            async let health = try? server.api { try await $0.libraryHealth() }
            async let splits = try? server.api { try await $0.librarySplits() }
            if let old = LibraryChecks(health: await health, splits: await splits) { show(old, turn, outdated: true) }
        }
    }

    private func show(_ fresh: LibraryChecks, _ turn: Int, outdated: Bool = false) {
        guard turn > answered else { return }
        answered = turn
        withAnimation(.smooth) {
            checks = fresh
            unanswered = false
            self.outdated = outdated
            if !fresh.checking { again = false }
        }
    }

    func light(_ check: KeyPath<LibraryChecks, LibraryCheck?>) -> CheckLight {
        let check = checks?[keyPath: check]
        return outdated && check == nil ? .off : .of(check, again: again, unanswered: unanswered)
    }

    /// The albums Fix all asked about: exactly those are fixed, whatever a check finds while the question is up.
    private(set) var asking: [String] = []

    func ask() { asking = fixable }

    /// Fix all's findings, once every light has settled: none before, and none when nothing can be fixed.
    var fixable: [String] {
        guard let checks, !unanswered, !outdated else { return [] }
        let reading = checks.lights.contains {
            if case .reading = CheckLight.of($0, again: again, unanswered: false) { true } else { false }
        }
        return reading ? [] : checks.fixable
    }
}
