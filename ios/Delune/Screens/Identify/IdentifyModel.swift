import Foundation
import Observation
#if canImport(AVFAudio)
    import AVFAudio
    import OSLog
    import ShazamKit
#endif

// Song identify: Shazam's catalogue through ShazamKit, then the album it's on (Apple's catalogue),
// then what delune knows of that album (in the library, getting it). The listening itself is behind
// `SongListener`, so the demo and tests can stand in for the microphone.

/// A song Shazam named, as delune keeps it (the last few, on this phone).
struct IdentifiedSong: Codable, Sendable, Equatable, Hashable, Identifiable {
    var id: String = UUID().uuidString
    var title: String
    var artist: String
    /// The album it's on, once known.
    var album: String?
    var year: Int?
    /// Shazam's artwork, then the catalogue's.
    var cover: String?
    var appleMusicID: String?
    var identifiedAt: Date = Date()

    /// The album's page in Search, when the album is known.
    var albumHit: AlbumHit? {
        guard let album, !album.isEmpty else { return nil }
        return AlbumHit(title: album, artist: artist, year: year, cover: cover)
    }

    /// Get best copy of the album it's on.
    func huntRequest(minQuality: MinQuality = .lossless) -> HuntRequest? {
        guard let album, !album.isEmpty, !artist.isEmpty else { return nil }
        return HuntRequest(artist: artist, album: album, year: year, cover: cover, minQuality: minQuality)
    }

    /// What to search Soulseek for when the album isn't known.
    var searchQuery: String { "\(artist) \(title)" }

    /// The album and year under the artist: "Hounds of Love, 1985".
    var albumLine: String? {
        let parts = [album, year.map(String.init)].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    /// Fills in what delune's catalogue knows of the album: its own title, year and cover.
    mutating func adopt(_ info: AlbumInfo) {
        album = info.title
        if let year = info.year { self.year = year }
        if cover == nil { cover = info.cover }
    }
}

extension IdentifiedSong {
    /// "Today", "Yesterday", "Sun" this week, else "3 Mar".
    func dayLabel(now: Date = Date(), calendar: Calendar = .current) -> String {
        if calendar.isDate(identifiedAt, inSameDayAs: now) { return "Today" }
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: identifiedAt), to: calendar.startOfDay(for: now)).day ?? 0
        if days == 1 { return "Yesterday" }
        if days > 1, days < 7 { return identifiedAt.formatted(.dateTime.weekday(.abbreviated)) }
        return identifiedAt.formatted(.dateTime.day().month(.abbreviated))
    }
}

/// Why Identify couldn't listen or ask.
enum IdentifyProblem: Equatable, Sendable {
    /// The microphone is off for delune.
    case microphone
    /// Shazam refused the app: its ID doesn't have ShazamKit switched on (developer portal, App Services).
    case notSetUp
    /// The phone has no connection.
    case offline
    /// Shazam's servers didn't answer, or answered with an error.
    case unreachable
    /// The audio couldn't be turned into something Shazam can match (too short, broken up, odd format).
    case couldntHear
    /// ShazamKit itself failed.
    case shazamFailed

    var message: String {
        switch self {
        case .microphone: "delune can't use the microphone"
        case .notSetUp: "Shazam isn't switched on for this app yet"
        case .offline: "You're offline"
        case .unreachable: "Couldn't reach Shazam"
        case .couldntHear: "Couldn't hear it clearly"
        case .shazamFailed: "Shazam ran into a problem"
        }
    }
}

/// What one listen came to.
enum ListenOutcome: Sendable, Equatable {
    case match(IdentifiedSong)
    case noMatch
    /// `code` names the error for a bug report, like "SHError 202".
    case failed(IdentifyProblem, code: String? = nil)
}

/// Listens until it hears a song (or gives up). `cancel()` stops a listen under way.
protocol SongListener: Sendable {
    func listen() async -> ListenOutcome
    func cancel()
}

