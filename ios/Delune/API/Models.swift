import Foundation

// Mirrors of delune-core's API types (crates/delune-core/src/api.rs, web/src/lib/api.generated.ts).
// Keys are snake_case on the wire; the decoder converts them. Enums carry an `unknown` case so a
// newer server never breaks decoding.

// MARK: - Session

struct Health: Codable, Sendable, Equatable {
    var name: String
    var version: String
    /// Nil from servers that don't know, or are older than this.
    var commit: String?
    var status: String
}

enum AuthMode: String, Codable, Sendable {
    case navidrome, open, unknown
    init(from decoder: any Decoder) throws {
        self = AuthMode(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// What someone may do: the server's nine switches (`Permissions` in api.rs). Admins have them all.
/// Older servers only send `manage`, which then stands for approve, delete, people, settings and
/// Soulseek at once; `manage` itself is worked out, never stored.
struct Permissions: Codable, Sendable, Equatable {
    var search: Bool
    var download: Bool
    var request: Bool
    var skipApproval: Bool
    var approve: Bool
    var delete: Bool
    var people: Bool
    var settings: Bool
    var soulseek: Bool

    /// What older clients read: changing server settings or people.
    var manage: Bool { settings || people }

    init(
        search: Bool = false, download: Bool = false, request: Bool = false, skipApproval: Bool = false,
        approve: Bool = false, delete: Bool = false, people: Bool = false, settings: Bool = false, soulseek: Bool = false
    ) {
        self.search = search
        self.download = download
        self.request = request
        self.skipApproval = skipApproval
        self.approve = approve
        self.delete = delete
        self.people = people
        self.settings = settings
        self.soulseek = soulseek
    }

    static let all = Permissions(
        search: true, download: true, request: true, skipApproval: true, approve: true, delete: true, people: true,
        settings: true, soulseek: true)

    private enum CodingKeys: String, CodingKey {
        case search, download, request, skipApproval, approve, delete, people, settings, soulseek, manage
    }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        search = try c.decodeIfPresent(Bool.self, forKey: .search) ?? false
        download = try c.decodeIfPresent(Bool.self, forKey: .download) ?? false
        request = try c.decodeIfPresent(Bool.self, forKey: .request) ?? true
        skipApproval = try c.decodeIfPresent(Bool.self, forKey: .skipApproval) ?? false
        let split = [CodingKeys.approve, .delete, .people, .settings, .soulseek].map { try? c.decodeIfPresent(Bool.self, forKey: $0) }
        // A server from before the split: `manage` meant all five.
        let manage = try c.decodeIfPresent(Bool.self, forKey: .manage) ?? false
        let legacy = split.allSatisfy { $0 == nil } && manage
        approve = legacy || (split[0] ?? false)
        delete = legacy || (split[1] ?? false)
        people = legacy || (split[2] ?? false)
        settings = legacy || (split[3] ?? false)
        soulseek = legacy || (split[4] ?? false)
    }

    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(search, forKey: .search)
        try c.encode(download, forKey: .download)
        try c.encode(request, forKey: .request)
        try c.encode(skipApproval, forKey: .skipApproval)
        try c.encode(approve, forKey: .approve)
        try c.encode(delete, forKey: .delete)
        try c.encode(people, forKey: .people)
        try c.encode(settings, forKey: .settings)
        try c.encode(soulseek, forKey: .soulseek)
        try c.encode(manage, forKey: .manage)
    }
}

struct Me: Codable, Sendable, Equatable {
    var username: String
    var admin: Bool
    var permissions: Permissions
    /// Older servers leave the role, limits and today's use out.
    var role: Role? = nil
    var quota: Quota? = nil
    var albumsToday: Int? = nil
    var active: Int? = nil
    var canImport: Bool
    var mode: AuthMode
    /// Older servers leave it out.
    var preferences: Preferences? = nil
    /// Theme and accent saved to the account. Older servers leave it out.
    var appearance: AppearanceChoice? = nil
    var avatar: Int?
    /// Only present when signing in with `token: true`.
    var token: String?
    /// The outside downloader, for people who may fetch with it. Older servers leave it out.
    var external: ExternalDownloader? = nil
    /// Integrations switched on and connected, in order ("Fetch with Deezer"). Older servers leave it out.
    var integrations: [IntegrationDownloader]? = nil
}

/// The server's outside downloader, as `/session` shows it (`Fetch with <name>`).
struct ExternalDownloader: Codable, Sendable, Equatable {
    var name: String
    /// Set up and switched on: a fetch can start now.
    var ready: Bool
}

extension Me {
    /// Who may import a download: approvers always; others their own, when imports don't need
    /// approval (the server checks the same).
    func mayImport(_ job: DownloadJob) -> Bool {
        let own = job.requestedBy == nil || job.requestedBy == username
        return permissions.approve || (own && canImport)
    }
}

/// How delune behaves for this person, saved to their account.
struct Preferences: Codable, Sendable, Equatable {
    /// Make a pasted playlist into a Navidrome playlist without asking.
    var autoPlaylists: Bool = false
    /// The quality they'd rather have. Older servers leave it out.
    var quality: MinQuality? = nil
    /// Where to look, in order. Older servers leave it out.
    var sources: [SourceChoice]? = nil
    /// Others here may see what they play (Friends, Most played here). Older servers leave it out.
    var shareListening: Bool? = nil
}

struct LoginRequest: Encodable, Sendable {
    var username: String
    var password: String
    var token: Bool = true
}

struct PairRequest: Encodable, Sendable {
    var code: String
    var device: String?
}

struct ServerError: Codable, Sendable, Equatable {
    var code: String
    var message: String
}

// MARK: - Search

enum Classification: Decodable, Sendable, Equatable {
    case empty
    case text(query: String)
    case link(provider: String, entity: String, id: String)
    case shortLink(provider: String)
    case unknown

