import Foundation

/// Everything the Search tab pushes.
enum SearchRoute: Hashable {
    /// One person's copy, or one song of it, with the words it was found for (for its artwork).
    /// `gap` when it was looked for to fill one in.
    case release(Candidate, context: String? = nil, gap: SongGap? = nil)
    /// A catalogue album.
    case album(AlbumHit)
    case artist(String)
    case radar
    case stats
    /// One song and its words.
    case song(SongRef)
    /// Soulseek's results for these words, pushed in this stack (`FindResultsPage`).
    case find(String)
}

/// A song to show on its own page.
struct SongRef: Hashable, Sendable {
    var title: String
    var artist: String?
    var album: String?
    var year: Int?
    var cover: String?
    var durationSecs: Double?
    /// The song on Deezer, so it can be fetched on its own.
    var deezerId: Int64? = nil
    /// Set when a library album lacks it.
    var gap: SongGap? = nil
}

/// A song a library album lacks. Got by itself, it goes into that album, whatever edition it names.
struct SongGap: Hashable, Sendable {
    var album: TargetAlbum
    var title: String

    /// The album, when `files` are only this song.
    func album(for files: [CandidateFile]) -> TargetAlbum? {
        guard files.count == 1, let file = files.first else { return nil }
        let (name, wanted) = (SearchModel.key(Format.trackTitle(file.name)), SearchModel.key(title))
        guard !name.isEmpty, !wanted.isEmpty else { return nil }
        return name.contains(wanted) || wanted.contains(name) ? album : nil
    }
}
