import Foundation
import Testing

@testable import Delune

/// Round 4's widgets: new releases from followed artists, out this week, the upgrades count and
/// Refresh in place, and what the App Group snapshot may hold.
@Suite struct WidgetSnapshotTests {
    private static let calendar = Calendar.current

    private func day(_ offset: Int, from now: Date) -> String {
        let date = Self.calendar.date(byAdding: .day, value: offset, to: now)!
        let parts = Self.calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year!, parts.month!, parts.day!)
    }

    private func release(_ id: Int64, _ title: String, _ date: String, upcoming: Bool = false,
                         inLibrary: Bool = false) -> RadarRelease {
        RadarRelease(id: id, artist: "Burial", title: title, kind: "album", releaseDate: date, upcoming: upcoming,
                     cover: "/api/v1/artwork/deezer/\(id)", inLibrary: inLibrary, wished: false, downloading: false)
    }

    // MARK: Choosing releases

    @Test func newFromLeadsWithTheNewestOutThatTheLibraryLacks() {
        let now = Date()
        let radar = [
            release(1, "Coming", day(5, from: now), upcoming: true),
            release(2, "Have it", day(0, from: now), inLibrary: true),
            release(3, "Last week", day(-6, from: now)),
            release(4, "Yesterday", day(-1, from: now)),
        ]
        #expect(WidgetPublisher.followedNew(radar, now: now)?.id == 4)
        // Nothing out: the soonest coming.
        let ahead = [release(5, "Later", day(9, from: now), upcoming: true), release(6, "Sooner", day(2, from: now), upcoming: true)]
        #expect(WidgetPublisher.followedNew(ahead, now: now)?.id == 6)
        #expect(WidgetPublisher.followedNew([], now: now) == nil)
        #expect(WidgetPublisher.followedNew([release(7, "Bad date", "soon")], now: now) == nil)
    }

    @Test func outThisWeekIsTheLastSevenDaysNewestFirstAtMostFour() {
        let now = Date()
        let radar = [
            release(1, "Six days", day(-6, from: now)),
            release(2, "Today", day(0, from: now)),
            release(3, "Eight days", day(-8, from: now)),
            release(4, "Coming", day(2, from: now), upcoming: true),
            release(5, "Have it", day(-1, from: now), inLibrary: true),
            release(6, "Two days", day(-2, from: now)),
            release(7, "Three days", day(-3, from: now)),
            release(8, "Four days", day(-4, from: now)),
        ]
        #expect(WidgetPublisher.outThisWeek(radar, now: now).map(\.id) == [2, 6, 7, 8])
        #expect(WidgetPublisher.releaseDay("2026-12-24") == Self.calendar.date(from: DateComponents(year: 2026, month: 12, day: 24)))
        #expect(WidgetPublisher.releaseDay("2026-12-24T00:00:00Z") != nil)
        #expect(WidgetPublisher.releaseDay("") == nil)
    }

    @Test func aReleaseLinksToItsAlbumPage() {
        let album = WidgetAlbum(release: release(302_127, "Untrue", "2007-11-05"))
        #expect(album.link == DeluneLink.album(artist: "Burial", title: "Untrue"))
        #expect(album.year == 2007)
        #expect(album.released == WidgetPublisher.releaseDay("2007-11-05"))
        #expect(Destination.from(link: album.link?.absoluteString) == .album(AlbumHit(title: "Untrue", artist: "Burial")))
    }

    @Test func thisWeekDropsOutWithoutTheApp() {
        let now = Date()
        var snapshot = WidgetSnapshot.preview
        snapshot.outThisWeek = [
            WidgetAlbum(id: "a", title: "Fresh", released: now.addingTimeInterval(-2 * 86_400)),
            WidgetAlbum(id: "b", title: "Old", released: now.addingTimeInterval(-8 * 86_400)),
            WidgetAlbum(id: "c", title: "No date"),
        ]
        #expect(snapshot.outThisWeek(asOf: now).map(\.id) == ["a", "c"])
    }

    @Test func dayLabelsAreAWordOrTwo() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.locale = Locale(identifier: "en_US")
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let now = calendar.date(from: DateComponents(year: 2026, month: 12, day: 24, hour: 15))!
        let at = { (offset: Int) in calendar.date(byAdding: .day, value: offset, to: calendar.startOfDay(for: now))! }
        #expect(WidgetDay.label(at(0), now: now, calendar: calendar) == "Today")
        #expect(WidgetDay.label(at(-1), now: now, calendar: calendar) == "Yesterday")
        #expect(WidgetDay.label(at(1), now: now, calendar: calendar) == "Tomorrow")
        let weekday = WidgetDay.label(at(-3), now: now, calendar: calendar)
        #expect(!weekday.isEmpty && weekday.allSatisfy(\.isLetter))
        #expect(WidgetDay.label(at(-20), now: now, calendar: calendar).contains("4"))
    }

    // MARK: The snapshot

    @Test func imageKeysCoverEveryWidget() {
        var snapshot = WidgetSnapshot.preview
        snapshot.followedNew?.image = "cover-1"
        snapshot.followedNew?.artistImage = "cover-2"
        snapshot.outThisWeek[0].image = "cover-3"
        #expect(snapshot.imageKeys.isSuperset(of: ["cover-1", "cover-2", "cover-3"]))
    }

    /// A snapshot from before round 4 still decodes, so the widgets don't blank out on update.
    @Test func olderSnapshotsStillDecode() throws {
        let data = try SnapshotStore.encoder.encode(WidgetSnapshot.preview)
        var object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        for key in ["followedNew", "outThisWeek", "upgrades"] { object[key] = nil }
        let old = try JSONSerialization.data(withJSONObject: object)
        let decoded = try SnapshotStore.decoder.decode(WidgetSnapshot.self, from: old)
        #expect(decoded.version == WidgetSnapshot.currentVersion)
        #expect(decoded.followedNew == nil && decoded.outThisWeek.isEmpty && decoded.upgrades == nil)
        #expect(decoded.recent == WidgetSnapshot.preview.recent)
    }

    #if canImport(WidgetKit)
    /// The App Group is readable by the widget extension, so the snapshot holds what the widgets
    /// draw and nothing else: no token, password, server address or cover URL.
    @MainActor @Test func theSnapshotHoldsNoSecrets() throws {
        var snapshot = WidgetGallery.demoEntry.snapshot
        snapshot.pick?.link = DeluneLink.pick("deezer:302127")
        let data = try SnapshotStore.encoder.encode(snapshot)
        let object = try JSONSerialization.jsonObject(with: data)
        var keys = Set<String>()
        var strings: [String] = []
        func walk(_ value: Any) {
            if let dictionary = value as? [String: Any] {
                for (key, inner) in dictionary {
                    keys.insert(key)
                    walk(inner)
                }
            } else if let array = value as? [Any] {
                array.forEach(walk)
            } else if let string = value as? String {
                strings.append(string)
            }
        }
        walk(object)
        let allowed: Set<String> = [
            "version", "updatedAt", "signedIn", "accent", "light", "dark", "downloads", "readyToCheck", "pick", "recent",
            "followedNew", "outThisWeek", "upgrades", "id", "title", "artist", "year", "image", "link", "released",
            "artistImage", "status", "progress", "filesDone", "filesTotal",
        ]
        #expect(keys.isSubset(of: allowed), "\(keys.subtracting(allowed))")
        for string in strings {
            #expect(!string.lowercased().contains("token"), "\(string)")
            #expect(!string.lowercased().contains("bearer"), "\(string)")
            // Links are the app's own; covers travel as files, never addresses.
            if string.contains("://") { #expect(string.hasPrefix("delune://"), "\(string)") }
        }
    }
    #endif

    @Test func everyNewWidgetIsReloaded() {
        for kind in [WidgetKind.followed, WidgetKind.week, WidgetKind.upgrades] {
            #expect(WidgetKind.fed.contains(kind))
        }
    }

    // MARK: Refresh

    @MainActor @Test func refreshRunsInTheApp() async {
        WidgetRefresh.reset()
        defer { WidgetRefresh.reset() }
        #expect(!WidgetRefresh.isAttached)
        let ran = Counter()
        WidgetRefresh.attach { ran.count += 1 }
        await WidgetRefresh.run()
        #expect(ran.count == 1)
    }
}

@MainActor private final class Counter {
    var count = 0
}
