import Foundation

// The demo server's answers for the Search tab: artists, radar, stats, follows, library lookups,
// pasted playlist links and a search that takes its time (for the running-search screenshot).
extension DemoFixtures {
    private static func searchRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    /// Listed ahead of the shared routes, so these win where both answer.
    static var searchRoutes: [Route] {
        [
            searchRoute("GET", "/classify") { request in
                let q = request.value("q") ?? ""
                if q.isEmpty { return .json(#"{"kind":"empty"}"#) }
                if q.lowercased().hasPrefix("http") {
                    let entity = q.contains("/playlist/") ? "playlist" : (q.contains("/track/") ? "track" : "album")
                    let provider = q.contains("deezer") ? "deezer" : (q.contains("apple") ? "apple-music" : "spotify")
                    return .ok(["kind": "link", "provider": provider, "entity": entity, "id": "37i9dQZF1DX"])
                }
                return .ok(["kind": "text", "query": q])
            },
            searchRoute("GET", "/music/artist") { request in .ok(artistInfo(request.value("name") ?? "Radiohead")) },
            searchRoute("GET", "/library/album") { request in
                .ok(libraryHolding(artist: request.value("artist"), album: request.value("album") ?? ""))
            },
            searchRoute("GET", "/library/album/songs") { request in
                albumSongs(artist: request.value("artist"), album: request.value("album") ?? "")
            },
            searchRoute("POST", "/library/album/missing") { _ in .ok(gapsSongs(.getting)) },
            searchRoute("GET", "/radar") { _ in .ok(searchRadar) },
            searchRoute("GET", "/stats") { _ in .ok(searchStats) },
            searchRoute("GET", "/playlists/albums") { _ in .ok(searchPlaylist) },
            searchRoute("GET", "/follows") { _ in .ok(follows) },
            searchRoute("POST", "/follows") { request in
                let artist = (request.body.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] })?["artist"] as? String
                return .ok(Follow(artist: artist ?? "Radiohead", deezerId: 399, picture: nil))
            },
            searchRoute("GET", "/follows/albums") { _ in .ok(albumFollows) },
            searchRoute("POST", "/follows/albums") { request in
                let body = request.body.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
                return .ok(AlbumFollow(id: 12_047_952, artist: body?["artist"] as? String ?? "Radiohead",
                                       title: body?["album"] as? String ?? "OK Computer", cover: nil))
            },
        ]
    }

    // MARK: Artists

    /// Releases the catalogue knows beyond the demo's own albums, by artist.
    private static let moreReleases: [String: [(String, Int, String)]] = [
        "Radiohead": [("Pablo Honey", 1993, "album"), ("The Bends", 1995, "album"), ("Amnesiac", 2001, "album"),
                      ("Hail to the Thief", 2003, "album"), ("The King of Limbs", 2011, "album"),
                      ("A Moon Shaped Pool", 2016, "album"), ("Daydreaming", 2016, "single"),
                      ("I Promise", 2017, "single"), ("Airbag / How Am I Driving?", 1998, "ep")],
        "Four Tet": [("Pause", 2001, "album"), ("There Is Love in You", 2010, "album"), ("New Energy", 2017, "album"),
                     ("Three", 2024, "album"), ("Three Drums", 2026, "single")],
        "Burial": [("Burial", 2006, "album"), ("Kindred", 2012, "ep"), ("Rival Dealer", 2013, "ep"),
                   ("Antidawn", 2022, "ep"), ("Dreamfear / Boy Sent from Above", 2024, "single")],
    ]

    static func artistInfo(_ name: String) -> ArtistInfo {
        let own = DemoCatalogue.all.filter { $0.artist.lowercased() == name.lowercased() }
        let artist = own.first?.artist ?? name
        let owned: Set<String> = ["OK Computer", "Kid A", "In Rainbows", "Untrue", "Rounds"]
        var albums = own.map {
            ArtistAlbum(title: $0.title, year: $0.year, cover: $0.cover, kind: "album", inLibrary: owned.contains($0.title))
        }
        albums += (moreReleases[artist] ?? []).map {
            ArtistAlbum(title: $0.0, year: $0.1, cover: DemoCovers.address(artist: artist, album: $0.0), kind: $0.2, inLibrary: false)
        }
        albums.sort { ($0.year ?? 0) > ($1.year ?? 0) }
        return ArtistInfo(
            name: artist, picture: DemoCovers.address(artist: artist, album: "artist"),
            listeners: artist == "Radiohead" ? 6_120_000 : 1_204_331, albums: albums,
            inLibrary: own.filter { owned.contains($0.title) }.map {
                LibraryAlbum(title: $0.title, year: $0.year, trackCount: $0.tracks.count)
            })
    }

