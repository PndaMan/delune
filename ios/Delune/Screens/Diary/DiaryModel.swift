import Foundation
import Observation

/// Your diary, shared so Profile's count, the Diary, an album's page and the library album page
/// agree. Ratings live in Navidrome; this keeps what the server last said plus changes made here.
/// Reloads on the `diary` topic.
@MainActor
@Observable
final class DiaryModel {
    @OnePerLaunch static var shared = DiaryModel()

    private(set) var diary: Diary?
    private(set) var loaded = false
    private(set) var error: String?
    /// The server has no diary (404, older than it) or won't show one (403).
    private(set) var unavailable = false
    /// A rating call answered `cant-rate` since the last load.
    private(set) var cantRate = false

    private var app: AppModel { AppModel.shared }

    var entries: [DiaryEntry] { diary?.entries ?? [] }
    var months: [DiaryMonth] { DiaryMonth.group(entries) }
    var canRate: Bool { !cantRate && (diary?.canRate ?? true) }

    func refresh() async {
        do {
            var fresh = try await app.api { try await $0.diary() }
            // An entry being removed stays gone while its Undo is up.
            fresh.entries.removeAll { !Removals.shared.keeps(Self.removalID($0.id)) }
            diary = fresh
            cantRate = false
            loaded = true
            unavailable = false
            error = nil
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            if case .server(let status, _, _) = failed, status == 404 || status == 403 {
                unavailable = true
                loaded = true
                self.error = nil
                return
            }
            if !loaded { self.error = failed.localizedDescription }
        }
    }

    func entry(album albumID: String) -> DiaryEntry? { entries.first { $0.albumId == albumID } }

    /// Sets your album rating. The refreshed album, or nil when it didn't go.
    func rateAlbum(_ albumID: String, rating: Int) async -> DiaryAlbum? {
        do {
            let album = try await app.api { try await $0.rateAlbum(albumID, rating: rating) }
            apply(album)
            Haptics.success()
            return album
        } catch {
            failed(error)
            return nil
        }
    }

    func rateSong(_ songID: String, rating: Int) async -> Bool {
        do {
            try await app.api { try await $0.rateSong(songID, rating: rating) }
            return true
        } catch {
            failed(error)
            return false
        }
    }

    /// Log a library album by hand. The new entry goes to the top.
    func log(_ albumID: String) async -> DiaryEntry? {
        do {
            let entry = try await app.api { try await $0.logAlbum(albumID) }
            diary?.entries.removeAll { $0.id == entry.id }
            diary?.entries.insert(entry, at: 0)
            Haptics.success()
            return entry
        } catch {
            failed(error)
            return nil
        }
    }

    func setNote(_ entry: DiaryEntry, note: String?) async -> DiaryEntry? {
        let trimmed = note?.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleaned = (trimmed?.isEmpty ?? true) ? nil : trimmed
        do {
            let saved = try await app.api { try await $0.setDiaryNote(entry.id, note: cleaned) }
            if let index = diary?.entries.firstIndex(where: { $0.id == saved.id }) { diary?.entries[index] = saved }
            return saved
        } catch {
            failed(error)
            return nil
        }
    }

    /// Mail's delete: it leaves the diary at once with Undo, and the server hears when the toast
    /// goes. If the server says no it comes back, with why.
    func delete(_ entry: DiaryEntry) {
        guard let index = diary?.entries.firstIndex(of: entry) else { return }
        let id = entry.id
        let app = app
        Removals.shared.runWithUndo(
            "Removed from your diary", id: Self.removalID(id),
            take: { _ = diary?.entries.remove(at: index) },
            putBack: { [weak self] in
                guard let self, self.diary?.entries.contains(where: { $0.id == id }) == false else { return }
                self.diary?.entries.insert(entry, at: min(index, self.diary?.entries.count ?? 0))
            }
        ) {
            try await app.api { try await $0.deleteDiaryEntry(id) }
        }
    }

    static func removalID(_ id: String) -> String { "diary-\(id)" }

    func reset() {
        diary = nil
        loaded = false
        error = nil
        unavailable = false
        cantRate = false
    }

    /// A rating or note that didn't go says why (the stars snap back on their own).
    private func failed(_ error: any Error) {
        let failed = APIError.from(error)
        if failed.isCancelled { return }
        if failed.code == "cant-rate" { cantRate = true }
        Toasts.shared.error(failed.localizedDescription)
    }

