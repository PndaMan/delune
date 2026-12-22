import Foundation
import Observation

/// What goes out to other people: live uploads (every second while something moves, else every
/// five), the period's history (every 30 s), and whether sharing is on.
@MainActor
@Observable
final class UploadsModel {
    var period: HistoryPeriod = .month
    private(set) var live: [SoulseekUpload] = []
    private(set) var history: TransferHistory?
    private(set) var sharing: SharingSummary?
    private(set) var loaded = false
    private(set) var error: String?
    /// Someone about to be blocked, waiting on a confirmation.
    private var app: AppModel { AppModel.shared }

    var sending: [SoulseekUpload] {
        live.filter { $0.status == .transferring || $0.status == .connecting }
            .sorted { $0.queuedAt < $1.queuedAt }
    }

    var moving: Bool { live.contains { $0.status == .transferring || $0.status == .connecting } }

    var queued: [SoulseekUpload] { live.filter { $0.status == .queued }.sorted { $0.queuedAt < $1.queuedAt } }

    /// Uploads that ended but are still in the live list.
    var hasFinished: Bool { live.contains { [.completed, .failed, .cancelled].contains($0.status) } }

    func clearFinished() async {
        do {
            try await app.api { try await $0.clearFinishedUploads() }
            live.removeAll { [.completed, .failed, .cancelled].contains($0.status) }
            Haptics.success()
        } catch {
            Haptics.error()
        }
        await loadLive()
    }

    /// Sharing off, nothing ever sent and nothing going: say so instead of empty charts.
    var notSharing: Bool {
        guard let sharing, let history else { return false }
        return !sharing.settings.enabled && history.allTimeUploadedBytes == 0 && live.isEmpty
    }

    func loadAll() async {
        async let a: Void = loadLive()
        async let b: Void = loadHistory()
        async let c: Void = loadSharing()
        _ = await (a, b, c)
        loaded = true
    }

    func loadLive() async {
        if let list = try? await app.api({ try await $0.uploads() }) {
            live = list.filter { Removals.shared.keeps("upload-\($0.id)") }
        }
    }

    func loadHistory() async {
        let period = period
        do {
            let fresh = try await app.api { try await $0.transferHistory(period) }
            // A slow answer for a period no longer picked is dropped.
            if period == self.period { history = fresh }
            error = nil
        } catch {
            if history == nil { self.error = APIError.message(error) }
        }
    }

    func loadSharing() async {
        if let summary = try? await app.api({ try await $0.sharingSummary() }) { sharing = summary }
    }

    /// While the Uploads part shows.
    func poll() async {
        await withTaskGroup(of: Void.self) { group in
            group.addTask {
                while !Task.isCancelled {
                    let moving = await self.moving
                    try? await Task.sleep(for: .seconds(moving ? 1 : 5))
                    if Task.isCancelled { return }
                    await self.loadLive()
                }
            }
            group.addTask {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(30))
                    if Task.isCancelled { return }
                    await self.loadHistory()
                    await self.loadSharing()
                }
            }
        }
    }

    func cancel(_ upload: SoulseekUpload) async {
        let id = upload.id
        let before = live
        await Removals.shared.run(
            "Couldn't cancel", id: "upload-\(id)",
            take: { live.removeAll { $0.id == id } },
            putBack: { live = before }
        ) {
            try await app.api { try await $0.cancelUpload(id) }
        }
        await loadLive()
    }

    /// Blocking is undoable, so it doesn't ask: their uploads stop showing at once, Undo for six
    /// seconds, and the server blocks them when the toast goes.
    func block(_ username: String) {
        let before = live
        Toasts.shared.undoable(
            "Blocked \(username)",
            apply: { live.removeAll { $0.username == username } },
            revert: { [weak self] in self?.live = before },
            commit: { [weak self] in
                try await AppModel.shared.api { try await $0.block(username) }
                await self?.loadSharing()
                await self?.loadLive()
            }
        )
    }
}

/// One day of traffic, for the chart.
struct TransferDay: Identifiable, Equatable {
    var date: Date
    var up: Int64
    var down: Int64
    var id: Date { date }
}

enum TransferDays {
    /// The hourly history summed into the last `days` days, oldest first, empty days included.
    static func days(_ hours: [TransferHour], count days: Int, now: Date = Date(), calendar: Calendar = .current) -> [TransferDay] {
        let today = calendar.startOfDay(for: now)
        let starts = (0..<days).reversed().compactMap { calendar.date(byAdding: .day, value: -$0, to: today) }
        var totals: [Date: (Int64, Int64)] = [:]
        for hour in hours {
            let day = calendar.startOfDay(for: Date(timeIntervalSince1970: TimeInterval(hour.hour)))
            let sum = totals[day] ?? (0, 0)
            totals[day] = (sum.0 + hour.uploadedBytes, sum.1 + hour.downloadedBytes)
        }
        return starts.map { TransferDay(date: $0, up: totals[$0]?.0 ?? 0, down: totals[$0]?.1 ?? 0) }
    }
}

/// Uploaded over downloaded, and what it says about us.
struct SeedRatio: Equatable {
    var up: Int64
    var down: Int64

    enum Standing: Equatable { case none, generous, fair, taking }

    var standing: Standing {
        if up == 0 && down == 0 { return .none }
        if down == 0 { return .generous }
        let ratio = Double(up) / Double(down)
        return ratio >= 1 ? .generous : (ratio >= 0.5 ? .fair : .taking)
    }

    /// "1.37", "∞" (uploads only) or "–" (nothing moved).
    var text: String {
        if up == 0 && down == 0 { return "–" }
        if down == 0 { return "∞" }
        return (Double(up) / Double(down)).formatted(.number.precision(.fractionLength(2)))
    }

    var verdict: String {
        switch standing {
        case .none: "Nothing has moved yet."
        case .generous: "Giving more than taking"
        case .fair: "You're giving back a fair share."
        case .taking: "You've taken more than you've given."
        }
    }
}
