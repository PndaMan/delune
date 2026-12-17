import AVFAudio
import Foundation
import Observation
import ShazamKit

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

/// Why Identify couldn't listen or ask.
enum IdentifyProblem: Equatable, Sendable {
    /// The microphone is off for delune.
    case microphone
    /// The app's ID doesn't have ShazamKit switched on (Apple developer portal, App Services).
    case notSetUp
    /// Shazam didn't answer.
    case unreachable

    var message: String {
        switch self {
        case .microphone: "delune can't use the microphone"
        case .notSetUp: "Shazam isn't switched on for this app yet"
        case .unreachable: "Couldn't reach Shazam"
        }
    }
}

/// What one listen came to.
enum ListenOutcome: Sendable, Equatable {
    case match(IdentifiedSong)
    case noMatch
    case failed(IdentifyProblem)
}

/// Listens until it hears a song (or gives up). `cancel()` stops a listen under way.
protocol SongListener: Sendable {
    func listen() async -> ListenOutcome
    func cancel()
}

/// Shazam's catalogue, through ShazamKit's managed session (it records and matches by itself).
final class ShazamListener: SongListener, @unchecked Sendable {
    // Only touched through listen() and cancel(), which ShazamKit allows from any thread.
    private let session = SHManagedSession()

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
            return .failed(Self.problem(error))
        }
    }

    func cancel() { session.cancel() }

    /// A refused match is almost always the app's ID missing ShazamKit; anything else, Shazam not answering.
    static func problem(_ error: any Error) -> IdentifyProblem {
        let text = Self.describe(error as NSError).lowercased()
        let refused = ["401", "403", "unauthor", "forbidden", "entitle", "token", "not permitted", "developer"]
        return refused.contains { text.contains($0) } ? .notSetUp : .unreachable
    }

    private static func describe(_ error: NSError) -> String {
        var text = "\(error.domain) \(error.code) \(error.localizedDescription) \(error.userInfo)"
        if let underlying = error.userInfo[NSUnderlyingErrorKey] as? NSError { text += " " + describe(underlying) }
        return text
    }
}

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
    static let shared = IdentifyHistory()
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

@MainActor
@Observable
final class IdentifyModel {
    enum Phase: Equatable {
        case listening
        case found(IdentifiedSong)
        case noMatch
        case failed(IdentifyProblem)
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
            case .failed(let problem):
                Haptics.error()
                phase = .failed(problem)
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
