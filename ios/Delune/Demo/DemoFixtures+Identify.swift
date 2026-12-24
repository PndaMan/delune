import Foundation

/// The demo's microphone: hears a song after a moment, or whatever the screenshot needs.
struct DemoListener: SongListener {
    func listen() async -> ListenOutcome {
        switch DemoMode.screen {
        case .identify:
            // The listening screen, held for its screenshot.
            try? await Task.sleep(for: .seconds(3600))
            return .noMatch
        case .identifyNone:
            return .noMatch
        case .identifyFailed:
            return .failed(.unreachable, code: "SHError 202")
        case .identifyOwned:
            return .match(DemoFixtures.identifiedSong(DemoCatalogue.kidA, track: "Idioteque", daysAgo: 0))
        default:
            try? await Task.sleep(for: .milliseconds(DemoMode.screen == .identifyMatch ? 300 : 2500))
            return .match(DemoFixtures.identifiedSong(DemoCatalogue.beTheCowboy, track: "Nobody", daysAgo: 0))
        }
    }

    func cancel() {}
}

extension DemoFixtures {
    static func identifiedSong(_ album: DemoAlbum, track: String, daysAgo: Double) -> IdentifiedSong {
        IdentifiedSong(
            id: "identified-\(album.title)-\(track)", title: track, artist: album.artist, album: album.title,
            year: album.year, cover: album.cover,
            identifiedAt: Date().addingTimeInterval(-daysAgo * 86_400 - 1800))
    }

    /// Songs identified before, for Search's home.
    static let identified: [IdentifiedSong] = [
        identifiedSong(DemoCatalogue.desire, track: "Welcome to My Island", daysAgo: 0),
        identifiedSong(DemoCatalogue.untrue, track: "Archangel", daysAgo: 1),
        identifiedSong(DemoCatalogue.jubilee, track: "Be Sweet", daysAgo: 4),
        identifiedSong(DemoCatalogue.punisher, track: "Kyoto", daysAgo: 9),
    ]
}