    // MARK: Library

    /// A library album's songs, as each screen shows them. Off those screens, the whole of what the demo library has.
    private static func albumSongs(artist: String?, album: String) -> Response {
        switch DemoMode.screen {
        case .albumGaps, .albumGapsListener, .albumLong, .albumGapsLargest: return .ok(gapsSongs(.missing))
        case .albumGetting: return .ok(gapsSongs(.getting))
        case .albumAdded: return .ok(gapsSongs(.added))
        case .albumStuck: return .ok(gapsSongs(.notFound))
        case .albumLooking: return .ok(gapsSongs(.unknown))
        case .albumOlder: return .failure(404, "not-in-demo", "")
        case .albumFailed: return .failure(502, "bad-gateway", "")
        default:
            let holding = libraryHolding(artist: artist, album: album)
            let match = DemoCatalogue.best(for: "\(artist ?? "") \(album)")
            let songs = holding.tracks.enumerated().map {
                AlbumSong(disc: 1, position: $0.offset + 1, title: $0.element.title, durationSecs: Double(match.seconds[$0.offset]),
                          deezerId: Int64(3_135_550 + $0.offset), state: .have)
            }
            return .ok(AlbumSongs(library: holding, tracklist: .known, songs: songs, canGet: true, getting: nil))
        }
    }

    /// The album whose gaps the screens show.
    static var gapsAlbum: DemoAlbum {
        [.albumLong, .albumGapsLargest].contains(DemoMode.screen) ? DemoCatalogue.dragon : DemoCatalogue.inRainbows
    }

    /// Songs 3, 6 and 10 are missing, on their way or just added; or, looking still, not known to be missing.
    private static func gapsSongs(_ stage: SongState) -> AlbumSongs {
        let album = gapsAlbum
        let gaps = [3, 6, 10]
        let listener = DemoMode.screen == .albumGapsListener
        let songs: [AlbumSong] = zip(album.tracks, album.seconds).enumerated().compactMap { index, song in
            let number = index + 1
            let (state, percent): (SongState, Int?) = switch (stage, gaps.firstIndex(of: number)) {
            case (_, nil): (.have, nil)
            case (.getting, 0?): (.here, nil)
            case (.getting, 1?): (.getting, 62)
            case (.getting, _): (.waiting, nil)
            case (.notFound, 0?): (.added, nil)
            case (.notFound, 1?): (.inReview, nil)
            case (let stage, _): (stage, nil)
            }
            guard state != .unknown else { return nil }
            let long = DemoMode.screen == .albumLong && number % 3 == 0
            return AlbumSong(disc: 1, position: number, title: long ? "\(song.0) (as Sung on the Last Night of the Barn Sessions)" : song.0,
                             artist: long && number == 6 ? "Big Thief, Mat Davidson and Friends" : nil, durationSecs: Double(song.1),
                             deezerId: Int64(3_135_550 + index), state: state, percent: percent)
        }
        let library = LibraryHolding(
            state: "in-library", album: album.title, artist: album.artist, year: album.year, tracks: [], qualityLabel: "FLAC 16/44.1",
            quality: Quality(codec: .flac, bitDepth: 16, sampleRate: 44_100, vbr: false),
            navidromeLink: "https://music.example.com/app/#/album/gaps/show")
        return AlbumSongs(library: library, tracklist: stage == .unknown ? .looking : .known, songs: songs, canGet: !listener,
                          getting: stage == .getting ? SongsOnTheWay(done: 1, of: 3) : nil)
    }

    static func libraryHolding(artist: String?, album: String) -> LibraryHolding {
        let match = DemoCatalogue.best(for: "\(artist ?? "") \(album)")
        let name = Format.albumName(album).lowercased()
        guard name.contains(match.title.lowercased()) else {
            return LibraryHolding(state: "not-in-library", tracks: [])
        }
        switch match.title {
        case "Kid A", "Untrue":
            return LibraryHolding(
                state: "in-library", album: match.title, artist: match.artist, year: match.year,
                tracks: match.tracks.enumerated().map { LibraryTrack(title: $0.element, track: $0.offset + 1, disc: 1) },
                qualityLabel: "FLAC 16/44.1", quality: Quality(codec: .flac, bitDepth: 16, sampleRate: 44_100, vbr: false))
        case "Rounds":
            // Part of it: the first six tracks.
            return LibraryHolding(
                state: "in-library", album: match.title, artist: match.artist, year: match.year,
                tracks: match.tracks.prefix(6).enumerated().map { LibraryTrack(title: $0.element, track: $0.offset + 1, disc: 1) },
                qualityLabel: "MP3 320", quality: Quality(codec: .mp3, bitrateKbps: 320, vbr: false))
        default:
            return LibraryHolding(state: "not-in-library", tracks: [])
        }
    }

