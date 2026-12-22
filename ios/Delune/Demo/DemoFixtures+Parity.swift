import Foundation

// The demo server's answers for a song's words, Bandcamp and SoundCloud links, and fetching a
// link with the server's own program (`song`, `link-bandcamp`, `link-soundcloud` screenshots).
extension DemoFixtures {
    private static func parityRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static let demoBandcampLink = "https://c418.bandcamp.com/album/volume-alpha"
    static let demoSoundcloudLink = "https://soundcloud.com/flume/never-be-like-you"

    /// Listed ahead of every other route.
    static var parityRoutes: [Route] {
        [
            parityRoute("GET", "/music/lyrics") { _ in .ok(demoLyrics) },
            parityRoute("GET", "/bandcamp/release") { request in
                guard request.value("artist")?.lowercased() == "c418" else {
                    return .failure(404, "not-on-bandcamp", "That isn't on Bandcamp.")
                }
                return .ok(BandcampOffer(url: demoBandcampLink, title: "Volume Alpha", artist: "C418", price: 7,
                                         currency: "GBP", nameYourPrice: false, owned: true, purchase: "p-volume-alpha"))
            },
            parityRoute("POST", "/bandcamp/purchases/:id/download") { _ in .ok(downloads[0]) },
            parityRoute("GET", "/soundcloud/track") { _ in
                .ok(SoundcloudTrackDetail(title: "Never Be Like You", artist: "Flume", url: demoSoundcloudLink,
                                          artwork: nil, durationSecs: 234, album: "Skin", freeDownload: demoSoundcloudLink))
            },
            parityRoute("GET", "/external") { _ in
                .ok(ExternalSource(enabled: true, program: "yt-dlp", arguments: ["{url}", "-o", "{output}/%(title)s.%(ext)s"],
                                   mode: "command", checkArguments: ["--version"], webhookUrl: "", secretSet: false,
                                   name: "yt-dlp"))
            },
            parityRoute("PUT", "/external") { _ in
                .ok(ExternalSource(enabled: true, program: "yt-dlp", arguments: ["{url}", "-o", "{output}/%(title)s.%(ext)s"],
                                   mode: "command", checkArguments: ["--version"], webhookUrl: "", secretSet: false,
                                   name: "yt-dlp"))
            },
            parityRoute("POST", "/external/test") { _ in .ok(ExternalTest(ok: true, line: "2026.11.02")) },
            parityRoute("POST", "/external/fetch") { _ in .ok(downloads[0]) },
        ]
    }

    /// Words written for the demo.
    static let demoLyrics = Lyrics(synced: nil, plain: """
        Streetlights hum a note I almost know
        Your coat still on the chair from long ago
        I leave the window open for the rain

        And every train goes somewhere I have been
        The radio is playing in between
        I turn it up and drive it home again

        Slow down, slow down
        The night is only borrowed
        Slow down, slow down
        We'll give it back tomorrow
        """)

    /// Pasted Bandcamp and SoundCloud links: what they are, then nobody sharing them.
    static func parityStream(for q: String) -> [(delay: Duration, data: String)]? {
        func json(_ value: some Encodable) -> String {
            (try? APIClient.encoder.encode(value)).flatMap { String(data: $0, encoding: .utf8) } ?? "null"
        }
        let link: ResolvedLink
        if q == demoBandcampLink {
            link = ResolvedLink(provider: "bandcamp", kind: "album", title: "Volume Alpha", artist: "C418", album: nil,
                                year: 2011, tracks: [], query: "C418 Volume Alpha")
        } else if q == demoSoundcloudLink {
            link = ResolvedLink(provider: "sound-cloud", kind: "track", title: "Never Be Like You", artist: "Flume",
                                album: "Skin", year: 2016, tracks: [], query: "Flume Never Be Like You")
        } else {
            return nil
        }
        return [
            (.milliseconds(150), #"{"type":"resolved","link":\#(json(link))}"#),
            (.milliseconds(100), #"{"type":"started","query":\#(json(link.query)),"timeout_secs":20}"#),
            (.milliseconds(700), #"{"type":"finished","peers":12,"candidates":0}"#),
        ]
    }
}
