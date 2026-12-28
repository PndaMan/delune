import Foundation

// Library health on the phone: albums held twice, tags and covers to fix, what the library
// takes on disk, and the ListenBrainz link (web: library-health-panel.tsx, library-tags-panel.tsx,
// storage-panel.tsx, listenbrainz-link.tsx). Snake_case on the wire, `unknown` enum cases.

enum HealthKind: String, Decodable, Sendable {
    case splitAlbum = "split-album", duplicateTracks = "duplicate-tracks", mixedAlbum = "mixed-album"
    case duplicateAlbum = "duplicate-album", mixedQuality = "mixed-quality", unknown
    init(from decoder: any Decoder) throws {
        self = HealthKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// One copy of an album the library holds twice.
struct HealthCopy: Decodable, Sendable, Equatable, Identifiable {
    var folder: String
    var quality: Quality?
    var qualityLabel: String?
    var tracks: Int
    var bytes: Int64
    var id: String { folder }
    var tier: QualityTier { QualityTier(quality) }
}

struct HealthFinding: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var key: String
    var kind: HealthKind
    @Lossy var folders: [String]
    /// For tracks held twice: the copies of each track, library-relative.
    @Lossy var duplicates: [[String]]
    var files: Int
    var album: String?
    var albumArtist: String?
    @Lossy var copies: [HealthCopy]

    /// "Radiohead/Kid A (2000)" → ("Radiohead", "Kid A").
    private var fromFolder: (artist: String, album: String) {
        let parts = (folders.first ?? "").split(separator: "/", maxSplits: 1).map(String.init)
        let album = (parts.count > 1 ? parts[1] : parts.first ?? "")
            .replacingOccurrences(of: #"\s*[\(\[]\d{4}[\)\]]$"#, with: "", options: .regularExpression)
        return (parts.first ?? "", album)
    }

    var title: String { album ?? fromFolder.album }
    var artist: String { albumArtist ?? fromFolder.artist }
    /// What removing the other copies frees.
    var freed: Int64 { copies.dropFirst().reduce(0) { $0 + $1.bytes } }

    /// Albums or tracks held twice: what Duplicates lists and "Keep the best" fixes.
    var isDuplicate: Bool { kind == .duplicateAlbum || kind == .duplicateTracks }

    /// "2 tracks twice": only for tracks held twice, where `duplicates` says how many.
    var twiceText: String? {
        guard kind == .duplicateTracks, !duplicates.isEmpty else { return nil }
        return "\(Format.plural(duplicates.count, "track")) twice"
    }
}

/// `GET /library/health`, the parts the phone shows.
struct LibraryHealthReport: Decodable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    @Lossy var findings: [HealthFinding]
    /// Recent changes, newest first: each one undoes as a whole.
    @Lossy var trash: [TrashBatch]
    var trashDays: Int
    /// Findings someone chose to ignore, left out.
    var ignored: Int?
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?
    /// While the first check runs: what it has found so far, albums held twice first.
    @Lossy var partial: [HealthFinding]

    /// Albums held twice, then tracks held twice.
    var duplicates: [HealthFinding] { Self.duplicates(findings) }
    var mixedQuality: [HealthFinding] { findings.filter { $0.kind == .mixedQuality } }
    var partialDuplicates: [HealthFinding] { Self.duplicates(partial) }

    static func duplicates(_ findings: [HealthFinding]) -> [HealthFinding] {
        findings.filter { $0.kind == .duplicateAlbum } + findings.filter { $0.kind == .duplicateTracks }
    }
}

// MARK: - Jobs

enum LibraryJobState: String, Decodable, Sendable {
    case running, done, failed, unknown
    init(from decoder: any Decoder) throws {
        self = LibraryJobState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// A library fix the server runs in the background (`202` from every fix). It ends done, with the
/// trash batch that undoes it, or failed with why.
struct LibraryJob: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var kind: String
    var state: LibraryJobState
    var label: String
    /// The findings, album or batch it acts on.
    @Lossy var items: [String]
    var progress: CheckProgress?
    var fixed: Int
    var skipped: Int
    var batch: String?
    @Lossy var left: [String]
    var error: String?
    var code: String?

    var isRunning: Bool { state == .running }
}

enum CoverProblem: String, Decodable, Sendable {
    case missing, small, unknown
    init(from decoder: any Decoder) throws {
        self = CoverProblem(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum TagField: String, Decodable, Sendable {
    case year, albumArtist = "album-artist", title, unknown
    init(from decoder: any Decoder) throws {
        self = TagField(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    var label: String {
        switch self {
        case .year: "Year"
        case .albumArtist: "Album artist"
        case .title, .unknown: ""
        }
    }
}

struct TagChange: Decodable, Sendable, Equatable, Identifiable {
    var field: TagField
    var file: String?
    var from: String?
    var to: String
    var id: String { "\(field.rawValue):\(file ?? "")" }
}

struct TagFinding: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var folder: String
    var artist: String
    var album: String
    var coverProblem: CoverProblem?
    var cover: String?
    @Lossy var changes: [TagChange]
}

struct LibraryTags: Decodable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    @Lossy var findings: [TagFinding]
    var unmatched: Int
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?
}

/// A check the server runs in the background: a request answers at once with the last result,
/// and `library` comes over the events stream when a newer one is ready.
protocol BackgroundCheck {
    var checking: Bool? { get }
    var checkedAt: Int64? { get }
    /// Why the last check failed; what's shown is from the one before, if any.
    var error: String? { get }
    var progress: CheckProgress? { get }
}

extension BackgroundCheck {
    /// Nothing checked yet, and the first check is still running.
    var firstCheckRunning: Bool { checkedAt == nil && checking == true }
}

/// How far a running check has got: `done` of `total` albums or tracks.
struct CheckProgress: Codable, Sendable, Equatable {
    var done: Int
    var total: Int
    var fraction: Double { total > 0 ? min(1, max(0, Double(done) / Double(total))) : 0 }
    /// "312 of 1,500 checked", for a list that's still filling.
    var checkedText: String { "\(done.formatted()) of \(total.formatted()) checked" }
}

// MARK: - At a glance

/// How one check stands, without its list. Until the first is done, `found` is how many so far.
struct LibraryCheck: Decodable, Sendable, Equatable, BackgroundCheck {
    var found: Int
    var checking: Bool?
    var progress: CheckProgress?
    var checkedAt: Int64?
    var error: String?
}

/// A fix that can be undone, without its files.
struct RecentChange: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var createdAt: Int64
    var label: String?
    /// Whether this person may undo it. A server from before it said anything checks when asked.
    var mayUndo: Bool? = nil
}

/// `GET /library/checks`: Library's own page. What someone may not see, or isn't known yet, is nil.
struct LibraryChecks: Decodable, Sendable, Equatable {
    var albums: Int?
    var duplicates: LibraryCheck?
    var splitAlbums: LibraryCheck?
    var mixedQuality: LibraryCheck?
    var tags: LibraryCheck?
    /// What Fix all fixes, one id each.
    @Lossy var fixable: [String]
    var unplayed: Int?
    var upgrades: Int?
    var libraryBytes: Int64?
    /// The last few fixes, newest first.
    @Lossy var changes: [RecentChange]
    /// Findings someone chose to ignore, left out.
    var ignored: Int?

    /// The four lights, those someone may see.
    var lights: [LibraryCheck] { [duplicates, splitAlbums, mixedQuality, tags].compactMap { $0 } }
    var checking: Bool { lights.contains { $0.checking == true } }
}

// MARK: - Split albums

/// An album-level tag the Split albums check compares.
enum AlbumTag: String, Decodable, Sendable {
    case album, albumArtist = "album-artist", albumArtistSort = "album-artist-sort", date
    case releaseDate = "release-date", originalDate = "original-date", year, releaseId = "release-id"
    case releaseGroupId = "release-group-id", releaseArtistId = "release-artist-id", releaseType = "release-type"
    case version, label, catalog, discTotal = "disc-total", advisory, disc, track, trackTotal = "track-total", unknown
    init(from decoder: any Decoder) throws {
        self = AlbumTag(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    var label: String {
        switch self {
        case .album: "Album"
        case .albumArtist: "Album artist"
        case .albumArtistSort: "Album artist sort"
        case .date: "Date"
        case .releaseDate: "Release date"
        case .originalDate: "Original date"
        case .year: "Year"
        case .releaseId: "Release id"
        case .releaseGroupId: "Release group id"
        case .releaseArtistId: "Album artist id"
        case .releaseType: "Release type"
        case .version: "Edition"
        case .label: "Label"
        case .catalog: "Catalogue number"
        case .discTotal: "Discs"
        case .advisory: "Explicit"
        case .disc: "Disc"
        case .track: "Track"
        case .trackTotal: "Tracks"
        case .unknown: "Other"
        }
    }
}

enum SplitBlocked: String, Decodable, Sendable {
    case otherAlbum = "other-album", copies, tooBig = "too-big", noAlbumArtist = "no-album-artist", crowded, unknown
    init(from decoder: any Decoder) throws {
        self = SplitBlocked(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }

    var reason: String {
        switch self {
        case .otherAlbum: "Another album's tracks are in here."
        case .copies: "Some tracks are here twice. Duplicates sorts it."
        case .tooBig: "Too many tracks to fix at once."
        case .noAlbumArtist: "No album artist. Tags and covers looks it up."
        case .crowded: "Its parts number different songs the same."
        case .unknown: "Can't be fixed here."
        }
    }
}

struct SplitTagChange: Decodable, Sendable, Equatable, Identifiable {
    var tag: AlbumTag
    var from: [String]
    var to: [String]
    var id: String { tag.rawValue }
}

struct SplitFileChange: Decodable, Sendable, Equatable, Identifiable {
    var file: String
    @Lossy var changes: [SplitTagChange]
    var id: String { file }
    var name: String { file.split(separator: "/").last.map(String.init) ?? file }
}

/// Why an album shows as several: tags that disagree, folders, or one folder holding another
/// album's tracks.
/// What a fix of an album spelt two ways does when it keeps `spelling`: exactly this.
struct SplitPlan: Decodable, Sendable, Equatable {
    var spelling: String
    var into: String?
    @Lossy var changes: [SplitFileChange]
}

/// A fix of a crowded album putting the piece `after` after the piece `first`: exactly this.
struct SplitOrder: Decodable, Sendable, Equatable {
    var after: String
    var first: String
    /// The name it keeps, where the pieces' names differ.
    var keep: String?
    var into: String?
    @Lossy var changes: [SplitFileChange]

    /// One order under one name.
    var id: String { "\(after)\u{1f}\(keep ?? "")" }
    var title: String { keep.map { "Put \(after) after \(first) as \($0)" } ?? "Put \(after) after \(first)" }
}

enum SplitKind: String, Decodable, Sendable {
    case tags, folders, mixed, unknown
    init(from decoder: any Decoder) throws {
        self = SplitKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct SplitFinding: Decodable, Sendable, Equatable, Identifiable, Hashable {
    var id: String
    var artist: String
    var album: String
    var folders: [String]
    var tracks: Int
    var pieces: Int
    @Lossy var differs: [AlbumTag]
    var blocked: SplitBlocked?
    @Lossy var changes: [SplitFileChange]
    /// Older servers send only tag splits.
    var kind: SplitKind = .tags
    /// Maybe one album, maybe two of one name: fixed only when someone picks it.
    var asks = false
    /// Spelt two ways with nothing to tell which is right: Fix keeps the name picked from these.
    /// `changes` stays empty; `plans` holds what each name's fix does.
    var spellings: [String] = []
    @Lossy var plans: [SplitPlan]
    /// Crowded: the fix that puts each piece after the other; one is picked.
    @Lossy var orders: [SplitOrder]

    enum CodingKeys: String, CodingKey {
        case id, artist, album, folders, tracks, pieces, differs, blocked, changes, kind, asks, spellings, plans, orders
    }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        artist = try c.decode(String.self, forKey: .artist)
        album = try c.decode(String.self, forKey: .album)
        folders = try c.decodeIfPresent([String].self, forKey: .folders) ?? []
        tracks = try c.decodeIfPresent(Int.self, forKey: .tracks) ?? 0
        pieces = try c.decodeIfPresent(Int.self, forKey: .pieces) ?? 2
        _differs = try c.decode(Lossy<AlbumTag>.self, forKey: .differs)
        blocked = try c.decodeIfPresent(SplitBlocked.self, forKey: .blocked)
        _changes = try c.decode(Lossy<SplitFileChange>.self, forKey: .changes)
        kind = try c.decodeIfPresent(SplitKind.self, forKey: .kind) ?? .tags
        asks = try c.decodeIfPresent(Bool.self, forKey: .asks) ?? false
        spellings = try c.decodeIfPresent([String].self, forKey: .spellings) ?? []
        _plans = try c.decodeIfPresent(Lossy<SplitPlan>.self, forKey: .plans) ?? Lossy(wrappedValue: [])
        _orders = try c.decodeIfPresent(Lossy<SplitOrder>.self, forKey: .orders) ?? Lossy(wrappedValue: [])
    }

    init(id: String, artist: String, album: String, folders: [String], tracks: Int, pieces: Int,
         differs: [AlbumTag], blocked: SplitBlocked?, changes: [SplitFileChange], kind: SplitKind = .tags) {
        self.id = id
        self.artist = artist
        self.album = album
        self.folders = folders
        self.tracks = tracks
        self.pieces = pieces
        self._differs = Lossy(wrappedValue: differs)
        self.blocked = blocked
        self._changes = Lossy(wrappedValue: changes)
        self.kind = kind
        self._plans = Lossy(wrappedValue: [])
        self._orders = Lossy(wrappedValue: [])
    }

    /// What putting `after` after the other piece does.
    func order(_ id: String?) -> SplitOrder? { orders.first { $0.id == id } }

    /// What picking `spelling` does.
    func plan(_ spelling: String?) -> SplitPlan? { plans.first { $0.spelling == spelling } }

    /// Its title: spelt two ways, the name picked, or both names (as the server sends them,
    /// the one more tracks have first) until one is.
    func title(picked: String?) -> String { plan(picked)?.spelling ?? album }

    static func == (a: Self, b: Self) -> Bool { a.id == b.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
    /// What's wrong, under the album: the tags that disagree, or how many folders.
    var differsText: String {
        switch kind {
        case .folders: "In \(Format.plural(folders.count, "folder"))"
        case .mixed: "Another album's tracks inside"
        // The tags agree on having none, so the server lists nothing.
        case .tags where blocked == .noAlbumArtist: "Album artist"
        case .tags, .unknown: differs.map(\.label).joined(separator: ", ")
        }
    }
}

struct LibrarySplits: Decodable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    var tracks: Int
    @Lossy var findings: [SplitFinding]
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?
}


struct PersonStorage: Decodable, Sendable, Equatable, Identifiable {
    var username: String
    var bytes: Int64
    var albums: Int
    var id: String { username }
}

struct AlbumSize: Decodable, Sendable, Equatable, Identifiable {
    var folder: String
    var artist: String
    var album: String
    var bytes: Int64
    var id: String { folder }
}

struct LibraryStorage: Decodable, Sendable, Equatable {
    var libraryBytes: Int64?
    var diskBytes: Int64?
    var diskFreeBytes: Int64?
    @Lossy var people: [PersonStorage]
    @Lossy var biggest: [AlbumSize]
    var measuredAt: Int64
}

/// An album nobody has played (`GET /library/unplayed`).
struct UnplayedAlbum: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var folder: String
    var artist: String
    var album: String
    var bytes: Int64
    var addedAt: Int64?
    var cover: String?
    var owner: String?
}

struct UnplayedAlbums: Decodable, Sendable, Equatable {
    /// One album this app can't read is left out instead of failing the screen.
    @Lossy var albums: [UnplayedAlbum]
    var measuredAt: Int64?
}

struct UnplayedRemoved: Decodable, Sendable, Equatable {
    var batch: String
}

struct ListenBrainzAccount: Decodable, Sendable, Equatable {
    var username: String?
}

private struct IdBody: Encodable, Sendable { var id: String }
private struct SplitFixBody: Encodable, Sendable { var id: String; var confirm: Bool; var keep: String?; var after: String? }
private struct FixAllBody: Encodable, Sendable { var ids: [String]; var confirm: Bool }
private struct TokenBody: Encodable, Sendable { var token: String }

extension DeluneAPI {
    /// Library checks answer from the server's last result, but a first check may take a while:
    /// these get the slow allowance.
    private func slow<T: Decodable & Sendable>(_ method: String, _ path: String, body: Data? = nil) async throws -> T {
        let (_, data) = try await exchange(method, path, query: [], body: body, slow: true)
        do { return try APIClient.decoder.decode(T.self, from: data) } catch { throw APIError.from(error) }
    }

    /// `again`: start a fresh check now, instead of when the last one is old.
    func libraryHealth(again: Bool = false) async throws -> LibraryHealthReport {
        try await slow(again ? "POST" : "GET", again ? "/library/health/check" : "/library/health")
    }

    // Every fix answers at once with a job; `jobEnded` follows it to the end.

    func fixHealth(_ id: String) async throws -> LibraryJob {
        try await send("POST", "/library/health/fix", body: IdBody(id: id))
    }

    /// Albums and tracks held twice, as one job with one Undo.
    func fixHealthAll(_ ids: [String]) async throws -> LibraryJob {
        try await send("POST", "/library/health/fix-all", body: FixAllBody(ids: ids, confirm: true))
    }

    /// How every check stands. `again`: start them all afresh.
    func libraryChecks(again: Bool = false) async throws -> LibraryChecks {
        try await send(again ? "POST" : "GET", again ? "/library/checks/run" : "/library/checks")
    }

    /// Everything the checks can fix, as one job with one Undo. One that can't be fixed is left alone.
    func fixLibrary(_ ids: [String]) async throws -> LibraryJob {
        try await send("POST", "/library/fix-all", body: FixAllBody(ids: ids, confirm: true))
    }

    func libraryJob(_ id: String) async throws -> LibraryJob { try await get("/library/jobs/\(Self.pathPart(id))") }

    /// The job once it's no longer running, asking less often the longer it runs. A failed job
    /// throws its reason, with its code. `running` hears how it's going.
    func jobEnded(_ job: LibraryJob, running: @Sendable (LibraryJob) async -> Void = { _ in }) async throws -> LibraryJob {
        var now = job
        var wait = 0.3
        var misses = 0
        while now.isRunning {
            await running(now)
            try await Task.sleep(for: .seconds(wait))
            wait = min(wait * 1.5, 3)
            do {
                now = try await libraryJob(now.id)
                misses = 0
            } catch APIError.server(let status, let code, let message) where status == 403 || status == 404 {
                throw APIError.server(status: status, code: code, message: message)
            } catch {
                // A dropped connection doesn't stop the job: keep asking for a while.
                misses += 1
                if misses >= 6 { throw error }
            }
        }
        if now.state == .failed {
            throw APIError.server(status: 409, code: now.code ?? "fix-failed", message: now.error ?? "That didn't work.")
        }
        return now
    }

    func libraryTags(again: Bool = false) async throws -> LibraryTags {
        try await slow(again ? "POST" : "GET", again ? "/library/tags/check" : "/library/tags")
    }

    func librarySplits(again: Bool = false) async throws -> LibrarySplits {
        try await slow(again ? "POST" : "GET", again ? "/library/splits/check" : "/library/splits")
    }

    /// Checks one album again by itself: it leaves the list when it's one album now.
    func recheckSplit(_ id: String) async throws -> LibrarySplits {
        let (_, data) = try await exchange("POST", "/library/splits/check", query: [URLQueryItem(name: "id", value: id)],
                                           body: nil, slow: true)
        do { return try APIClient.decoder.decode(LibrarySplits.self, from: data) } catch { throw APIError.from(error) }
    }

    /// Admins only: rewrites the tracks' album tags (or merges the folders) exactly as shown.
    func fixSplit(_ id: String, keep: String? = nil, after: String? = nil) async throws -> LibraryJob {
        try await send("POST", "/library/splits/fix", body: SplitFixBody(id: id, confirm: true, keep: keep, after: after))
    }

    /// Admins only: every split album listed (or these), as one job with one Undo.
    func fixSplitsAll(_ ids: [String]) async throws -> LibraryJob {
        try await send("POST", "/library/splits/fix-all", body: FixAllBody(ids: ids, confirm: true))
    }

    func fixTags(_ id: String) async throws -> LibraryJob {
        try await send("POST", "/library/tags/fix", body: IdBody(id: id))
    }

    /// A first measure walks the whole library.
    func libraryStorage() async throws -> LibraryStorage { try await slow("GET", "/library/storage") }

    func unplayedAlbums() async throws -> UnplayedAlbums { try await slow("GET", "/library/unplayed") }

    /// Moves the album to the library's trash, as a job; the batch it ends with puts it back.
    func removeUnplayed(_ id: String) async throws -> UnplayedRemoved {
        let job: LibraryJob = try await send("DELETE", "/library/unplayed/\(Self.pathPart(id))")
        return UnplayedRemoved(batch: try await jobEnded(job).batch ?? "")
    }

    func undoUnplayed(_ batch: String) async throws -> TrashRestored {
        let job: LibraryJob = try await send("POST", "/library/unplayed/undo/\(Self.pathPart(batch))")
        return TrashRestored(left: try await jobEnded(job).left)
    }

    private static func pathPart(_ id: String) -> String {
        id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? id
    }

    func listenBrainz() async throws -> ListenBrainzAccount { try await get("/session/listenbrainz") }

    func linkListenBrainz(_ token: String) async throws -> ListenBrainzAccount {
        try await send("PUT", "/session/listenbrainz", body: TokenBody(token: token))
    }

    func unlinkListenBrainz() async throws -> ListenBrainzAccount { try await send("DELETE", "/session/listenbrainz") }
}