    // MARK: Follows

    static let follows: [Follow] = [
        Follow(artist: "Bon Iver", deezerId: 1_190, picture: nil),
        Follow(artist: "Big Thief", deezerId: 5_036_215, picture: nil),
        Follow(artist: "Four Tet", deezerId: 3_041, picture: nil),
        Follow(artist: "Caroline Polachek", deezerId: 1_521_402, picture: nil),
    ]

    static let albumFollows: [AlbumFollow] = [
        AlbumFollow(id: 302_127, artist: "Burial", title: "Untrue", cover: DemoCatalogue.untrue.cover),
    ]

    // MARK: Radar

    private static func day(_ offset: Int) -> String {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.string(from: Date().addingTimeInterval(Double(offset) * 86_400))
    }

    static var searchRadar: [RadarRelease] {
        func release(_ id: Int64, _ artist: String, _ title: String, _ kind: String, _ offset: Int,
                     owned: Bool = false, wished: Bool = false, downloading: Bool = false) -> RadarRelease {
            RadarRelease(id: id, artist: artist, title: title, kind: kind, releaseDate: day(offset), upcoming: offset > 0,
                         cover: DemoCovers.address(artist: artist, album: title), inLibrary: owned, wished: wished,
                         downloading: downloading)
        }
        return [
            release(903, "Four Tet", "Three Drums", "single", 4),
            release(907, "Caroline Polachek", "Starburned and Unkissed", "single", 11, wished: true),
            release(902, "Big Thief", "Double Infinity", "album", -2, wished: true),
            release(904, "Floating Points", "Cascade", "album", -5, downloading: true),
            release(905, "Mitski", "Nothing's About to Happen to Me", "album", -13),
            release(906, "Japanese Breakfast", "For Melancholy Brunettes", "album", -24, owned: true),
            release(901, "Bon Iver", "SABLE, fABLE", "album", -48, owned: true),
            release(908, "Burial", "Dreamfear / Boy Sent from Above", "ep", -70),
        ]
    }

    // MARK: Stats

    static var searchStats: LibraryStats {
        var stats = DemoFixtures.stats
        stats.topArtists = [("Radiohead", 14), ("Four Tet", 11), ("Burial", 8), ("Boards of Canada", 7),
                            ("Big Thief", 6), ("Japanese Breakfast", 5)]
            .map { StatShare(label: $0.0, count: $0.1, bytes: 0) }
        stats.decades = [("1970s", 38), ("1980s", 92), ("1990s", 240), ("2000s", 412), ("2010s", 431), ("2020s", 201)]
            .map { StatShare(label: $0.0, count: $0.1, bytes: 0) }
        stats.genres = [("Electronic", 402), ("Indie", 388), ("Ambient", 151), ("Hip-hop", 120), ("Jazz", 64)]
            .map { StatShare(label: $0.0, count: $0.1, bytes: 0) }
        let calendar = Calendar(identifier: .gregorian)
        let counts = [3, 5, 2, 8, 6, 11, 4, 9, 14, 7, 12, 10]
        stats.imports = counts.enumerated().map { i, count in
            let date = calendar.date(byAdding: .month, value: i - 11, to: Date()) ?? Date()
            let parts = calendar.dateComponents([.year, .month], from: date)
            return StatShare(label: String(format: "%04d-%02d", parts.year ?? 2026, parts.month ?? 1), count: count, bytes: 0)
        }
        stats.importers = [StatShare(label: "aidan", count: 61, bytes: 41_000_000_000),
                           StatShare(label: "maya", count: 24, bytes: 15_000_000_000),
                           StatShare(label: "sam", count: 6, bytes: 3_200_000_000)]
        stats.topPeers = [StatShare(label: "vinylghost", count: 412, bytes: 19_000_000_000),
                          StatShare(label: "nightowl_88", count: 188, bytes: 6_100_000_000),
                          StatShare(label: "mariana", count: 97, bytes: 3_000_000_000)]
        return stats
    }

    // MARK: Playlists