#if canImport(ShazamKit)
/// Shazam's catalogue, through ShazamKit's managed session (it records and matches by itself).
final class ShazamListener: SongListener, @unchecked Sendable {
    // Only touched through listen() and cancel(), which ShazamKit allows from any thread.
    private let session = SHManagedSession()
    private static let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "delune", category: "identify")

    func listen() async -> ListenOutcome {
        switch await session.result() {
        case .match(let match):
            guard let item = match.mediaItems.first, let title = item.title else { return .noMatch }
            return .match(IdentifiedSong(
                title: title, artist: item.artist ?? "", cover: item.artworkURL?.absoluteString,
                appleMusicID: item.appleMusicID))
        case .noMatch:
            return .noMatch
        case .error(let error, _):
            let chain = Self.chain(error)
            let problem = Self.problem(error)
            Self.report(chain, problem: problem)
            return .failed(problem, code: Self.code(chain))
        }
    }

    func cancel() { session.cancel() }

    /// The error and every error under it (NSUnderlyingErrorKey, then NSMultipleUnderlyingErrorsKey), outermost first.
    static func chain(_ error: any Error) -> [NSError] {
        var chain: [NSError] = []
        var queue = [error as NSError]
        while !queue.isEmpty, chain.count < 16 {
            let next = queue.removeFirst()
            chain.append(next)
            if let underlying = next.userInfo[NSUnderlyingErrorKey] as? NSError { queue.append(underlying) }
            if let many = next.userInfo[NSMultipleUnderlyingErrorsKey] as? [NSError] { queue.append(contentsOf: many) }
        }
        return chain
    }

    /// What went wrong, by ShazamKit's own codes and the network errors under them. Only an
    /// actual refusal (an authentication challenge, a 401 or 403, a missing entitlement) means
    /// ShazamKit isn't switched on for the app.
    static func problem(_ error: any Error) -> IdentifyProblem {
        let chain = chain(error)
        if chain.contains(where: isRefusal) { return .notSetUp }
        if chain.contains(where: isOffline) { return .offline }
        if chain.contains(where: { $0.domain == NSURLErrorDomain }) { return .unreachable }
        guard let shazam = chain.first(where: { $0.domain == SHErrorDomain }) else { return .shazamFailed }
        switch SHError.Code(rawValue: shazam.code) {
        case .invalidAudioFormat, .audioDiscontinuity, .signatureInvalid, .signatureDurationInvalid:
            return .couldntHear
        case .matchAttemptFailed, .mediaItemFetchFailed:
            return .unreachable
        default:
            // internalError, the custom catalogue and library codes (delune uses neither), and any new code.
            return .shazamFailed
        }
    }

    /// "SHError 202", then the innermost cause when it's another error: "SHError 202 (NSURLErrorDomain -1009)".
    static func code(_ chain: [NSError]) -> String? {
        guard let first = chain.first else { return nil }
        let outer = label(first)
        guard let last = chain.last, chain.count > 1 else { return outer }
        return "\(outer) (\(label(last)))"
    }

    private static func label(_ error: NSError) -> String {
        error.domain == SHErrorDomain ? "SHError \(error.code)" : "\(error.domain) \(error.code)"
    }

    private static func isRefusal(_ error: NSError) -> Bool {
        switch (error.domain, error.code) {
        case (NSURLErrorDomain, NSURLErrorUserAuthenticationRequired),
             (NSURLErrorDomain, NSURLErrorUserCancelledAuthentication),
             (NSOSStatusErrorDomain, -34018): // errSecMissingEntitlement
            return true
        default:
            let status = ["statusCode", "HTTPStatusCode", "NSHTTPStatusCode"]
                .lazy.compactMap { error.userInfo[$0] as? Int }.first
                ?? (error.userInfo["NSErrorFailingURLResponseKey"] as? HTTPURLResponse)?.statusCode
            return status == 401 || status == 403
        }
    }

    private static func isOffline(_ error: NSError) -> Bool {
        guard error.domain == NSURLErrorDomain else { return false }
        return [NSURLErrorNotConnectedToInternet, NSURLErrorNetworkConnectionLost, NSURLErrorDataNotAllowed,
                NSURLErrorInternationalRoamingOff, NSURLErrorCallIsActive].contains(error.code)
    }

    /// The whole chain to the device log (Console, sysdiagnose). Domains and codes are public;
    /// descriptions stay private, since they can carry addresses. No audio is ever logged.
    private static func report(_ chain: [NSError], problem: IdentifyProblem) {
        let bundle = Bundle.main.bundleIdentifier ?? "?"
        log.error("Identify failed as \(String(describing: problem), privacy: .public) in \(bundle, privacy: .public)")
        for (depth, error) in chain.enumerated() {
            log.error("""
            Identify error \(depth, privacy: .public): \(error.domain, privacy: .public) \(error.code, privacy: .public) \
            \(error.localizedDescription, privacy: .private) \(error.userInfo.keys.sorted().joined(separator: ","), privacy: .public)
            """)
        }
    }
}
#endif

