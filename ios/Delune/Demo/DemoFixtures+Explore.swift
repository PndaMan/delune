import Foundation

// The demo server's Explore: picks built from the demo library's most played albums, or from the
// library itself for someone whose plays can't be seen.
extension DemoFixtures {
    private static func exploreRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static var exploreRoutes: [Route] {
        [
            exploreRoute("GET", "/explore") { _ in
                switch DemoMode.screen {
                case .exploreNeedsPlays:
                    return .ok(Explore(status: .needsPlays, generatedAt: 0, hero: nil, rows: [], seeds: []))
                case .exploreNeedsSignIn:
                    var picks = libraryExplore
                    picks.status = .needsSignIn
                    return .ok(picks)
                case .exploreLibrary, .profileExplore: return .ok(libraryExplore)
                case .exploreEmpty:
                    return .ok(Explore(status: .notEnough, generatedAt: now - 60, hero: nil, rows: [], seeds: [],
                                       fromLibrary: true))
                case .exploreOutdated: return .failure(404, "http")
                default: return .ok(watchedExplore)
                }
            },
            exploreRoute("POST", "/explore/refresh") { _ in
                switch DemoMode.screen {
                case .exploreNeedsPlays: return .failure(409, "needs-plays", "delune can't see what you play yet.")
                case .exploreNeedsSignIn: return .failure(409, "needs-sign-in", "Sign in again so delune can see what you play.")
                default: return Response(status: 202, data: Data())
                }
            },
            exploreRoute("GET", "/explore/shelf/:id") { request in
                guard let page = shelfPage(request.segments[2], cursor: request.value("cursor")) else {
                    return .failure(404, "no-such-shelf")
                }
                return .ok(page)
            },
            exploreRoute("POST", "/explore/picks/:id/dismiss") { _ in .empty },
            exploreRoute("POST", "/explore/picks/:id/undismiss") { _ in .empty },
            exploreRoute("GET", "/explore/picks/:id") { request in
                guard let found = explorePick(request.segments[2]) else { return .failure(404, "no-such-pick") }
                return .ok(PickDetail(pick: found, songs: songs(for: found)))
            },
            exploreRoute("POST", "/explore/picks/:id/get") { request in
                // As the server: a Deezer pick it no longer remembers still answers by name.
                guard let found = explorePick(request.segments[2]) ?? hintedPick(request) else {
                    return .failure(404, "no-such-pick")
                }
                let hunt = Hunt(
                    id: "hunt-\(found.id)", artist: found.artist, album: found.album, year: found.year, cover: found.cover,
                    tracks: [], requestedBy: "aidan", createdAt: now, status: .searching, minQuality: .lossless,
                    attempts: [], options: [], downloadId: nil, lastSearched: now)
                return Response(status: 201, data: (try? APIClient.encoder.encode(PickGot(hunt: hunt, request: nil))) ?? Data())
            },
            exploreRoute("PUT", "/explore/seeds/:key") { request in
                let leftOut = (request.body.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] })?["left_out"] as? Bool
                guard var seed = exploreSeeds.first(where: { $0.key == request.segments[2] }) else {
                    return .failure(404, "no-such-seed")
                }
                seed.leftOut = leftOut ?? false
                return .ok(seed)
            },
        ]
    }

    // MARK: Seeds

    private static func seed(_ album: DemoAlbum, plays: Int) -> Seed {
        Seed(key: "nd-\(album.title.lowercased().filter(\.isLetter))", artist: album.artist, album: album.title,
             plays: plays, cover: album.cover, leftOut: false)
    }

    static let exploreSeeds: [Seed] = [
        seed(DemoCatalogue.okComputer, plays: 212),
        seed(DemoCatalogue.untrue, plays: 168),
        seed(DemoCatalogue.beTheCowboy, plays: 131),
        seed(DemoCatalogue.kidA, plays: 97),
        seed(DemoCatalogue.rounds, plays: 88),
    ]

    // MARK: Picks

    private static func pick(
        _ id: Int64, _ artist: String, _ album: String, _ year: Int, because: [String], tracks: Int, minutes: Int,
        state: PickState? = nil
    ) -> Pick {
        Pick(id: "deezer:\(id)", artist: artist, album: album, year: year,
             cover: DemoCovers.address(artist: artist, album: album), deezerAlbum: id, because: because,
             tracks: tracks, durationSecs: minutes * 60, state: state)
    }

    static let explore = Explore(
        status: .ready, generatedAt: now - 60 * 60 * 3,
        hero: pick(302_127, "Talk Talk", "Spirit of Eden", 1988, because: ["OK Computer", "Kid A"], tracks: 6, minutes: 41),
        rows: [
            ExploreRow(kind: .because, seed: exploreSeeds[1], picks: [
                pick(6_157_423, "Andy Stott", "Luxury Problems", 2012, because: ["Untrue"], tracks: 8, minutes: 49),
                pick(7_642_118, "Actress", "Ghettoville", 2014, because: ["Untrue"], tracks: 15, minutes: 66),
                pick(9_967_810, "Jamie xx", "In Colour", 2015, because: ["Untrue", "Rounds"], tracks: 11, minutes: 43),
                pick(1_093_642, "Kode9 & The Spaceape", "Memories of the Future", 2006, because: ["Untrue"], tracks: 13, minutes: 58),
            ]),
            ExploreRow(kind: .because, seed: exploreSeeds[0], picks: [
                pick(299_812, "Grizzly Bear", "Veckatimest", 2009, because: ["OK Computer"], tracks: 12, minutes: 52),
                pick(301_552, "Portishead", "Third", 2008, because: ["OK Computer", "Kid A"], tracks: 11, minutes: 49,
                     state: .getting),
                pick(103_248, "Doves", "Lost Souls", 2000, because: ["OK Computer"], tracks: 13, minutes: 58),
                pick(117_336, "Elbow", "Asleep in the Back", 2001, because: ["OK Computer"], tracks: 11, minutes: 59),
            ]),
            ExploreRow(kind: .moreFrom, seed: nil, picks: [
                pick(1_419_502, "Radiohead", "Amnesiac", 2001, because: ["OK Computer", "Kid A"], tracks: 11, minutes: 44),
                pick(279_224_762, "Burial", "Antidawn", 2022, because: ["Untrue"], tracks: 5, minutes: 44),
                pick(424_181, "Four Tet", "There Is Love in You", 2010, because: ["Rounds"], tracks: 9, minutes: 46),
            ]),
        ],
        seeds: exploreSeeds)

    /// The same picks, built from the library: starred, best rated and newest albums, no plays.
    static let libraryExplore: Explore = {
        var library = explore
        library.fromLibrary = true
        library.reason = "key-check-failed"
        library.reasonDetail = "ping-failed: Navidrome rejected the request (44): invalid API key"
        library.reasonAt = now - 60 * 20
        library.seeds = exploreSeeds.map { var seed = $0; seed.plays = 0; return seed }
        library.rows = library.rows.map { row in
            var row = row
            row.seed = row.seed.flatMap { seed in library.seeds.first { $0.key == seed.key } }
            return row
        }
        return library
    }()

    /// A `deezer:` pick named by `artist` and `album`, as newer servers take it.
    static func hintedPick(_ request: DemoRequest) -> Pick? {
        let id = request.segments[2]
        guard let deezer = id.split(separator: ":").last.flatMap({ Int64($0) }), id.hasPrefix("deezer:"),
              let artist = request.value("artist"), let album = request.value("album"), !artist.isEmpty, !album.isEmpty
        else { return nil }
        return Pick(id: id, artist: artist, album: album, year: request.value("year").flatMap(Int.init), cover: nil,
                    deezerAlbum: deezer, because: [], tracks: nil, durationSecs: nil, state: nil)
    }

    static func explorePick(_ id: String) -> Pick? {
        if explore.hero?.id == id { return explore.hero }
        if let release = newReleases.first(where: { $0.id == id }) { return release }
        if let found = explore.rows.flatMap(\.picks).first(where: { $0.id == id }) { return found }
        let more = demoShelves.flatMap(\.items) + shelfMore.flatMap { $0 }
        return more.first { $0.id == id && !$0.inLibrary }?.pick
    }

    // MARK: Shelves

    private static func have(_ album: DemoAlbum, by: String? = nil) -> ShelfItem {
        let id = "nd-\(album.title.lowercased().filter(\.isLetter))"
        return ShelfItem(id: "library:\(id)", artist: album.artist, album: album.title, year: album.year,
                         cover: album.cover, deezerAlbum: nil, libraryAlbum: id,
                         navidromeLink: "https://music.example.com/app/#/album/\(id)/show", by: by, state: nil)
    }

    private static func want(_ id: Int64, _ artist: String, _ album: String, _ year: Int) -> ShelfItem {
        ShelfItem(id: "deezer:\(id)", artist: artist, album: album, year: year,
                  cover: DemoCovers.address(artist: artist, album: album), deezerAlbum: id, libraryAlbum: nil,
                  navidromeLink: nil, state: nil)
    }

    static let demoShelves: [ExploreShelf] = [
        ExploreShelf(id: "sounds-like:nd-untrue", kind: .soundsLike, title: "Sounds like Untrue", items: [
            have(DemoCatalogue.musicHasTheRight), have(DemoCatalogue.rounds), have(DemoCatalogue.kidA),
            have(DemoCatalogue.inRainbows), have(DemoCatalogue.sable),
        ]),
        ExploreShelf(id: "similar:399", kind: .similar, title: "Similar to Radiohead", items: [
            want(103_501, "Talk Talk", "Laughing Stock", 1991), want(302_118, "Portishead", "Dummy", 1994),
            want(301_996, "Massive Attack", "Mezzanine", 1998), want(115_902, "Sigur Rós", "Ágætis byrjun", 1999),
            want(1_441_620, "Thom Yorke", "The Eraser", 2006), want(6_284_337, "Atoms for Peace", "Amok", 2013),
        ]),
        ExploreShelf(id: "friends", kind: .friends, title: "Friends are playing", items: [
            have(DemoCatalogue.punisher, by: "Sam"), have(DemoCatalogue.desire, by: "Maya"),
            have(DemoCatalogue.jubilee, by: "Sam"), have(DemoCatalogue.beTheCowboy, by: "Jo"),
        ]),
        ExploreShelf(id: "genre:106", kind: .genre, title: "Electronic", items: [
            want(9_412_210, "Floating Points", "Crush", 2019), want(4_218_311, "Jon Hopkins", "Immunity", 2013),
            want(13_772_640, "Fred again..", "Actual Life 3", 2022), want(1_131_812, "Caribou", "Swim", 2010),
            want(7_726_100, "Bonobo", "The North Borders", 2013),
        ]),
        ExploreShelf(id: "rediscover", kind: .rediscover, title: "Rediscover", items: [
            have(DemoCatalogue.okComputer), have(DemoCatalogue.dragon), have(DemoCatalogue.untrue),
            have(DemoCatalogue.punisher),
        ]),
        ExploreShelf(id: "decade:1990", kind: .decade, title: "1990s", items: [
            have(DemoCatalogue.okComputer), have(DemoCatalogue.musicHasTheRight),
            want(112_877, "Aphex Twin", "Selected Ambient Works 85-92", 1992),
            want(1_219_003, "DJ Shadow", "Endtroducing.....", 1996),
        ]),
    ]

    /// Pages after the first, for any shelf.
    private static let shelfMore: [[ShelfItem]] = [
        [
            want(1_017_411, "Burial", "Kindred", 2012), want(1_160_552, "Kode9", "Nothing", 2015),
            want(117_884, "Zomby", "Dedication", 2011), want(9_007_301, "Four Tet", "New Energy", 2017),
            want(8_812_334, "Moderat", "III", 2016), want(5_542_221, "Nicolas Jaar", "Space Is Only Noise", 2011),
            want(301_112, "The Field", "From Here We Go Sublime", 2007), want(6_331_008, "Mount Kimbie", "Crooks & Lovers", 2010),
        ],
        [
            want(1_200_045, "James Blake", "James Blake", 2011), want(81_177_102, "Overmono", "Good Lies", 2023),
            want(219_066, "Massive Attack", "Blue Lines", 1991), want(113_340, "Tricky", "Maxinquaye", 1995),
            want(445_120, "Air", "Moon Safari", 1998), want(2_215_009, "Darkside", "Psychic", 2013),
        ],
    ]

    static func shelfPage(_ id: String, cursor: String?) -> ShelfPage? {
        guard let shelf = demoShelves.first(where: { $0.id == id }) else { return nil }
        let at = cursor.flatMap(Int.init) ?? 0
        var pages = shelfMore
        pages[0].insert(contentsOf: shelf.items, at: 0)
        guard pages.indices.contains(at) else { return nil }
        return ShelfPage(id: shelf.id, kind: shelf.kind, title: shelf.title, items: pages[at],
                         next: at + 1 < pages.count ? String(at + 1) : nil)
    }

    private static let knownSongs: [String: [(String, Int)]] = [
        "Spirit of Eden": [("The Rainbow", 546), ("Eden", 397), ("Desire", 428), ("Inheritance", 316),
                           ("I Believe in You", 385), ("Wealth", 403)],
    ]

    static func songs(for pick: Pick) -> [PickSong] {
        if let known = knownSongs[pick.album] {
            return known.map { PickSong(title: $0.0, durationSecs: $0.1) }
        }
        let count = pick.tracks ?? 8
        let each = (pick.durationSecs ?? count * 240) / max(count, 1)
        return (1...max(count, 1)).map { PickSong(title: "Track \($0)", durationSecs: each) }
    }
}