    private enum Keys: String, CodingKey { case kind, query, provider, entity, id }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "empty": self = .empty
        case "text": self = .text(query: try c.decode(String.self, forKey: .query))
        case "link":
            self = .link(
                provider: try c.decode(String.self, forKey: .provider),
                entity: try c.decode(String.self, forKey: .entity),
                id: try c.decode(String.self, forKey: .id))
        case "short-link": self = .shortLink(provider: try c.decode(String.self, forKey: .provider))
        default: self = .unknown
        }
    }

    var isLink: Bool {
        switch self {
        case .link, .shortLink: true
        default: false
        }
    }
}

enum Codec: String, Codable, Sendable {
    case flac, alac, wav, aiff, mp3, aac, opus, vorbis, unknown
    init(from decoder: any Decoder) throws {
        self = Codec(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
    var isLossless: Bool { [.flac, .alac, .wav, .aiff].contains(self) }
}

struct Quality: Codable, Sendable, Equatable, Hashable {
    var codec: Codec
    var bitDepth: Int?
    var sampleRate: Int?
    var bitrateKbps: Int?
    var vbr: Bool
}

enum QualityTier: Int, Sendable, Comparable {
    case unknown, lossy, lossless, hiRes
    static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }

    init(_ quality: Quality?) {
        guard let quality else { self = .unknown; return }
        guard quality.codec.isLossless else { self = .lossy; return }
        self = (quality.bitDepth ?? 16) > 16 || (quality.sampleRate ?? 44_100) > 48_000 ? .hiRes : .lossless
    }
}

struct CandidateFile: Codable, Sendable, Equatable, Hashable {
    var path: String
    var name: String
    var size: Int64
    var audio: Bool
    var quality: Quality?
    var qualityLabel: String?
    var durationSecs: Double?
}

struct PeerHistory: Codable, Sendable, Equatable, Hashable {
    var filesDone: Int
    var filesFailed: Int
    var bytes: Int64
    var averageSpeed: Double
    var lastSeen: Int64
}

struct Candidate: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var username: String
    var folder: String
    var title: String
    var parent: String?
    var files: [CandidateFile]
    var audioFiles: Int
    var totalBytes: Int64
    var durationSecs: Double?
    var quality: Quality?
    var qualityLabel: String?
    var qualityRank: Int
    var mixedQuality: Bool
    var hasCover: Bool
    var freeSlot: Bool
    var avgSpeed: Double
    var queueLength: Int
    var peer: PeerHistory?

    var tier: QualityTier { QualityTier(quality) }
    var audio: [CandidateFile] { files.filter(\.audio) }
}

struct ResolvedTrack: Codable, Sendable, Equatable, Hashable {
    var title: String
    var artist: String?
    var album: String?
    var durationSecs: Double?
}

