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
            parityRoute("GET", "/integrations") { _ in .ok(demoIntegrations) },
            parityRoute("PUT", "/integrations/order") { _ in .ok(demoIntegrations) },
            parityRoute("PUT", "/integrations/:provider") { request in demoIntegration(request) },
            parityRoute("POST", "/integrations/:provider/check") { request in demoIntegration(request) },
            parityRoute("DELETE", "/integrations/:provider/credential") { request in demoIntegration(request) },
            parityRoute("POST", "/integrations/:provider/login") { _ in .ok(demoTidalLogin) },
            parityRoute("GET", "/integrations/:provider/login") { _ in .ok(demoTidalLogin) },
        ]
    }

    /// Settings → Integrations in the demo: Deezer connected (a made-up account), the rest not yet.
    static let demoIntegrations: [Integration] = {
        func service(_ provider: String, _ name: String, _ position: Int, kind: String = "line") -> Integration {
            Integration(provider: provider, name: name, enabled: false, state: "not-connected", credentialSet: false,
                        credentialKind: kind, program: "/opt/delune-rip/delune-rip",
                        args: IntegrationArgs(check: ["check", "{provider}"], fetch: ["fetch", provider, "--out", "{output}"]),
                        perDay: 20, usedToday: 0, position: position, inUse: false)
        }
        var deezer = service("deezer", "Deezer", 1)
        deezer.enabled = true
        deezer.state = "connected"
        deezer.credentialSet = true
        deezer.account = IntegrationAccount(account: "demo-listener", plan: "Premium", lossless: true)
        deezer.usedToday = 3
        deezer.inUse = true
        return [deezer, service("qobuz", "Qobuz", 2), service("tidal", "Tidal", 3, kind: "sign-in"),
                service("youtube-music", "YouTube Music", 4, kind: "lines")]
    }()

    static let demoTidalLogin = IntegrationLogin(state: "waiting", open: "https://link.tidal.com/DEMO1", code: "DEMO1")

    private static func demoIntegration(_ request: DemoRequest) -> Response {
        let provider = request.segments.dropFirst().first
        guard let found = demoIntegrations.first(where: { $0.provider == provider }) else {
            return .failure(404, "not-an-integration", "That isn't an integration.")
        }
        return .ok(found)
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
