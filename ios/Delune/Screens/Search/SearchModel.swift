import Foundation
import Observation

/// One search: the Soulseek stream (`/api/v1/search`, SSE) and, for typed words, Deezer's
/// catalogue (`/api/v1/music/search`) alongside.
@MainActor
@Observable
final class SearchModel {
    enum Status: Equatable { case idle, running, done, failed }

    enum Sort: String, CaseIterable, Identifiable {
        case quality, speed, tracks
        var id: String { rawValue }
        var label: String {
            switch self {
            case .quality: "Best quality"
            case .speed: "Fastest"
            case .tracks: "Most tracks"
            }
        }
    }

    var text = ""
    private(set) var query: String? = nil
    private(set) var status: Status = .idle
    private(set) var candidates: [Candidate] = []
    private(set) var visible: [Candidate] = []
    private(set) var resolved: ResolvedLink? = nil
    private(set) var searchedFor: String? = nil
    private(set) var peers = 0
    private(set) var error: String? = nil
    private(set) var errorCode: String? = nil
    private(set) var albums: [AlbumHit] = []

    var sort: Sort = .quality { didSet { resort() } }
    var losslessOnly = false { didSet { resort() } }

    @ObservationIgnored private var task: Task<Void, Never>? = nil
    @ObservationIgnored private var musicTask: Task<Void, Never>? = nil

    private var app: AppModel { AppModel.shared }

    func submit(_ raw: String) {
        let q = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return }
        text = q
        cancel()
        query = q
        status = .running
        task = Task { await run(q, retry: true) }
    }

    func clear() {
        cancel()
        text = ""
        query = nil
        status = .idle
    }

    private func cancel() {
        task?.cancel()
        musicTask?.cancel()
        candidates = []
        visible = []
        resolved = nil
        searchedFor = nil
        peers = 0
        error = nil
        errorCode = nil
        albums = []
    }

    private func run(_ q: String, retry: Bool) async {
        let classification = try? await app.api { try await $0.classify(q) }
        let isLink = classification?.isLink ?? Self.looksLikeLink(q)
        if Task.isCancelled { return }
        if !isLink { searchCatalogue(q) }
        guard let client = app.client else { return }

        var pending: [Candidate] = []
        var lastFlush = Date.distantPast
        func flush() {
            guard !pending.isEmpty else { return }
            candidates.append(contentsOf: pending)
            pending.removeAll()
            resort()
            lastFlush = Date()
        }

        do {
            for try await event in client.search(q) {
                if Task.isCancelled { return }
                switch event {
                case .resolved(let link):
                    resolved = link
                case .started(let words, _):
                    searchedFor = words
                case .candidates(let items):
                    pending.append(contentsOf: items)
                    peers += 1
                    // A burst of answers re-renders a few times a second, not once per person.
                    if Date().timeIntervalSince(lastFlush) > 0.25 { flush() }
                case .finished(let total, _):
                    flush()
                    peers = max(peers, total)
                    status = .done
                case .failed(let failure):
                    flush()
                    error = failure.message
                    errorCode = failure.code
                    status = .failed
                case .unknown:
                    break
                }
            }
            flush()
            if status == .running { status = .done }
        } catch {
            if Task.isCancelled { return }
            flush()
            let failure = APIError.from(error)
            if failure == .unauthorized, retry {
                await app.handleUnauthorized()
                if app.phase == .ready, !Task.isCancelled { await run(q, retry: false) }
                return
            }
            self.error = failure == .offline ? "Lost the connection to your server." : failure.localizedDescription
            errorCode = failure.code
            status = .failed
        }
    }

    private func searchCatalogue(_ q: String) {
        musicTask = Task {
            guard let found = try? await app.api({ try await $0.musicSearch(q) }), !Task.isCancelled else { return }
            albums = Self.albums(found, for: q)
        }
    }

    /// Deezer's albums, the named artist's first when the search names one (web: search-page.tsx).
    static func albums(_ found: MusicSearch, for query: String) -> [AlbumHit] {
        let q = key(query)
        let artist = found.artists.first { a in
            let name = key(a.name)
            return name.count >= 2 && (q == name || (name.count >= 3 && q.hasPrefix(name)))
        }?.name
        guard let artist else { return Array(found.albums.prefix(12)) }
        let theirs = found.albums.filter { $0.artist.lowercased() == artist.lowercased() }
        return Array((theirs.isEmpty ? found.albums : theirs).prefix(12))
    }

    private static func key(_ text: String) -> String {
        text.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil)
            .lowercased()
            .filter { $0.isLetter || $0.isNumber }
    }

    static func looksLikeLink(_ q: String) -> Bool {
        let lower = q.lowercased()
        return lower.hasPrefix("http://") || lower.hasPrefix("https://") || lower.hasPrefix("spotify:")
    }

    // MARK: Sorting

    private func resort() {
        let pool = losslessOnly ? candidates.filter { $0.tier >= .lossless } : candidates
        visible = pool.sorted(by: Self.comparator(sort, typical: Self.typicalTracks(candidates)))
    }

    /// The median track count: what a complete copy of this album probably has.
    static func typicalTracks(_ results: [Candidate]) -> Int {
        guard !results.isEmpty else { return 1 }
        let counts = results.map(\.audioFiles).sorted()
        return max(1, counts[counts.count / 2])
    }

    private static func looksComplete(_ c: Candidate, _ typical: Int) -> Bool {
        c.audioFiles >= min(typical, max(1, typical * 6 / 10))
    }

    /// Mirrors web/src/lib/quality.ts compareBest: lossless, complete, resolution, consistency, availability.
    static func comparator(_ sort: Sort, typical: Int) -> (Candidate, Candidate) -> Bool {
        func best(_ a: Candidate, _ b: Candidate) -> Bool {
            let la = a.tier >= .lossless, lb = b.tier >= .lossless
            if la != lb { return la }
            let ca = looksComplete(a, typical), cb = looksComplete(b, typical)
            if ca != cb { return ca }
            if a.qualityRank != b.qualityRank { return a.qualityRank > b.qualityRank }
            if a.mixedQuality != b.mixedQuality { return !a.mixedQuality }
            if a.freeSlot != b.freeSlot { return a.freeSlot }
            if a.queueLength != b.queueLength { return a.queueLength < b.queueLength }
            if a.avgSpeed != b.avgSpeed { return a.avgSpeed > b.avgSpeed }
            return a.id < b.id
        }
        switch sort {
        case .quality:
            return best
        case .speed:
            return { a, b in
                if a.freeSlot != b.freeSlot { return a.freeSlot }
                if a.queueLength != b.queueLength { return a.queueLength < b.queueLength }
                if a.avgSpeed != b.avgSpeed { return a.avgSpeed > b.avgSpeed }
                return best(a, b)
            }
        case .tracks:
            return { a, b in a.audioFiles != b.audioFiles ? a.audioFiles > b.audioFiles : best(a, b) }
        }
    }
}