// MARK: - The album a song is on

/// Shazam names the song, not its album; Apple's catalogue knows which album an Apple Music song
/// is on (the public iTunes lookup: no key, no account).
enum AlbumLookup {
    struct Found: Equatable, Sendable {
        var album: String
        var year: Int?
        var cover: String?
    }

    static func album(appleMusicID: String) async -> Found? {
        guard appleMusicID.allSatisfy(\.isNumber),
              var components = URLComponents(string: "https://itunes.apple.com/lookup") else { return nil }
        components.queryItems = [URLQueryItem(name: "id", value: appleMusicID)]
        if let region = Locale.current.region?.identifier {
            components.queryItems?.append(URLQueryItem(name: "country", value: region))
        }
        guard let url = components.url else { return nil }
        var request = URLRequest(url: url, timeoutInterval: 8)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        guard let (data, response) = try? await URLSession.shared.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        return parse(data)
    }

    /// The first result's album, year and big artwork.
    static func parse(_ data: Data) -> Found? {
        struct Lookup: Decodable {
            struct Item: Decodable {
                var collectionName: String?
                var releaseDate: String?
                var artworkUrl100: String?
            }
            var results: [Item]
        }
        guard let item = (try? JSONDecoder().decode(Lookup.self, from: data))?.results.first,
              let name = item.collectionName.map(clean), !name.isEmpty else { return nil }
        let year = item.releaseDate.flatMap { Int($0.prefix(4)) }
        // 100x100bb.jpg is a size in the address; ask for a big one.
        let cover = item.artworkUrl100?.replacingOccurrences(of: "100x100bb", with: "1000x1000bb")
        return Found(album: name, year: year, cover: cover)
    }

    /// "Running Up That Hill - Single" → "Running Up That Hill".
    static func clean(_ name: String) -> String {
        var name = name.trimmingCharacters(in: .whitespaces)
        for suffix in [" - Single", " - EP"] where name.hasSuffix(suffix) {
            name.removeLast(suffix.count)
        }
        return name.trimmingCharacters(in: .whitespaces)
    }
}

// MARK: - Past identifies

/// The last songs identified on this phone, newest first. Local only; the demo keeps its own.
@MainActor
@Observable
final class IdentifyHistory {
    @OnePerLaunch static var shared = IdentifyHistory()
    static let limit = 30
    private static let key = "delune.identified"

    private(set) var songs: [IdentifiedSong]
    @ObservationIgnored private let defaults: UserDefaults?

    init(defaults: UserDefaults?, songs: [IdentifiedSong] = []) {
        self.defaults = defaults
        self.songs = defaults.flatMap { $0.data(forKey: Self.key) }
            .flatMap { try? JSONDecoder().decode([IdentifiedSong].self, from: $0) } ?? songs
    }

    private convenience init() {
        if DemoMode.isOn {
            self.init(defaults: nil, songs: DemoFixtures.identified)
        } else {
            self.init(defaults: .standard)
        }
    }

    /// Adds (or refreshes) a song at the top. The same song twice keeps only the newest.
    func add(_ song: IdentifiedSong) {
        songs.removeAll { $0.id == song.id || ($0.title == song.title && $0.artist == song.artist) }
        songs.insert(song, at: 0)
        if songs.count > Self.limit { songs.removeLast(songs.count - Self.limit) }
        save()
    }

    func remove(_ song: IdentifiedSong) {
        songs.removeAll { $0.id == song.id }
        save()
    }

