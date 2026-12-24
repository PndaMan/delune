import Foundation

/// Everything the Search tab pushes.
enum SearchRoute: Hashable {
    /// One person's copy, or one song of it, with the words it was found for (for its artwork).
    case release(Candidate, context: String? = nil)
    /// A catalogue album.
    case album(AlbumHit)
    case artist(String)
    case radar
    case stats
    /// One song and its words.
    case song(SongRef)
    /// Soulseek's results for these words, pushed in this stack (`FindResultsPage`).
    case find(String)
    case option(OptionScreen)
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
}