struct ResolvedLink: Codable, Sendable, Equatable {
    var provider: String
    var kind: String
    var title: String
    var artist: String?
    var album: String?
    var year: Int?
    var tracks: [ResolvedTrack]
    var query: String

    var isPlaylist: Bool { kind == "playlist" }
}

enum SearchEvent: Decodable, Sendable {
    case resolved(ResolvedLink)
    /// `correctedFrom`: what was typed, when `query` is it with typos fixed.
    case started(query: String, timeoutSecs: Int, correctedFrom: String?)
    case candidates([Candidate])
    case finished(peers: Int, candidates: Int)
    case failed(ServerError)
    case unknown

    private enum Keys: String, CodingKey { case type, link, query, timeoutSecs, correctedFrom, items, peers, candidates, error }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .type) {
        case "resolved": self = .resolved(try c.decode(ResolvedLink.self, forKey: .link))
        case "started":
            self = .started(
                query: try c.decode(String.self, forKey: .query),
                timeoutSecs: try c.decodeIfPresent(Int.self, forKey: .timeoutSecs) ?? 20,
                correctedFrom: try c.decodeIfPresent(String.self, forKey: .correctedFrom))
        case "candidates": self = .candidates(try c.decode([Candidate].self, forKey: .items))
        case "finished":
            self = .finished(
                peers: try c.decodeIfPresent(Int.self, forKey: .peers) ?? 0,
                candidates: try c.decodeIfPresent(Int.self, forKey: .candidates) ?? 0)
        case "failed": self = .failed(try c.decode(ServerError.self, forKey: .error))
        default: self = .unknown
        }
    }
}

/// Artwork for a release (`GET /api/v1/artwork`). URLs are server-relative.
struct Artwork: Codable, Sendable, Equatable {
    var artist: String
    var album: String
    var thumb: String
    var cover: String
}

// MARK: - Deezer catalogue (`/api/v1/music/*`)

struct ArtistHit: Codable, Sendable, Equatable, Hashable {
    var name: String
    var picture: String?
    var listeners: Int?
}

struct AlbumHit: Codable, Sendable, Equatable, Hashable, Identifiable {
    var title: String
    var artist: String
    var year: Int?
    var cover: String?
    var trackCount: Int?
    var id: String { "\(artist)\u{1F}\(title)" }
}

struct MusicSearch: Codable, Sendable, Equatable {
    var artists: [ArtistHit]
    var albums: [AlbumHit]
    /// What was typed, when these are for it with typos fixed.
    var correctedFrom: String? = nil
}

struct AlbumTrack: Codable, Sendable, Equatable, Hashable {
    var position: Int
    var title: String
    var artist: String?
    var durationSecs: Double?
    /// The song on Deezer, so it can be fetched on its own. Older servers leave it out.
    var deezerId: Int64? = nil
}

struct LibraryMatch: Codable, Sendable, Equatable {
    var state: String
    var qualityLabel: String?
    /// The album's page in Navidrome's web app, where it plays.
    var navidromeLink: String? = nil
    var inLibrary: Bool { state == "in-library" }
}

struct AlbumInfo: Codable, Sendable, Equatable {
    var title: String
    var artist: String?
    var year: Int?
    var cover: String?
    var tracks: [AlbumTrack]
    var inLibrary: LibraryMatch?
}

// MARK: - Downloads

