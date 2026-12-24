import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// What the library already holds of an album, against a copy about to be downloaded.
enum LibraryCopy {
    /// Whether a copy of `chosen` quality would only repeat the library's: its copy is the same
    /// tier or better (lossy < lossless < hi-res). Unknown quality on either side is no upgrade.
    static func isRepeat(library: Quality?, chosen: QualityTier) -> Bool {
        guard let library else { return true }
        return chosen == .unknown || QualityTier(library) >= chosen
    }

    static func isRepeat(library: Quality?, chosen: Quality?) -> Bool {
        isRepeat(library: library, chosen: QualityTier(chosen))
    }

    /// Whether downloading `files` of `candidate` needs a confirm first: the library has every one
    /// of them, at the same quality or better.
    static func needsConfirm(_ holding: LibraryHolding?, candidate: Candidate, files: [CandidateFile]) -> Bool {
        guard let holding, holding.owned, !files.isEmpty else { return false }
        return missing(files, in: holding).isEmpty && isRepeat(library: holding.quality, chosen: candidate.quality)
    }

    /// The audio files the library doesn't have yet (all of them when the album isn't there).
    static func missing(_ audio: [CandidateFile], in holding: LibraryHolding?) -> [CandidateFile] {
        guard let holding, holding.owned else { return audio }
        let owned = Set(holding.tracks.map { SearchModel.key($0.title) })
        return audio.filter { !owned.contains(SearchModel.key(Format.trackTitle($0.name))) }
    }

    /// A folder's cover state from what the library holds: every track, some, or the album with
    /// none of its songs named alike (files named "Track 01", say), which is still the album.
    static func state(_ holding: LibraryHolding?, audio: [CandidateFile]) -> CoverState? {
        guard let holding, holding.owned else { return nil }
        let missing = missing(audio, in: holding).count
        return missing > 0 && missing < audio.count ? .partial : .inLibrary
    }

    /// The library's album a copy repeats, to open in place of the copy (Apple Music opens your
    /// copy of what you have). Nil when the copy would add something.
    static func libraryAlbum(_ holding: LibraryHolding?, audio: [CandidateFile]) -> AlbumHit? {
        guard state(holding, audio: audio) == .inLibrary, let holding, let album = holding.album, let artist = holding.artist
        else { return nil }
        return AlbumHit(title: album, artist: artist, year: holding.year, cover: nil)
    }

    /// The toast's words, e.g. "In your library as FLAC 24/96".
    static func fact(_ holding: LibraryHolding?) -> String? {
        guard let holding, holding.owned else { return nil }
        return holding.qualityLabel.map { "In your library as \($0)" } ?? "In your library"
    }
}

/// A download that would only repeat the library's copy, held back until "Get again".
struct RepeatDownload: Identifiable {
    let id = UUID()
    let album: String
    let fact: String?
    let start: () -> Void

    /// What the toast says.
    var message: String { fact ?? "In your library" }
}

#if canImport(SwiftUI)
extension View {
    /// A repeat download asks nothing: a toast says what the library has, with "Get again" to go
    /// ahead (Apple Music and Spotify don't ask before a download; simplicity audit S19). The
    /// binding clears as soon as the toast is up, so the caller can ask again.
    func repeatDownloadConfirm(_ ask: Binding<RepeatDownload?>) -> some View {
        onChange(of: ask.wrappedValue?.id, initial: true) { _, id in
            guard id != nil, let item = ask.wrappedValue else { return }
            ask.wrappedValue = nil
            Toasts.shared.show(item.message, action: (title: "Get again", run: item.start))
        }
    }
}
#endif

/// What the library holds of the albums on screen: asked once a minute per album, like the web's
/// per-row query, and readable at once so a row's tap and marks follow the last answer.
@MainActor @Observable
final class LibraryHoldings {
    @OnePerLaunch static var shared = LibraryHoldings()
    private(set) var found: [String: LibraryHolding] = [:]
    @ObservationIgnored private var asked: [String: Date] = [:]

    nonisolated static func key(artist: String?, album: String, context: String?) -> String {
        "\(artist ?? "")|\(album)|\(context ?? "")"
    }

    func known(artist: String?, album: String, context: String?) -> LibraryHolding? {
        found[Self.key(artist: artist, album: album, context: context)]
    }

    func lookup(artist: String?, album: String, context: String?, fetch: () async -> LibraryHolding?) async -> LibraryHolding? {
        let key = Self.key(artist: artist, album: album, context: context)
        if let hit = found[key], let at = asked[key], at.timeIntervalSinceNow > -60 { return hit }
        guard let result = await fetch() else { return found[key] }
        asked[key] = Date()
        if found[key] != result { found[key] = result }
        return result
    }
}

extension AppModel {
    /// What the library holds of a Soulseek folder or catalogue album, cached for the session.
    func holding(artist: String?, album: String, context: String?) async -> LibraryHolding? {
        await LibraryHoldings.shared.lookup(artist: artist, album: album, context: context) {
            try? await self.api { try await $0.libraryAlbum(artist: artist, album: album, context: context) }
        }
    }

    /// The last answer for an album, without asking.
    func knownHolding(artist: String?, album: String, context: String?) -> LibraryHolding? {
        LibraryHoldings.shared.known(artist: artist, album: album, context: context)
    }
}
