import Foundation
import Testing

@testable import Delune

/// The demo server, writing down every request with its query.
private final class Recording: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://recording.invalid")!
    let token: String? = "recording"

    private let lock = NSLock()
    private var log: [(method: String, path: String, query: [URLQueryItem])] = []

    var requests: [(method: String, path: String, query: [URLQueryItem])] { lock.withLock { log } }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        lock.withLock { log.append((method, path, query)) }
        return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

private func pick(_ id: String, _ artist: String, _ album: String, year: Int? = nil) -> Pick {
    Pick(id: id, artist: artist, album: album, year: year, cover: nil, deezerAlbum: nil, because: [], tracks: nil,
         durationSecs: nil, state: nil)
}

private func release(_ id: Int64, _ artist: String, _ title: String, upcoming: Bool = false, owned: Bool = false) -> RadarRelease {
    RadarRelease(id: id, artist: artist, title: title, kind: "album", releaseDate: "2026-12-01", upcoming: upcoming,
                 cover: nil, inLibrary: owned, wished: false, downloading: false)
}

@MainActor
@Suite(.serialized) struct ExploreFlowTests {
    // MARK: A shelf page's album after a server restart

    /// Get on an album from a deep shelf page names it, so a server that forgot the id still
    /// answers instead of 404.
    @Test func aForgottenShelfAlbumStillGets() async throws {
        let server = Recording()
        let model = ExploreModel()
        model.server = ServerRoute(client: server)
        let forgotten = pick("deezer:424242", "Burial", "Antidawn", year: 2022)
        #expect(DemoFixtures.explorePick(forgotten.id) == nil, "not one the server remembers")
        Starts.shared.clear(ExploreModel.startID(forgotten.id))

        _ = await model.begin(forgotten)?.value
        let get = try #require(server.requests.first { $0.method == "POST" && $0.path.hasSuffix("/get") })
        let named = Dictionary(get.query.map { ($0.name, $0.value ?? "") }, uniquingKeysWith: { a, _ in a })
        #expect(named["artist"] == "Burial" && named["album"] == "Antidawn" && named["year"] == "2022")
        #expect(model.problem(for: forgotten) == nil, "no 404")
        #expect(model.state(of: forgotten) == .getting)
        Starts.shared.clear(ExploreModel.startID(forgotten.id))
    }

    @Test func aPickHintNamesTheAlbum() {
        let items = pick("deezer:1", "Talk Talk", "Spirit of Eden", year: 1988).hint
        #expect(items.map(\.name) == ["artist", "album", "year"])
        #expect(pick("deezer:1", "Talk Talk", "Spirit of Eden").hint.map(\.name) == ["artist", "album"])
        let hit = pick("deezer:1", "Talk Talk", "Spirit of Eden", year: 1988).albumHit
        #expect(hit.title == "Spirit of Eden" && hit.artist == "Talk Talk" && hit.year == 1988)
    }

    // MARK: Row keys

    /// A row's page is found by its seed or kind, so a refresh that reorders the feed keeps it.
    @Test func rowKeysFollowTheSeedNotThePlace() throws {
        let rows = DemoFixtures.explore.rows
        let keys = rows.map(\.routeKey)
        #expect(Set(keys).count == keys.count, "every row its own key")
        let untrue = try #require(rows.first { $0.seed?.album == "Untrue" })
        #expect(untrue.routeKey == "because:\(untrue.seed!.key)")
        #expect(rows.first { $0.kind == .moreFrom }?.routeKey == "more-from")
        #expect(rows.reversed().map(\.routeKey) == keys.reversed(), "the same keys in any order")
    }

    // MARK: New releases

    /// One row: Explore's out-now picks, then the radar's own, out now before upcoming, never one
    /// twice however it's written, never one the library has.
    @Test func newReleasesAreOneRowWithoutRepeats() {
        let picks = [pick("release:1", "Burial", "Dreamfear"), pick("release:2", "Mitski", "The Land")]
        let radar = [
            release(10, "Four Tet", "Three Drums", upcoming: true),
            release(11, "BURIAL", "dreamfear"),
            release(12, "Mitskí", "The  Land"),
            release(13, "Big Thief", "Double Infinity"),
            release(14, "Bon Iver", "SABLE, fABLE", owned: true),
        ]
        let row = ExploreModel.newReleases(picks: picks, radar: radar)
        #expect(row.map(\.id) == ["pick-release:1", "pick-release:2", "radar-13", "radar-10"])
        #expect(ExploreModel.newReleases(picks: picks, radar: radar, limit: 3).count == 3)
        #expect(ExploreModel.newReleases(picks: [], radar: []).isEmpty)
    }

    // MARK: Search home's Soulseek row

    #if canImport(SwiftUI)
    @Test func notSetUpGoesToConnectionsForAdmins() {
        #expect(SearchHome.soulseekFix(.notConfigured, canSettings: true) == .settingsSection(.connections))
        #expect(SearchHome.soulseekFix(.notConfigured, canSettings: false) == .soulseek(.home))
        #expect(SearchHome.soulseekFix(.stopped, canSettings: true) == .soulseek(.home))
    }
    #endif
}