enum JobStatus: String, Codable, Sendable {
    case queued, downloading, ready, failed, cancelled, imported, unknown
    init(from decoder: any Decoder) throws {
        self = JobStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum FileStatus: String, Codable, Sendable {
    case waiting, connecting, queued, starting, transferring, done, failed, cancelled, unknown
    init(from decoder: any Decoder) throws {
        self = FileStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

enum ReviewState: String, Codable, Sendable {
    case waiting, checking, ready, failed, unknown
    init(from decoder: any Decoder) throws {
        self = ReviewState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct JobFile: Codable, Sendable, Equatable, Hashable {
    var path: String
    var name: String
    var size: Int64
    var status: FileStatus
    var bytes: Int64
    var placeInQueue: Int?
    var error: String?
}

struct DownloadJob: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var username: String
    var folder: String
    var title: String
    var parent: String?
    var createdAt: Int64
    var status: JobStatus
    var files: [JobFile]
    var bytes: Int64
    var totalBytes: Int64
    var review: ReviewState
    var requestedBy: String?
    var importedTo: String?
    var importedAt: Int64?
    var priority: Int?
    var waitingForSlot: Int?
    var error: String?
    /// The album hunt that started it, if one did (its cover is the album's).
    var huntId: String? = nil
    /// Import was asked for while a library fix held the library; it goes in after. Still ready.
    var importQueued: Bool? = nil
    /// Why the last import that waited for a library fix didn't go in.
    var importError: String? = nil

    var progress: Double { totalBytes > 0 ? min(1, Double(bytes) / Double(totalBytes)) : 0 }
    var isRunning: Bool { status == .queued || status == .downloading }
    var isStopped: Bool { status == .failed || status == .cancelled }
    /// Paused by someone (the server says cancelled): Resume carries on where it was.
    var isPaused: Bool { status == .cancelled }
    /// The files came from the server itself (free FLAC, Bandcamp: no Soulseek folder), so there's
    /// nobody to ask again and nothing to resume.
    var isFetched: Bool { folder.isEmpty }

    /// What a row, its menu and its sheet offer: never a button the server would refuse, and
    /// never a Pause that can't be undone (Apple Music).
    var controls: JobControls {
        let soulseek = !isFetched
        return JobControls(
            pause: isRunning && soulseek,
            resume: isPaused && soulseek,
            tryAgain: status == .failed && soulseek,
            anotherSource: isStopped && soulseek && huntId == nil,
            findAnother: isStopped,
            startNext: isRunning && (waitingForSlot ?? 0) > 1)
    }
}

/// A download's controls (`DownloadJob.controls`). ▶ resumes a pause; ↻ tries a failed one again.
struct JobControls: Equatable {
    var pause: Bool
    var resume: Bool
    var tryAgain: Bool
    /// Someone else's copy: only for a stopped download no album hunt owns (the hunt does that).
    var anotherSource: Bool
    var findAnother: Bool
    var startNext: Bool
}

struct RequestedFile: Codable, Sendable, Equatable {
    var path: String
    var size: Int64
}

struct DownloadJobRequest: Codable, Sendable, Equatable {
    var username: String
    var folder: String
    var title: String
    var parent: String?
    var files: [RequestedFile]
    /// The library album these files fill in: they join it, whatever edition they name.
    var targetAlbum: TargetAlbum? = nil

    init(candidate: Candidate, files: [CandidateFile]? = nil, target: TargetAlbum? = nil) {
        username = candidate.username
        folder = candidate.folder
        title = candidate.title
        parent = candidate.parent
        // Audio plus artwork, cue sheets and logs: everything a review might need.
        self.files = (files ?? candidate.files).map { RequestedFile(path: $0.path, size: $0.size) }
        targetAlbum = target
    }
}

/// A library album a download adds songs to, by the library's own names.
struct TargetAlbum: Codable, Sendable, Equatable, Hashable {
    var artist: String
    var album: String

    /// The album `holding` says the library has, when it has one.
    init?(_ holding: LibraryHolding?) {
        guard let holding, holding.owned, let artist = holding.artist, let album = holding.album else { return nil }
        self.artist = artist
        self.album = album
    }

    init(artist: String, album: String) {
        self.artist = artist
        self.album = album
    }
}

struct NewRequest: Encodable, Sendable {
    var title: String
    var artist: String?
    var query: String
    var link: String?
    var download: DownloadJobRequest?
    var qualityLabel: String?
    var note: String?
    /// The album's cover, when this side already has it.
    var cover: String? = nil
}

// MARK: - Review

struct ReviewTrack: Codable, Sendable, Equatable, Hashable {
    var file: String
    var destination: String
    var title: String
    var artist: String
    var track: Int
    var disc: Int
    var quality: Quality?
    var qualityLabel: String?
    var durationSecs: Double?
    var cutoffHz: Int?
    var suspectTranscode: Bool
    var problem: String?
    var replaces: String?
    var skipped: Bool
}

struct ReviewReport: Codable, Sendable, Equatable {
    var albumArtist: String
    var album: String
    var year: Int?
    var tracks: [ReviewTrack]
    var cover: String?
    var warnings: [String]
    var conflicts: [String]
    var libraryDir: String?
    var blockedReason: String?
    /// The library folder of part of an album by this name these may be the rest of.
    var maybeRestOf: String? = nil
    /// Joining would put two songs at one track: put after the album, these are `first`–`last`.
    var putAfter: PutAfter? = nil
}

struct PutAfter: Codable, Sendable, Equatable {
    var folder: String
    var first: Int
    var last: Int
}

struct ImportResult: Codable, Sendable, Equatable {
    var imported: Int
    var folder: String
    var scanStarted: Bool
}

// MARK: - Wishlist

enum MinQuality: String, Codable, Sendable, CaseIterable, Identifiable {
    case any, lossless
    case hiRes = "hi-res"
    var id: String { rawValue }
    init(from decoder: any Decoder) throws {
        self = MinQuality(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .any
    }
    var label: String {
        switch self {
        case .any: "Any quality"
        case .lossless: "Lossless"
        case .hiRes: "Hi-res only"
        }
    }
    /// The words on the "Get best copy" quality menu.
    var shortLabel: String {
        switch self {
        case .any: "Any"
        case .lossless: "Lossless"
        case .hiRes: "Hi-res"
        }
    }
}

struct WishlistRequest: Codable, Sendable, Equatable {
    var query: String
    var track: String?
    var playlist: String?
    var autoDownload: Bool = true
    var minQuality: MinQuality = .lossless
    /// The album's cover, when this side already has it.
    var cover: String? = nil
    /// The album's artist and title apart, when this side has them.
    var artist: String? = nil
    var album: String? = nil
}

struct WishlistItem: Codable, Sendable, Identifiable, Equatable {
    var id: String
    var query: String
    var track: String?
    var playlist: String?
    var addedBy: String
    var addedAt: Int64
    var autoDownload: Bool
    var minQuality: MinQuality
    var paused: Bool
    var lastSearched: Int64?
    var lastMatches: Int
    var downloadId: String?
    /// The album's cover: always set by the server (looked up from the query when added without one).
    var cover: String? = nil
    /// The album's artist and title apart, when the server knows them.
    var artist: String? = nil
    var album: String? = nil
}

struct WishlistUpdate: Encodable, Sendable {
    var autoDownload: Bool?
    var minQuality: MinQuality?
    var paused: Bool?
}

struct Added: Codable, Sendable { var added: Int }

// MARK: - Album hunts

/// Where an album hunt has got to.
enum HuntStatus: String, Codable, Sendable {
    case searching, downloading, checking, review
    case needsPick = "needs-pick"
    case watching, done, cancelled, unknown
    init(from decoder: any Decoder) throws {
        self = HuntStatus(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// How one source in a hunt went.
enum AttemptOutcome: String, Codable, Sendable {
    case running, failed, stalled, faulty, ready, unknown
    init(from decoder: any Decoder) throws {
        self = AttemptOutcome(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct HuntTrack: Codable, Sendable, Equatable, Hashable {
    var disc: Int
    var position: Int
    var title: String
    var durationSecs: Int?
}

struct HuntAttempt: Codable, Sendable, Equatable, Hashable {
    var username: String
    var folder: String
    var qualityLabel: String?
    var jobId: String
    var outcome: AttemptOutcome
    /// What went wrong, in plain words.
    var reason: String?
    /// Someone chose this copy themselves. Optional: older servers leave it out.
    var picked: Bool?
    var startedAt: Int64
    /// Fetched from a free source (`internet-archive`) instead of Soulseek.
    var free: String? = nil
    /// Fetched with the outside downloader as a fallback: its name.
    var external: String? = nil
}

/// A hunt's album, whole and lossless, free outside Soulseek. Nothing is fetched until
/// someone taps Get; Bandcamp ones are only opened there.
struct FreeOffer: Codable, Sendable, Equatable, Hashable {
    /// `internet-archive` or `bandcamp`.
    var source: String
    /// Its page there.
    var url: String
    var foundAt: Int64

    /// delune can fetch it; otherwise it's opened on its own page.
    var fetchable: Bool { source == "internet-archive" }
    var sourceName: String { fetchable ? "Internet Archive" : "Bandcamp" }
    /// The row's status (web: hunts.ts freeLabel).
    var label: String { fetchable ? "Free FLAC on \(sourceName)" : "Free on Bandcamp" }
}

/// A copy someone can pick when there's no complete one, and what's wrong with it.
struct HuntOption: Codable, Sendable, Equatable, Hashable, Identifiable {
    var candidate: Candidate
    var matched: Int
    var expected: Int
    var problems: [String]
    var id: String { candidate.id }
}

/// An album delune is getting the best copy of (`GET /api/v1/hunts`).
struct Hunt: Codable, Sendable, Identifiable, Equatable, Hashable {
    var id: String
    var artist: String
    var album: String
    var year: Int?
    var cover: String?
    var tracks: [HuntTrack]
    var requestedBy: String
    var createdAt: Int64
    var status: HuntStatus
    var minQuality: MinQuality
    var attempts: [HuntAttempt]
    var options: [HuntOption]
    /// The download in progress or in Review.
    var downloadId: String?
    var playlist: String?
    var message: String?
    var lastSearched: Int64?
    /// Copies turned up, but none lossless. Older servers leave it out.
    var noFlac: Bool? = nil
    /// A free lossless copy found outside Soulseek. Older servers leave it out.
    var freeOffer: FreeOffer? = nil
    /// Why it stopped or didn't start, in a line. Newer servers may send it; the app sets it when
    /// something tapped here didn't go.
    var reason: String? = nil
    /// The outside downloader was tried for it, by hand or as a fallback: it's only tried once.
    var fallbackTried: Bool? = nil
    /// The copies on offer while the outside downloader fetches it; back on offer if that fails.
    var keptOptions: [HuntOption]? = nil
    /// It fills in only what `targetAlbum` lacks: the integrations don't fetch for it. Older
    /// servers leave it out.
    var onlyMissing: Bool? = nil

    /// Only on this phone: shown the moment Get is tapped, until the server's own hunt replaces it.
    var isPlaceholder: Bool { StartKey.isPlaceholder(id) }
    /// A placeholder whose start the server refused. It stays in the list with its reason.
    var didntStart: Bool { isPlaceholder && status == .cancelled }

    /// The placeholder for a hunt about to start.
    static func placeholder(for request: HuntRequest, by username: String) -> Hunt {
        Hunt(id: StartKey.id(request.artist, request.album), artist: request.artist, album: request.album,
             year: request.year, cover: request.cover, tracks: request.tracks, requestedBy: username,
             createdAt: Int64(Date().timeIntervalSince1970), status: .searching, minQuality: request.minQuality,
             attempts: [], options: [], downloadId: nil, playlist: request.playlist, message: nil,
             lastSearched: nil)
    }

    /// Only whoever asked for it, or an admin, may get or decline its free copy.
    func mayGetFree(_ me: Me?) -> Bool {
        guard let me else { return false }
        return me.admin || me.username == requestedBy
    }

    /// Still going: everything except finished and stopped ones (web: hunts.ts isActive).
    var isActive: Bool { (status != .done && status != .cancelled) || didntStart }
    /// Searching, downloading or checking: something is happening right now.
    var isBusy: Bool { [.searching, .downloading, .checking].contains(status) }
    /// No FLAC anywhere, but lossy copies to get anyway (web: hunts-section.tsx).
    var offersLossy: Bool { noFlac == true && status == .watching && !options.isEmpty }
    /// The server takes a retry only when nothing is under way.
    var canRetry: Bool { [.needsPick, .watching, .cancelled].contains(status) }

    /// Pick a copy, Get anyway and Search again need search and download; the server refuses them
    /// otherwise, and an admin picks for whoever may only ask (web: hunts.ts mayPickCopies).
    static func mayPickCopies(_ me: Me?) -> Bool {
        me.map { $0.permissions.search && $0.permissions.download } ?? true
    }

    /// The Downloads tab's badge (and the widget's count): only what this person can act on, as an
    /// iOS badge means "needs you". Albums they may import from Ready to check, picks they may make
    /// (an admin picks a listener's), and requests waiting on them when they approve.
    static func badgeCount(ready: [DownloadJob], hunts: [Hunt], requests: [MusicRequest], me: Me?) -> Int {
        let importable = ready.filter { me?.mayImport($0) ?? false }.count
        let picks = hunts.filter { $0.controls(for: me).waitsOnYou }.count
        let approvals = me?.permissions.approve == true ? requests.filter { $0.status == .pending }.count : 0
        return importable + picks + approvals
    }

    /// The controls this person gets on the hunt: none they'd be refused (web: hunts.ts huntControls).
    func controls(for me: Me?) -> HuntControls {
        let picks = Hunt.mayPickCopies(me)
        return HuntControls(
            pick: picks && status == .needsPick && !options.isEmpty,
            anyway: picks && offersLossy,
            retry: picks && canRetry,
            findByHand: (me?.permissions.search ?? true) && status == .watching && freeOffer == nil && !offersLossy,
            review: me?.canImport ?? true,
            waitsOnYou: picks && status == .needsPick)
    }

    /// Where it is for this person: a pick they can't make reads Being looked at, and an album
    /// waiting on someone else's review reads Ready (web: hunts.ts huntLabel).
    func label(for me: Me?) -> String {
        if status == .needsPick, !Hunt.mayPickCopies(me) { return "Being looked at" }
        if status == .review, let me, !me.canImport { return "Ready" }
        return label
    }

    /// The outside downloader fetching it now, as a fallback (web: hunts.ts fetchingWith).
    var fetchingWith: String? {
        attempts.first { !$0.jobId.isEmpty && $0.jobId == downloadId }?.external
    }

    /// The outside downloader, when its fallback was the last try and didn't work out
    /// (web: hunts.ts fallbackMissed).
    var fallbackMissed: String? {
        guard let last = attempts.last, last.outcome != .running, last.outcome != .ready else { return nil }
        return last.external
    }

    /// Why the outside downloader's fetch missed, as the server put it (web: hunts.ts missedReason).
    var missedReason: String? {
        guard fallbackMissed != nil, let message = message?.trimmingCharacters(in: .whitespaces), !message.isEmpty else {
            return nil
        }
        return message
    }

    /// Why the outside downloader missed, in plain words ("SpotiFLAC couldn't find it").
    var plainMissed: String? {
        guard let fallbackMissed else { return nil }
        return PlainReason.line(missedReason, downloader: fallbackMissed) ?? "\(fallbackMissed) couldn't find it"
    }

    /// Where it is, in a few words (web: hunts.ts huntLabel).
    var label: String {
        if isPlaceholder { return status == .cancelled ? "Didn't start" : "Starting" }
        let tries = attempts.filter { $0.outcome != .running }.count
        switch status {
        case .searching: return tries > 0 ? "Looking for another copy" : "Looking"
        case .downloading:
            if let fetchingWith { return "Fetching with \(fetchingWith)" }
            return tries > 0 ? "Trying copy \(tries + 1)" : "Downloading"
        case .checking: return "Checking"
        case .review: return "Ready to review"
        case .needsPick: return "Pick a copy"
        case .watching:
            // From the state alone: why it missed is the reason line under it (`reasonLine`).
            if fallbackMissed != nil { return "Not found" }
            return noFlac == true ? "No FLAC" : "Waiting for a better copy"
        case .done: return "In your library"
        case .cancelled: return "Stopped"
        case .unknown: return "Working on it"
        }
    }
}

/// What a hunt's row and sheet offer one person (`Hunt.controls(for:)`).
struct HuntControls: Equatable {
    var pick: Bool
    var anyway: Bool
    var retry: Bool
    var findByHand: Bool
    var review: Bool
    /// Orange: the pick is theirs to make.
    var waitsOnYou: Bool
}

/// `POST /api/v1/hunts`. Every optional field goes out as `null`, like the web UI's
/// `huntRequest` (the server defaults them all, so leaving them out would work too).
struct HuntRequest: Encodable, Sendable, Equatable {
    var artist: String
    var album: String
    var year: Int? = nil
    var cover: String? = nil
    var deezerId: Int64? = nil
    /// Empty: the server looks the tracklist up.
    var tracks: [HuntTrack] = []
    var minQuality: MinQuality = .any
    var playlist: String? = nil
    /// Get it even though the library already has every track (409 `in-library` otherwise).
    var again = false
    /// Straight to the outside downloader instead of Soulseek (`via: external`).
    var external = false
    /// The library album the copy joins, when started from one.
    var targetAlbum: TargetAlbum? = nil

    private enum CodingKeys: String, CodingKey {
        case artist, album, year, cover, deezerId, tracks, minQuality, playlist, again, via, targetAlbum
    }

    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(artist, forKey: .artist)
        try c.encode(album, forKey: .album)
        if let year { try c.encode(year, forKey: .year) } else { try c.encodeNil(forKey: .year) }
        if let cover { try c.encode(cover, forKey: .cover) } else { try c.encodeNil(forKey: .cover) }
        if let deezerId { try c.encode(deezerId, forKey: .deezerId) } else { try c.encodeNil(forKey: .deezerId) }
        try c.encode(tracks, forKey: .tracks)
        try c.encode(minQuality, forKey: .minQuality)
        if let playlist { try c.encode(playlist, forKey: .playlist) } else { try c.encodeNil(forKey: .playlist) }
        if again { try c.encode(again, forKey: .again) }
        if external { try c.encode("external", forKey: .via) }
        if let targetAlbum { try c.encode(targetAlbum, forKey: .targetAlbum) }
    }
}

struct HuntPick: Encodable, Sendable { var candidateId: String }

/// `POST /api/v1/playlists/navidrome`.
struct NavidromePlaylistRequest: Encodable, Sendable { var url: String }

/// The Navidrome playlist made from a pasted one.
struct NavidromePlaylist: Codable, Sendable, Equatable {
    var id: String
    var name: String
    var added: Int
    /// The original's songs the library doesn't have yet.
    var missing: Int

    /// "Playlist made, 3 missing".
    var summary: String { missing > 0 ? "Playlist made, \(missing) missing" : "Playlist made" }
}

/// `POST /api/v1/hunts/batch`: how many started, and how many were already going.
struct HuntBatch: Codable, Sendable, Equatable {
    var started: Int
    var already: Int
    /// Skipped: the library already has every track. Older servers leave it out.
    var inLibrary: Int? = nil

    /// "Getting 4, 8 in library".
    var summary: String {
        let going = started + already, had = inLibrary ?? 0
        if going == 0 { return "All in library" }
        return had > 0 ? "Getting \(going), \(had) in library" : "Getting \(going)"
    }
}

/// An album some of a playlist's songs are on.
struct PlaylistAlbum: Codable, Sendable, Equatable, Hashable, Identifiable {
    var artist: String
    var album: String
    var year: Int?
    var cover: String?
    var deezerId: Int64?
    var trackCount: Int?
    /// The playlist's songs on it.
    var songs: [String]
    var inLibrary: Bool
    /// How many of its tracks the library has, when it has some.
    var ownedTracks: Int? = nil

    var id: String { deezerId.map(String.init) ?? "\(artist)\n\(album)".lowercased() }

    func huntRequest(playlist: String?, quality: MinQuality) -> HuntRequest {
        HuntRequest(artist: artist, album: album, year: year, cover: cover, deezerId: deezerId,
                    minQuality: quality, playlist: playlist)
    }
}

/// `GET /api/v1/playlists/albums?url=`: a playlist as the albums its songs are on.
struct PlaylistAlbums: Codable, Sendable, Equatable {
    /// Kebab-case (`spotify`, `deezer`...). Kept as a string so new providers still decode.
    var provider: String
    var title: String
    var albums: [PlaylistAlbum]
    /// Songs whose album couldn't be found.
    var unmatched: [ResolvedTrack]
    var songs: Int
}

// MARK: - Notifications

struct InboxItem: Codable, Sendable, Identifiable, Equatable {
    var id: String
    /// Kebab-case, e.g. `review-ready`. Kept as a string so new kinds still decode.
    var kind: String
    var at: Int64
    var title: String
    var detail: String?
    /// A web-UI path such as `/review`.
    var link: String?
    var read: Bool
    /// The album it's about, for its cover.
    var artist: String? = nil
    var album: String? = nil
    var cover: String? = nil
    /// Who did it, for their picture; `actorAvatar` is its version (nil: no picture).
    var actor: String? = nil
    var actorAvatar: Int? = nil
    /// The album hunt it's about, to act on it from the inbox.
    var hunt: String? = nil
}

struct Inbox: Codable, Sendable, Equatable {
    var unread: Int
    var items: [InboxItem]
}

struct MarkRead: Encodable, Sendable { var ids: [String]? }

struct APNsStatus: Codable, Sendable, Equatable {
    var available: Bool
    var topic: String?
}

struct APNsRegistration: Encodable, Sendable {
    var token: String
    var environment: String
    var label: String
}