    private func save() {
        guard let defaults, let data = try? JSONEncoder().encode(songs) else { return }
        defaults.set(data, forKey: Self.key)
    }
}

// MARK: - One identify

/// What the Identify screen shows over everything.
struct IdentifyRequest: Identifiable, Equatable {
    enum Start: Equatable {
        case listen
        case result(IdentifiedSong)
    }

    let id = UUID()
    var start: Start
}

#if canImport(ShazamKit)
@MainActor
@Observable
final class IdentifyModel {
    enum Phase: Equatable {
        case listening
        case found(IdentifiedSong)
        case noMatch
        case failed(IdentifyProblem, code: String? = nil)
    }

    private(set) var phase: Phase
    /// What delune's catalogue says of the album: its tracks, and whether the library has it.
    private(set) var album: AlbumInfo?
    /// Still working out which album the song is on.
    private(set) var resolving = false

    @ObservationIgnored private let makeListener: @Sendable () -> any SongListener
    @ObservationIgnored private var listener: (any SongListener)?
    @ObservationIgnored private var task: Task<Void, Never>?
    private var app: AppModel { AppModel.shared }

    init(start: IdentifyRequest.Start, makeListener: (@Sendable () -> any SongListener)? = nil) {
        if let makeListener {
            self.makeListener = makeListener
        } else if DemoMode.isOn {
            self.makeListener = { DemoListener() }
        } else {
            self.makeListener = { ShazamListener() }
        }
        switch start {
        case .listen: phase = .listening
        case .result(let song): phase = .found(song)
        }
    }

    var song: IdentifiedSong? {
        if case .found(let song) = phase { return song }
        return nil
    }

    /// The library has every track of the album, as delune's catalogue sees it.
    var inLibrary: Bool { album?.inLibrary?.inLibrary == true }

    /// Starts listening, or resolves the past result it opened with.
    func begin() {
        if let song { resolve(song, save: false) } else { listen() }
    }

    func listen() {
        cancel()
        album = nil
        phase = .listening
        task = Task { [weak self] in
            guard let self else { return }
            if !DemoMode.isOn, !(await Self.microphoneAllowed()) {
                phase = .failed(.microphone)
                return
            }
            let listener = makeListener()
            self.listener = listener
            let outcome = await listener.listen()
            self.listener = nil
            guard !Task.isCancelled else { return }
            switch outcome {
            case .match(let song):
                Haptics.success()
                phase = .found(song)
                resolve(song, save: true)
            case .noMatch:
                Haptics.error()
                phase = .noMatch
            case .failed(let problem, let code):
                Haptics.error()
                phase = .failed(problem, code: code)
            }
        }
    }

    func cancel() {
        task?.cancel()
        task = nil
        listener?.cancel()
        listener = nil
    }

    /// Which album, then what delune knows of it. Saves the song once its album is known (or not).
    private func resolve(_ found: IdentifiedSong, save: Bool) {
        resolving = true
        Task { [weak self] in
            guard let self else { return }
            var song = found
            if song.album == nil, let id = song.appleMusicID, let lookup = await AlbumLookup.album(appleMusicID: id) {
                song.album = lookup.album
                song.year = song.year ?? lookup.year
                song.cover = song.cover ?? lookup.cover
            }
            if let album = song.album, !song.artist.isEmpty,
               let info = try? await app.api({ [artist = song.artist] in try await $0.album(artist: artist, title: album) }) {
                // Only the catalogue's own album when it's the same artist (it answers its best guess).
                if info.artist.map({ AppModel.coverKey($0) == AppModel.coverKey(song.artist) }) ?? true {
                    song.adopt(info)
                    self.album = info
                }
            }
            resolving = false
            guard case .found(let current) = phase, current.id == found.id else { return }
            phase = .found(song)
            if save { IdentifyHistory.shared.add(song) }
        }
    }

    private static func microphoneAllowed() async -> Bool {
        switch AVAudioApplication.shared.recordPermission {
        case .granted: return true
        case .denied: return false
        default: return await AVAudioApplication.requestRecordPermission()
        }
    }
}
#endif
