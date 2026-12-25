import Foundation
import Observation

/// One song inside someone's folder that matches what was typed.
struct SongHit: Identifiable, Hashable, Sendable {
    var candidate: Candidate
    var file: CandidateFile
    var id: String { candidate.id + "\u{1F}" + file.path }
    var title: String { Format.trackTitle(file.name) }
}

/// One search: the Soulseek stream (`/api/v1/search`, SSE) and, for typed words, Deezer's
/// catalogue (`/api/v1/music/search`) alongside. Also the type-ahead while typing, recent
/// searches, and the result filters (web: search-page.tsx, mobile-filters.tsx).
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

    /// What the results show: everything, just copies of albums, or single songs.
    enum Kind: String, CaseIterable, Identifiable {
        case all, albums, songs
        var id: String { rawValue }
    }

    // MARK: State

    /// The field. Typing shows the type-ahead; submitting searches.
    var text = "" { didSet { if text != oldValue { textChanged() } } }
    private(set) var query: String? = nil
    private(set) var status: Status = .idle
    private(set) var candidates: [Candidate] = []
    private(set) var visible: [Candidate] = []
    private(set) var tracks: [SongHit] = []
    private(set) var resolved: ResolvedLink? = nil
    private(set) var searchedFor: String? = nil
    /// What was typed, when the server searched for it with typos fixed instead (`query`).
    private(set) var correctedFrom: String? = nil
    /// Searching for the words as typed, without fixing typos.
    private(set) var exact = false
    private(set) var peers = 0
    private(set) var error: String? = nil
    private(set) var errorCode: String? = nil
    /// Deezer's albums for the words searched, the named artist's first.
    private(set) var albums: [AlbumHit] = []
    /// The artist the words name, if they name one.
    private(set) var artist: ArtistHit? = nil
    /// When the server started searching, and how long it allows.
    private(set) var startedAt: Date? = nil
    private(set) var timeout: Double = 20

    /// Type-ahead: the catalogue's artists and albums for what's being typed.
    private(set) var suggestions: MusicSearch? = nil
    private(set) var recents: [String] = []

    // MARK: Filters

    var kind: Kind = .all
    var sort: Sort = .quality { didSet { resort() } }
    /// One quality tier, or every tier.
    var tier: QualityTier? = nil { didSet { resort() } }
    /// Only people with a free upload slot.
    var readyOnly = false { didSet { resort() } }
    var codecs: Set<Codec> = [] { didSet { resort() } }
    /// Words to keep; `-word` drops results that have it.
    var filterText = "" { didSet { resort() } }
    private(set) var hidden: Set<String> = []
    /// Results per tier, after every filter except the tier itself.
    private(set) var tierCounts: [QualityTier: Int] = [:]
    /// Formats among all results, most common first.
    private(set) var codecCounts: [Codec] = []

    /// A song to open on its own page (a song row's long-press).
    var openSong: SongRef?
    /// A copy to open as itself, where a tap opens the library's album (a copy row's long-press).
    var openCopy: Candidate?
    /// The song of a library album this search is to fill in.
    var gap: SongGap?

    /// A copy's download waiting on "Download anyway".
    var repeatDownload: RepeatDownload?

    var filtersActive: Bool { tier != nil || readyOnly || !codecs.isEmpty || sort != .quality || !filterText.isEmpty }

    @ObservationIgnored private var task: Task<Void, Never>? = nil
    /// Answers waiting to be shown, so a burst re-renders a few times a second.
    @ObservationIgnored private var pending: [Candidate] = []
    @ObservationIgnored private var lastFlush = Date.distantPast
    /// Shows whatever's still waiting once answers go quiet.
    @ObservationIgnored private var trailingFlush: Task<Void, Never>? = nil
    @ObservationIgnored private var musicTask: Task<Void, Never>? = nil
    @ObservationIgnored private var suggestTask: Task<Void, Never>? = nil

    private var app: AppModel { AppModel.shared }

    init() {
        hidden = Set(UserDefaults.standard.stringArray(forKey: Self.hiddenKey) ?? [])
        recents = loadRecents()
    }

    // MARK: Searching

    /// Typing (not yet submitted): show suggestions.
    var isTyping: Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return !trimmed.isEmpty && trimmed != query
    }

    /// `exact`: search for the words as typed, without fixing typos.
    func submit(_ raw: String, exact: Bool = false) {
        let q = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return }
        cancel()
        query = q
        text = q
        self.exact = exact
        status = .running
        startedAt = Date()
        remember(q)
        task = Task { await run(q, retry: true) }
    }

    /// Back from a fixed typo to the words as typed.
    /// A link from someone who can't search Soulseek: only a search reads links.
    static let catalogueOnly = "catalogue-only"

    func undoFix() {
        guard let typed = correctedFrom else { return }
        submit(typed, exact: true)
    }

    func clear() {
        cancel()
        query = nil
        text = ""
        status = .idle
    }

    private func cancel() {
        task?.cancel()
        trailingFlush?.cancel()
        trailingFlush = nil
        pending = []
        lastFlush = .distantPast
        musicTask?.cancel()
        suggestTask?.cancel()
        candidates = []
        visible = []
        tracks = []
        resolved = nil
        searchedFor = nil
        correctedFrom = nil
        exact = false
        peers = 0
        error = nil
        errorCode = nil
        albums = []
        artist = nil
        startedAt = nil
        suggestions = nil
        kind = .all
        tier = nil
        readyOnly = false
        codecs = []
        filterText = ""
        sort = .quality
    }

    /// How far along the search is (0...1), for the moon. Full once it's done.
    func progress(at now: Date) -> Double {
        switch status {
        case .idle: return 0
        case .done, .failed: return 1
        case .running:
            guard let startedAt else { return 0.04 }
            return min(0.97, max(0.04, now.timeIntervalSince(startedAt) / max(timeout, 1)))
        }
    }

    private func run(_ q: String, retry: Bool) async {
        // The search starts now. Whether the words are a link only matters to the
        // catalogue lookup beside it, so that's checked alongside, not first.
        if !Self.looksLikeLink(q) {
            musicTask?.cancel()
            musicTask = Task {
                let classification = try? await app.api { try await $0.classify(q) }
                // A typo fix that arrived first already looked up the fixed words.
                guard !Task.isCancelled, classification?.isLink != true, correctedFrom == nil else { return }
                searchCatalogue(q)
            }
        }
        if Task.isCancelled { return }
        guard let client = app.client else {
            // Signed out or not paired yet: say so rather than spin.
            error = APIError.offline.localizedDescription
            errorCode = nil
            status = .failed
            return
        }
        if !GetAbilities(app.me).searchSoulseek {
            // The server refuses Soulseek without the search permission: the catalogue alone,
            // where Ask for it stands in for Get best copy. A link can only be read by a search.
            if Self.looksLikeLink(q) {
                error = "Search for it by name."
                errorCode = Self.catalogueOnly
                status = .failed
                return
            }
            var waited: Task<Void, Never>?
            while let current = musicTask, current != waited {
                waited = current
                await current.value
            }
            if Task.isCancelled { return }
            status = .done
            return
        }

        do {
            for try await event in client.search(q, exact: exact) {
                if Task.isCancelled { return }
                switch event {
                case .resolved(let link):
                    resolved = link
                    if !candidates.isEmpty { resort() }
                case .started(let words, let seconds, let typed):
                    searchedFor = words
                    // Typos fixed: the results, title and field are for the fix.
                    if let typed, correctedFrom == nil {
                        correctedFrom = typed
                        query = words
                        text = words
                        searchCatalogue(words)
                    }
                    startedAt = Date()
                    timeout = Double(max(seconds, 1))
                case .candidates(let items):
                    pending.append(contentsOf: items)
                    peers += 1
                    // A burst of answers re-renders a few times a second, not once per person,
                    // and the last of a burst still shows when nobody else answers for a while.
                    if Date().timeIntervalSince(lastFlush) > 0.25 {
                        flush()
                    } else if trailingFlush == nil {
                        trailingFlush = Task { [weak self] in
                            try? await Task.sleep(for: .milliseconds(300))
                            guard !Task.isCancelled else { return }
                            self?.flush()
                        }
                    }
                case .finished(let total, _):
                    flush()
                    peers = max(peers, total)
                    status = .done
                case .failed(let failure):
                    flush()
                    error = APIError.line(status: 0, code: failure.code, message: failure.message)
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
            if failure.isCancelled { return }
            self.error = failure.localizedDescription
            errorCode = failure.code
            status = .failed
        }
    }

    private func flush() {
        trailingFlush?.cancel()
        trailingFlush = nil
        guard !pending.isEmpty else { return }
        candidates.append(contentsOf: pending)
        pending.removeAll()
        resort()
        lastFlush = Date()
    }

    private func searchCatalogue(_ q: String) {
        musicTask?.cancel()
        let exact = exact
        musicTask = Task {
            guard q.count >= 2, let found = try? await app.api({ try await $0.musicSearch(q, exact: exact) }), !Task.isCancelled else { return }
            albums = Self.albums(found, for: q)
            artist = Self.artist(found, for: q)
        }
    }

    // MARK: Type-ahead

    private func textChanged() {
        suggestTask?.cancel()
        guard isTyping else {
            if text.isEmpty {
                suggestions = nil
                // The field's clear button (or Cancel): back to Search as it opens, results gone.
                if query != nil || status != .idle { clear() }
            }
            return
        }
        let q = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard q.count >= 2, !Self.looksLikeLink(q) else {
            suggestions = nil
            return
        }
        suggestTask = Task {
            try? await Task.sleep(for: .milliseconds(220))
            if Task.isCancelled { return }
            guard let found = try? await app.api({ try await $0.musicSearch(q) }), !Task.isCancelled else { return }
            suggestions = found
        }
    }

    /// The type-ahead's albums: the named artist's first, at most six.
    var suggestedAlbums: [AlbumHit] {
        guard let suggestions else { return [] }
        return Array(Self.albums(suggestions, for: text).prefix(6))
    }

    var suggestedArtists: [ArtistHit] {
        Array((suggestions?.artists ?? []).prefix(3))
    }

    // MARK: Recent searches

    private var recentsKey: String { "delune.recent-searches.\(app.me?.username ?? "")" }

    private func loadRecents() -> [String] {
        UserDefaults.standard.stringArray(forKey: recentsKey) ?? (DemoMode.isOn ? Self.demoRecents : [])
    }

    private static let demoRecents = ["boards of canada", "phoebe bridgers punisher", "burial untrue"]

    private func remember(_ q: String) {
        recents = Self.remembering(q, in: recents)
        // Screenshot runs keep the demo's recents as they are.
        if DemoMode.screen == nil { UserDefaults.standard.set(recents, forKey: recentsKey) }
    }

    func forget(_ q: String) {
        recents.removeAll { $0 == q }
        UserDefaults.standard.set(recents, forKey: recentsKey)
    }

    /// Newest first, no repeats (ignoring case), at most six.
    nonisolated static func remembering(_ q: String, in list: [String]) -> [String] {
        Array(([q] + list.filter { $0.lowercased() != q.lowercased() }).prefix(6))
    }

    // MARK: Hiding people

    private static let hiddenKey = "delune.hidden-users"

    func setHidden(_ username: String, _ hide: Bool) {
        if hide { hidden.insert(username) } else { hidden.remove(username) }
        // Screenshots hide people for one screen only.
        if DemoMode.screen == nil { UserDefaults.standard.set(Array(hidden), forKey: Self.hiddenKey) }
        resort()
    }

    /// People hidden who'd otherwise show up in these results.
    var hiddenHere: [String] {
        Set(candidates.map(\.username)).intersection(hidden).sorted()
    }

    // MARK: What the results are about

    /// The album "Get best copy" goes after: the pasted link's, a catalogue album the words name,
    /// or (when no artist is named) the top copy's.
    var bestCopyTarget: BestCopyTarget? {
        if let link = resolved {
            guard !link.isPlaylist, let artist = link.artist else { return nil }
            if link.kind == "album" { return BestCopyTarget(artist: artist, album: link.album ?? link.title, year: link.year) }
            if link.kind == "track", let album = link.album { return BestCopyTarget(artist: artist, album: album, year: link.year) }
            return nil
        }
        if let hit = Self.namedAlbum(albums, words: searchedFor ?? query ?? "", artist: artist?.name) {
            return BestCopyTarget(artist: hit.artist, album: hit.title, year: hit.year, cover: hit.cover)
        }
        if artist == nil, let top = visible.first, let parent = top.parent {
            return BestCopyTarget(artist: parent, album: Format.albumName(top.title))
        }
        return nil
    }

    /// The catalogue album the words name. When they name an artist too, only one of theirs: "Pink Floyd
    /// Money" is a song search, not someone else's album called Money (which Fetch with would then miss).
    nonisolated static func namedAlbum(_ albums: [AlbumHit], words: String, artist: String?) -> AlbumHit? {
        let q = key(words)
        return albums.first { hit in
            key(hit.title).count >= 2 && q.contains(key(hit.title))
                && (artist.map { hit.artist.lowercased() == $0.lowercased() } ?? true)
        }
    }

    /// Soulseek has no copy: nobody shares it, or it couldn't be asked (no account, no connection).
    /// Either way the downloader is what's left.
    var soulseekEmpty: Bool { Self.soulseekEmpty(status, copies: candidates.count) }

    nonisolated static func soulseekEmpty(_ status: Status, copies: Int) -> Bool {
        (status == .done || status == .failed) && copies == 0
    }

    /// "12 releases", or what's happening while it runs.
    var statusLine: String {
        let releases = Format.plural(candidates.count, "release")
        switch status {
        case .idle, .failed:
            return ""
        case .running:
            if resolved == nil, Self.looksLikeLink(query ?? "") { return "Reading the link\u{2026}" }
            if candidates.isEmpty {
                if let words = searchedFor, words.lowercased() != (query ?? "").lowercased(), !Self.looksLikeLink(query ?? "") {
                    return "Trying \u{201C}\(words)\u{201D}"
                }
                return "Asking Soulseek\u{2026}"
            }
            return releases
        case .done:
            // The empty state says it on its own.
            if candidates.isEmpty { return "" }
            return visible.count != candidates.count ? "\(visible.count) of \(releases)" : releases
        }
    }

    // MARK: Catalogue matching

    /// Deezer's albums, the named artist's first when the search names one (web: search-page.tsx).
    nonisolated static func albums(_ found: MusicSearch, for query: String) -> [AlbumHit] {
        guard let artist = artist(found, for: query)?.name else { return Array(found.albums.prefix(12)) }
        let theirs = found.albums.filter { $0.artist.lowercased() == artist.lowercased() }
        let rest = found.albums.filter { $0.artist.lowercased() != artist.lowercased() }
        return Array((theirs.isEmpty ? found.albums : theirs + rest).prefix(12))
    }

    /// The artist the words start with, if any.
    nonisolated static func artist(_ found: MusicSearch, for query: String) -> ArtistHit? {
        let q = key(query)
        return found.artists.first { a in
            let name = key(a.name)
            return name.count >= 2 && (q == name || (name.count >= 3 && q.hasPrefix(name)))
        }
    }

    nonisolated static func key(_ text: String) -> String {
        text.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil)
            .lowercased()
            .filter { $0.isLetter || $0.isNumber }
    }

    nonisolated static func words(_ text: String) -> [String] {
        text.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil)
            .lowercased()
            .split { !($0.isLetter || $0.isNumber) }
            .map(String.init)
    }

    nonisolated static func looksLikeLink(_ q: String) -> Bool {
        let lower = q.lowercased()
        return lower.hasPrefix("http://") || lower.hasPrefix("https://") || lower.hasPrefix("spotify:")
    }

    // MARK: Filtering and sorting

    private func resort() {
        let words = filterText.lowercased().split(separator: " ").map(String.init)
        let base = candidates.filter { c in
            !hidden.contains(c.username)
                && (!readyOnly || c.freeSlot)
                && (codecs.isEmpty || codecs.contains(c.quality?.codec ?? .unknown))
                && Self.matches(c, words)
        }
        tierCounts = Dictionary(grouping: base, by: \.tier).mapValues(\.count)
        let pool = tier.map { t in base.filter { $0.tier == t } } ?? base
        visible = pool.sorted(by: Self.comparator(sort, full: FullRelease(candidates, link: resolved)))
        let counted = Dictionary(grouping: candidates.compactMap { $0.quality?.codec }, by: { $0 }).mapValues(\.count)
        codecCounts = counted.keys.sorted { a, b in
            counted[a, default: 0] != counted[b, default: 0] ? counted[a, default: 0] > counted[b, default: 0] : a.rawValue < b.rawValue
        }
        tracks = Self.trackHits(visible, query: searchedFor ?? query ?? "")
    }

    /// The text filter: every word must appear in artist, folder or sharer; `-word` must not.
    nonisolated static func matches(_ c: Candidate, _ words: [String]) -> Bool {
        guard !words.isEmpty else { return true }
        let haystack = "\(c.parent ?? "") \(c.folder) \(c.username)".lowercased()
        return words.allSatisfy { word in
            if word.hasPrefix("-") {
                let w = String(word.dropFirst())
                return w.isEmpty || !haystack.contains(w)
            }
            return haystack.contains(word)
        }
    }

    /// Songs whose every title word is in the query, with the query's other words in the folder
    /// path; the best quality first, then ready ones (web: search-kinds.ts).
    nonisolated static func trackHits(_ candidates: [Candidate], query: String) -> [SongHit] {
        let q = words(query)
        guard q.count >= 2 else { return [] }
        let querySet = Set(q)
        var hits: [SongHit] = []
        for c in candidates {
            let folder = Set(words("\(c.parent ?? "") \(c.folder)"))
            for file in c.audio {
                let title = Set(words(Format.trackTitle(file.name)))
                guard !title.isEmpty, title.isSubset(of: querySet), title.count < querySet.count else { continue }
                let rest = q.filter { !title.contains($0) }
                guard rest.allSatisfy({ folder.contains($0) }) else { continue }
                hits.append(SongHit(candidate: c, file: file))
            }
        }
        // The best copy of the song first (its own quality, not its folder's), then
        // whoever can send it soonest.
        return hits.sorted { a, b in
            let (ta, tb) = (QualityTier(a.file.quality), QualityTier(b.file.quality))
            if ta != tb { return ta > tb }
            if a.candidate.freeSlot != b.candidate.freeSlot { return a.candidate.freeSlot }
            return a.id < b.id
        }
    }

    /// The median track count: what a complete copy of this album probably has.
    nonisolated static func typicalTracks(_ results: [Candidate]) -> Int {
        guard !results.isEmpty else { return 1 }
        let counts = results.map(\.audioFiles).sorted()
        return max(1, counts[counts.count / 2])
    }

    /// How many of a full release's tracks a folder has, capped so bonus tracks don't count.
    nonisolated private static func coverage(_ c: Candidate, _ full: FullRelease) -> Int {
        min(c.audioFiles, max(1, full.tracks))
    }

    nonisolated static func comparator(_ sort: Sort, typical: Int) -> (Candidate, Candidate) -> Bool {
        comparator(sort, full: FullRelease(tracks: typical, known: false))
    }

    /// Mirrors `Candidate::compare_with` in delune-core and web `compareBest`: full albums
    /// first, then the highest quality. Complete folders over fragments, more of the
    /// release's tracks, then quality rank (hi-res, CD, lossy, unknown), consistency and
    /// availability.
    nonisolated static func comparator(_ sort: Sort, full: FullRelease) -> (Candidate, Candidate) -> Bool {
        func best(_ a: Candidate, _ b: Candidate) -> Bool {
            let ca = full.isComplete(a), cb = full.isComplete(b)
            if ca != cb { return ca }
            let na = coverage(a, full), nb = coverage(b, full)
            if na != nb { return na > nb }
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

/// What a full copy of the release looks like: its tracklist's length when the pasted
/// link is an album with one (`known`), else the search's median. Mirrors `FullRelease`
/// in delune-core.
struct FullRelease: Equatable, Sendable {
    var tracks: Int
    var known: Bool

    init(tracks: Int, known: Bool) {
        self.tracks = tracks
        self.known = known
    }

    init(_ results: [Candidate], link: ResolvedLink?) {
        if let link, link.kind == "album", !link.tracks.isEmpty {
            self.init(tracks: link.tracks.count, known: true)
        } else {
            self.init(tracks: SearchModel.typicalTracks(results), known: false)
        }
    }

    /// Every track of a known tracklist (bonus tracks are fine), else about the median (60%).
    func isComplete(_ c: Candidate) -> Bool {
        let all = max(1, tracks)
        return c.audioFiles >= (known ? all : min(all, max(1, tracks * 6 / 10)))
    }
}

/// The album "Get best copy" would go after.
struct BestCopyTarget: Equatable, Sendable {
    var artist: String
    var album: String
    var year: Int? = nil
    var cover: String? = nil
}

extension Candidate {
    /// The same folder narrowed to one song plus its pictures: what a tap on a song downloads.
    func narrowed(to file: CandidateFile) -> Candidate {
        var copy = self
        let pictures = files.filter { !$0.audio && ["jpg", "jpeg", "png", "webp"].contains(($0.name as NSString).pathExtension.lowercased()) }
        copy.files = [file] + pictures
        copy.audioFiles = 1
        copy.totalBytes = copy.files.reduce(0) { $0 + $1.size }
        copy.durationSecs = file.durationSecs
        return copy
    }
}

extension QualityTier {
    /// The tier in a word, for filters.
    var name: String {
        switch self {
        case .hiRes: "Hi-res"
        case .lossless: "Lossless"
        case .lossy: "Lossy"
        case .unknown: "Unknown"
        }
    }
}
