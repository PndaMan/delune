import Foundation

// The demo server's watching: albums out now from artists you play, concerts in a made-up city
// (never a real one), and the library's upgrades.
extension DemoFixtures {
    private static func watchRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static var watchRoutes: [Route] {
        [
            watchRoute("GET", "/concerts") { request in
                let artist = request.value("artist")
                return .ok(Concerts(available: true, city: concertCity,
                                    concerts: demoConcerts.filter { artist == nil || $0.artist == artist }))
            },
            watchRoute("PUT", "/concerts/city") { request in
                let city = (request.body.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] })?["city"] as? String
                return .ok(Concerts(available: true, city: city, concerts: city == nil ? [] : demoConcerts))
            },
            watchRoute("GET", "/library/upgrades") { _ in .ok(Upgrades(albums: demoUpgrades, checkedAt: now - 60 * 60 * 5)) },
            watchRoute("POST", "/library/upgrades/all") { _ in
                .ok(HuntBatch(started: demoUpgrades.count, already: 0, inLibrary: 0))
            },
            watchRoute("POST", "/library/upgrades/:id") { request in
                guard let album = demoUpgrades.first(where: { $0.id == request.segments[2] }) else {
                    return .failure(404, "no-such-album")
                }
                return Response(status: 201, data: (try? APIClient.encoder.encode(upgradeHunt(album))) ?? Data())
            },
        ]
    }

    /// Made up, like every place in the demo.
    static let concertCity = "Moonport"

    private static func day(_ offset: Int) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(now)).addingTimeInterval(TimeInterval(offset) * 86_400)
        return date.formatted(.iso8601.year().month().day())
    }

    static let demoConcerts: [Concert] = [
        Concert(id: "demo-gig-1", artist: "Burial", date: day(12), time: "21:00", venue: "Warehouse 7", city: concertCity,
                tickets: "https://www.ticketmaster.com/"),
        Concert(id: "demo-gig-2", artist: "Mitski", date: day(26), time: "19:30", venue: "Grand Hall", city: concertCity,
                tickets: "https://www.ticketmaster.com/"),
        Concert(id: "demo-gig-3", artist: "Four Tet", date: day(41), time: "22:00", venue: "City Arena", city: concertCity,
                tickets: "https://www.ticketmaster.com/"),
    ]

    private static func release(_ id: Int64, _ artist: String, _ album: String, _ year: Int, tracks: Int, minutes: Int) -> Pick {
        Pick(id: "release:\(id)", artist: artist, album: album, year: year,
             cover: DemoCovers.address(artist: artist, album: album), deezerAlbum: id, because: [],
             tracks: tracks, durationSecs: minutes * 60, state: nil)
    }

    static let newReleases: [Pick] = [
        release(611_384_582, "Burial", "Dreamfear", 2024, tracks: 2, minutes: 26),
        release(477_294_855, "Mitski", "The Land Is Inhospitable and So Are We", 2023, tracks: 11, minutes: 33),
        release(623_917_901, "Four Tet", "Three", 2024, tracks: 8, minutes: 47),
    ]

    /// Explore as it is with someone following a few artists and a concert city set.
    static let watchedExplore: Explore = {
        var watched = explore
        watched.newReleases = newReleases
        watched.concerts = demoConcerts
        watched.concertCity = concertCity
        watched.shelves = demoShelves
        return watched
    }()

    private static func upgrade(_ album: DemoAlbum, _ quality: String, lossy: Bool, target: MinQuality = .lossless,
                                better: String? = nil) -> UpgradeAlbum {
        UpgradeAlbum(id: "nd-\(album.title.lowercased().filter(\.isLetter))", artist: album.artist, title: album.title,
                     year: album.year, cover: album.cover, quality: quality, lossy: lossy, target: target, better: better)
    }

    /// A copy found ahead sorts first, as the server lists it.
    static let demoUpgrades: [UpgradeAlbum] = [
        upgrade(DemoCatalogue.punisher, "MP3 320", lossy: true, better: "FLAC 24/96"),
        upgrade(DemoCatalogue.jubilee, "MP3 V0", lossy: true),
        upgrade(DemoCatalogue.desire, "AAC 256", lossy: true),
        upgrade(DemoCatalogue.sable, "FLAC 16/44.1", lossy: false, target: .hiRes),
        upgrade(DemoCatalogue.dragon, "FLAC 16/44.1", lossy: false, target: .hiRes),
    ]

    private static func upgradeHunt(_ album: UpgradeAlbum) -> Hunt {
        Hunt(id: "hunt-\(album.id)", artist: album.artist, album: album.title, year: album.year, cover: album.cover,
             tracks: [], requestedBy: "aidan", createdAt: now, status: .searching, minQuality: album.target,
             attempts: [], options: [], downloadId: nil, lastSearched: now)
    }
}
