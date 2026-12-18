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
            exploreRoute("POST", "/explore/picks/:id/dismiss") { _ in .empty },
            exploreRoute("POST", "/explore/picks/:id/undismiss") { _ in .empty },
            exploreRoute("GET", "/explore/picks/:id") { request in
                guard let found = explorePick(request.segments[2]) else { return .failure(404, "no-such-pick") }
                return .ok(PickDetail(pick: found, songs: songs(for: found)))
            },
            exploreRoute("POST", "/explore/picks/:id/get") { request in
                guard let found = explorePick(request.segments[2]) else { return .failure(404, "no-such-pick") }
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

    static func explorePick(_ id: String) -> Pick? {
        if explore.hero?.id == id { return explore.hero }
        if let release = newReleases.first(where: { $0.id == id }) { return release }
        return explore.rows.flatMap(\.picks).first { $0.id == id }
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