    static var searchPlaylist: PlaylistAlbums {
        let albums: [(DemoAlbum, [Int], Bool, Int?)] = [
            (DemoCatalogue.untrue, [1, 3], false, nil),
            (DemoCatalogue.rounds, [0, 2], false, 6),
            (DemoCatalogue.musicHasTheRight, [3, 9, 6], false, nil),
            (DemoCatalogue.kidA, [0], true, nil),
            (DemoCatalogue.jubilee, [1], false, nil),
            (DemoCatalogue.desire, [3, 2], false, nil),
            (DemoCatalogue.inRainbows, [3], true, nil),
            (DemoCatalogue.beTheCowboy, [9], false, nil),
        ]
        return PlaylistAlbums(
            provider: "spotify", title: "Late night drive",
            albums: albums.map { album, songs, owned, ownedTracks in
                PlaylistAlbum(artist: album.artist, album: album.title, year: album.year, cover: album.cover,
                              trackCount: album.tracks.count, songs: songs.map { album.tracks[$0] }, inLibrary: owned,
                              ownedTracks: ownedTracks)
            },
            unmatched: [ResolvedTrack(title: "Midnight City (Demo)", artist: "M83"),
                        ResolvedTrack(title: "Untitled 04", artist: "Unknown artist")],
            songs: 15)
    }

    static let demoPlaylistLink = "https://open.spotify.com/playlist/37i9dQZF1DX0late"
    /// The search the running-search screenshot waits on: nobody answers for ten seconds.
    static let demoSlowQuery = "boards of canada geogaddi"
    /// The search the nothing-found screenshot runs (`-demo-screen search-nothing`).
    static let demoNothingQuery = "the moonlit basement tapes"
    /// A catalogue album nobody on Soulseek shares: Fetch with leads (`-demo-screen search-fetch-with`).
    static let demoFetchQuery = "big thief dragon new mountain i believe in you"
    /// An album the demo library has whole, in CD quality.
    static let demoOwnedQuery = "radiohead kid a"

    /// The typo the fixed-typo screenshot searches for (`-demo-screen search-fixed`), and its fix.
    static let demoTypoQuery = "radiohed ok computr"
    static let demoTypoFix = "radiohead ok computer"

    /// Streams for the screenshot cases; nil for an ordinary search.
    static func searchStream(for q: String, exact: Bool = false) -> [(delay: Duration, data: String)]? {
        func json(_ value: some Encodable) -> String {
            (try? APIClient.encoder.encode(value)).flatMap { String(data: $0, encoding: .utf8) } ?? "null"
        }
        if q.contains("/playlist/") {
            let playlist = searchPlaylist
            let link = ResolvedLink(
                provider: "spotify", kind: "playlist", title: playlist.title, artist: "aidan", album: nil, year: nil,
                tracks: playlist.albums.flatMap { album in album.songs.map { ResolvedTrack(title: $0, artist: album.artist, album: album.album) } },
                query: playlist.title)
            return [
                (.milliseconds(200), #"{"type":"resolved","link":\#(json(link))}"#),
                (.milliseconds(100), #"{"type":"finished","peers":0,"candidates":0}"#),
            ]
        }
        if q.lowercased() == demoTypoQuery {
            // As typed, nobody has it; the server then searches for the fix, unless asked not to.
            let typed: [(delay: Duration, data: String)] = [
                (.milliseconds(150), #"{"type":"started","query":\#(json(q)),"timeout_secs":20}"#),
            ]
            if exact { return typed + [(.milliseconds(600), #"{"type":"finished","peers":0,"candidates":0}"#)] }
            return typed + [(.milliseconds(300), #"{"type":"started","query":\#(json(demoTypoFix)),"timeout_secs":20,"corrected_from":\#(json(q))}"#)]
                + Array(searchEvents(for: demoTypoFix).dropFirst())
        }
        if q.lowercased() == demoFetchQuery {
            return [
                (.milliseconds(150), #"{"type":"started","query":\#(json(q)),"timeout_secs":20}"#),
                (.milliseconds(400), #"{"type":"finished","peers":31,"candidates":0}"#),
            ]
        }
        if q.lowercased() == demoSlowQuery {
            let album = DemoCatalogue.musicHasTheRight
            let found = (0..<4).map { candidate(album, sharer: $0) }
            return [
                (.milliseconds(150), #"{"type":"started","query":\#(json(q)),"timeout_secs":20}"#),
                (.seconds(30), #"{"type":"candidates","items":\#(json(found))}"#),
                (.seconds(8), #"{"type":"finished","peers":28,"candidates":4}"#),
            ]
        }
        return nil
    }
}