    /// An album's fresh ratings onto its diary entries.
    private func apply(_ album: DiaryAlbum) {
        guard var entries = diary?.entries else { return }
        for index in entries.indices where entries[index].albumId == album.id {
            entries[index].rating = album.rating
            entries[index].suggested = album.rating == nil ? album.suggested : nil
        }
        diary?.entries = entries
    }
}

// MARK: - Pure parts (tested)

/// What a row of stars shows: your rating, a faded suggestion from your song average, or nothing.
enum StarDisplay: Equatable, Sendable {
    case rated(Int)
    case suggested(Int)
    case unrated

    /// Your rating wins; a suggestion only shows without one. 0 is Navidrome's "no rating".
    init(rating: Int?, suggested: Int?) {
        if let rating, (1...5).contains(rating) {
            self = .rated(rating)
        } else if let suggested, (1...5).contains(suggested) {
            self = .suggested(suggested)
        } else {
            self = .unrated
        }
    }

    var stars: Int {
        switch self {
        case .rated(let n), .suggested(let n): n
        case .unrated: 0
        }
    }

    var isFaded: Bool { if case .suggested = self { true } else { false } }

    /// The suggestion to set with Keep, if one is on offer.
    var keep: Int? { if case .suggested(let n) = self { n } else { nil } }

    /// "4 stars", "Suggested 4 stars", "Not rated".
    var spoken: String {
        switch self {
        case .rated(let n): n == 1 ? "1 star" : "\(n) stars"
        case .suggested(let n): n == 1 ? "Suggested 1 star" : "Suggested \(n) stars"
        case .unrated: "Not rated"
        }
    }
}

extension DiaryEntry {
    var stars: StarDisplay { StarDisplay(rating: rating, suggested: suggested) }
    var loggedDate: Date { Date(timeIntervalSince1970: TimeInterval(loggedAt)) }
}

extension DiaryAlbum {
    var stars: StarDisplay { StarDisplay(rating: rating, suggested: suggested) }
}

/// The diary's months, newest first: "December", or "December 2025" for another year.
struct DiaryMonth: Identifiable, Equatable, Sendable {
    /// "2026-12".
    var id: String
    var title: String
    var entries: [DiaryEntry]

    static func group(_ entries: [DiaryEntry], calendar: Calendar = .current, now: Date = Date()) -> [DiaryMonth] {
        let thisYear = calendar.component(.year, from: now)
        var months: [DiaryMonth] = []
        for entry in entries.sorted(by: { $0.loggedAt > $1.loggedAt }) {
            let parts = calendar.dateComponents([.year, .month], from: entry.loggedDate)
            let year = parts.year ?? thisYear
            let month = parts.month ?? 1
            let id = String(format: "%04d-%02d", year, month)
            if months.last?.id == id {
                months[months.count - 1].entries.append(entry)
            } else {
                let symbols = calendar.standaloneMonthSymbols
                let name = symbols.indices.contains(month - 1) ? symbols[month - 1] : String(month)
                months.append(DiaryMonth(id: id, title: year == thisYear ? name : "\(name) \(year)", entries: [entry]))
            }
        }
        return months
    }

    /// The big day number and the short weekday beside a row: ("17", "Wed").
    static func day(_ date: Date, calendar: Calendar = .current) -> (day: String, weekday: String) {
        let day = calendar.component(.day, from: date)
        let weekday = calendar.component(.weekday, from: date)
        let symbols = calendar.shortStandaloneWeekdaySymbols
        return (String(day), symbols.indices.contains(weekday - 1) ? symbols[weekday - 1] : "")
    }
}

/// Where a `/diary` link points: the Diary, or one album's page by its Navidrome id.
enum DiaryLink {
    /// nil for the Diary itself.
    static func albumID(path: String) -> String? {
        let bare = path.split(separator: "?", maxSplits: 1).first.map(String.init) ?? path
        let segments = bare.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) }
        guard segments.count >= 2, segments[0].lowercased() == "diary" else { return nil }
        let id = segments[1].trimmingCharacters(in: .whitespaces)
        return id.isEmpty ? nil : id
    }
}
