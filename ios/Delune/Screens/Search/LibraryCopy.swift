import SwiftUI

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

    /// A folder's cover state from what the library holds: every track, some, or none.
    static func state(_ holding: LibraryHolding?, audio: [CandidateFile]) -> CoverState? {
        guard let holding, holding.owned else { return nil }
        let missing = missing(audio, in: holding).count
        if missing == 0 { return .inLibrary }
        return missing < audio.count ? .partial : nil
    }

    /// The one line under the confirm's title, e.g. "In library, FLAC 24/96".
    static func fact(_ holding: LibraryHolding?) -> String? {
        guard let holding, holding.owned else { return nil }
        return holding.qualityLabel.map { "In library, \($0)" } ?? "In library"
    }
}

/// What to confirm before downloading an album the library already has.
struct RepeatDownload: Identifiable {
    let id = UUID()
    let album: String
    let fact: String?
    let start: () -> Void
}

extension View {
    /// The native confirm before a repeat download: the album's name, Download anyway, Cancel.
    func repeatDownloadConfirm(_ ask: Binding<RepeatDownload?>) -> some View {
        confirmationDialog(
            ask.wrappedValue?.album ?? "",
            isPresented: Binding(get: { ask.wrappedValue != nil }, set: { if !$0 { ask.wrappedValue = nil } }),
            titleVisibility: .visible, presenting: ask.wrappedValue
        ) { item in
            Button("Download anyway") { item.start() }
            Button("Cancel", role: .cancel) {}
        } message: { item in
            if let fact = item.fact { Text(fact) }
        }
    }
}

/// One library lookup per album a minute for result rows, like the web's per-row query.
actor LibraryHoldings {
    static let shared = LibraryHoldings()
    private var found: [String: (at: Date, holding: LibraryHolding)] = [:]

    func lookup(artist: String?, album: String, context: String?, fetch: @Sendable () async -> LibraryHolding?) async -> LibraryHolding? {
        let key = "\(artist ?? "")|\(album)|\(context ?? "")"
        if let hit = found[key], hit.at.timeIntervalSinceNow > -60 { return hit.holding }
        guard let result = await fetch() else { return nil }
        found[key] = (Date(), result)
        return result
    }
}

extension AppModel {
    /// What the library holds of a Soulseek folder, cached for the session.
    func holding(artist: String?, album: String, context: String?) async -> LibraryHolding? {
        await LibraryHoldings.shared.lookup(artist: artist, album: album, context: context) {
            try? await self.api { try await $0.libraryAlbum(artist: artist, album: album, context: context) }
        }
    }
}
