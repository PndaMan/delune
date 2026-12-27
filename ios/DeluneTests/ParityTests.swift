import Foundation
import Testing

@testable import Delune

@Suite struct ParityTests {
    @Test func timedWordsLoseTheirStamps() {
        let lyrics = Lyrics(synced: "[00:12.34] First line  \n[01:02] Second line\n\n[01:10.5]Third", plain: nil)
        #expect(LyricsText.lines(lyrics) == ["First line", "Second line", "", "Third"])
    }

    @Test func plainWordsWinOverTimedOnes() {
        let lyrics = Lyrics(synced: "[00:01.00] timed", plain: "plain")
        #expect(LyricsText.lines(lyrics) == ["plain"])
    }

    @Test func blankLinesSplitVerses() {
        let verses = LyricsText.verses(["", "a", "b", "", "", "c", " ", ""])
        #expect(verses == [["a", "b"], ["c"]])
    }

    @Test func integrationStateLines() {
        var deezer = DemoFixtures.demoIntegrations[0]
        #expect(IntegrationText.state(deezer) == "Connected as demo-listener · Premium · lossless")
        deezer.account?.lossless = false
        #expect(IntegrationText.state(deezer) == "Connected as demo-listener · Premium · lossless not on this plan")
        deezer.state = "needs-reconnect"
        #expect(IntegrationText.state(deezer) == "Needs reconnecting")
        let qobuz = DemoFixtures.demoIntegrations[1]
        #expect(IntegrationText.state(qobuz) == "Not connected")
        #expect(IntegrationText.moved(["deezer", "qobuz", "tidal"], "qobuz", by: -1) == ["qobuz", "deezer", "tidal"])
        #expect(IntegrationText.moved(["deezer", "qobuz"], "deezer", by: -1) == ["deezer", "qobuz"])
        #expect(IntegrationText.howTo("deezer")?.contains("arl") == true)
    }

    @Test func soundcloudPaths() {
        #expect(SoundcloudPath.of("https://soundcloud.com/flume/never-be-like-you") == "flume/never-be-like-you")
        #expect(SoundcloudPath.of("https://m.soundcloud.com/flume/never-be-like-you?si=x") == "flume/never-be-like-you")
        #expect(SoundcloudPath.of("https://example.com/flume") == nil)
        #expect(SoundcloudPath.of("https://soundcloud.com/") == nil)
    }

    @Test func bandcampPrices() {
        var offer = BandcampOffer(url: "", title: "", artist: "", price: 0, currency: "GBP", nameYourPrice: true,
                                  owned: false, purchase: nil)
        #expect(BandcampPrice.text(offer) == "Name your price")
        offer.price = nil
        #expect(BandcampPrice.text(offer) == nil)
        offer.price = 5
        #expect(BandcampPrice.text(offer)?.hasSuffix("or more") == true)
    }

    @Test func linkAlbums() {
        let album = ResolvedLink(provider: "bandcamp", kind: "album", title: "Volume Alpha", artist: "C418", album: nil,
                                 year: nil, tracks: [], query: "")
        let track = ResolvedLink(provider: "sound-cloud", kind: "track", title: "Song", artist: "A", album: "Skin",
                                 year: nil, tracks: [], query: "")
        #if canImport(SwiftUI)
        #expect(ResolvedLinkActions.album(of: album) == "Volume Alpha")
        #expect(ResolvedLinkActions.album(of: track) == "Skin")
        #expect(ResolvedLinkActions.isSoundcloud(track.provider))
        #endif
        #expect(ProviderName.of("sound-cloud") == "SoundCloud")
    }
}
