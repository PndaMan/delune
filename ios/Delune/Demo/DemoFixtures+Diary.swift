import Foundation
import SwiftUI

// The demo's album diary: six albums over December and November, two with only a suggestion from
// their song ratings, and two songs whose file and Navidrome ratings disagree.
extension DemoFixtures {
    private static func diaryRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    private static func bodyValue(_ request: DemoRequest, _ key: String) -> Any? {
        (request.body.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] })?[key]
    }

    static var diaryRoutes: [Route] {
        [
            diaryRoute("GET", "/diary") { _ in
                .ok(Diary(entries: diaryEntries, canRate: true, fileSync: true, conflicts: ratingConflicts.count))
            },
            diaryRoute("POST", "/diary") { request in
                let id = bodyValue(request, "album_id") as? String ?? ""
                guard let album = diaryAlbum(id) else { return .failure(404, "not-in-library") }
                let entry = DiaryEntry(
                    id: "d-\(id)", albumId: id, album: album.album, artist: album.artist, year: album.year,
                    cover: album.cover, loggedAt: now, source: .added, rating: album.rating, suggested: album.suggested)
                return Response(status: 201, data: (try? APIClient.encoder.encode(entry)) ?? Data())
            },
            diaryRoute("PATCH", "/diary/:id") { request in
                guard var entry = diaryEntries.first(where: { $0.id == request.segments[1] }) else {
                    return .failure(404, "no-such-entry")
                }
                entry.note = bodyValue(request, "note") as? String
                return .ok(entry)
            },
            diaryRoute("DELETE", "/diary/:id") { _ in .empty },
            diaryRoute("GET", "/diary/album") { request in
                let title = request.value("album") ?? ""
                guard let entry = diaryEntries.first(where: { $0.album.caseInsensitiveCompare(title) == .orderedSame }),
                      let album = diaryAlbum(entry.albumId)
                else { return .failure(404, "not-in-library", "That album isn't in the library.") }
                return .ok(album)
            },
            diaryRoute("GET", "/diary/albums/:id") { request in
                guard let album = diaryAlbum(request.segments[2]) else { return .failure(404, "no-such-album") }
                return .ok(album)
            },
            diaryRoute("PUT", "/diary/albums/:id/rating") { request in
                guard var album = diaryAlbum(request.segments[2]) else { return .failure(404, "no-such-album") }
                album.rating = bodyValue(request, "rating") as? Int
                album.suggested = nil
                album.entry?.rating = album.rating
                album.entry?.suggested = nil
                return .ok(album)
            },
            diaryRoute("PUT", "/diary/songs/:id/rating") { _ in .empty },
            diaryRoute("GET", "/diary/conflicts") { _ in .ok(ratingConflicts) },
            diaryRoute("POST", "/diary/conflicts/:id/resolve") { _ in .empty },
        ]
    }

    // MARK: Albums

    /// A logged album, its songs with their ratings (0 for none), and how it got there.
    private struct DiaryFixture: Sendable {
        var id: String
        var artist: String
        var album: String
        var year: Int
        var month: Int
        var day: Int
        var source: DiarySource
        var rating: Int?
        var songs: [(String, Int, Int)]
    }

    /// Kid A: no album rating, songs averaging 4, so it offers four faded stars and Keep.
    static let diarySuggestedAlbumID = "nd-kida"

    private static let diaryFixtures: [DiaryFixture] = [
        DiaryFixture(id: "nd-untrue", artist: "Burial", album: "Untrue", year: 2007, month: 12, day: 17, source: .imported,
                     rating: 4, songs: zip(DemoCatalogue.untrue.tracks, DemoCatalogue.untrue.seconds).enumerated().map {
                         ($0.element.0, $0.element.1, [0, 5, 4, 4, 0, 5, 3, 4, 4, 0, 3, 0, 4][$0.offset])
                     }),
        DiaryFixture(id: "nd-spiritofeden", artist: "Talk Talk", album: "Spirit of Eden", year: 1988, month: 12, day: 14,
                     source: .played, rating: 5,
                     songs: [("The Rainbow", 546, 5), ("Eden", 397, 5), ("Desire", 428, 4), ("Inheritance", 316, 5),
                             ("I Believe in You", 385, 5), ("Wealth", 403, 5)]),
        DiaryFixture(id: "nd-blonde", artist: "Frank Ocean", album: "Blonde", year: 2016, month: 12, day: 9, source: .played,
                     rating: nil,
                     songs: [("Nikes", 314, 4), ("Ivy", 249, 5), ("Pink + White", 184, 5), ("Be Yourself", 86, 0),
                             ("Solo", 257, 4), ("Skyline To", 184, 3), ("Self Control", 249, 5), ("Good Guy", 66, 0),
                             ("Nights", 307, 5), ("Solo (Reprise)", 78, 3), ("Pretty Sweet", 158, 3),
                             ("Facebook Story", 68, 0), ("Close to You", 85, 4), ("White Ferrari", 248, 5),
                             ("Seigfried", 334, 4), ("Godspeed", 177, 4), ("Futura Free", 564, 3)]),
        DiaryFixture(id: "nd-veckatimest", artist: "Grizzly Bear", album: "Veckatimest", year: 2009, month: 12, day: 3,
                     source: .added, rating: 3,
                     songs: [("Southern Point", 366, 3), ("Two Weeks", 243, 5), ("All We Ask", 322, 3),
                             ("Fine for Now", 324, 0), ("Cheerleader", 255, 4), ("Dory", 291, 0),
                             ("Ready, Able", 259, 3), ("About Face", 285, 0), ("Hold Still", 165, 0),
                             ("While You Wait for the Others", 268, 4), ("I Live with You", 263, 0),
                             ("Foreground", 202, 3)]),
        DiaryFixture(id: "nd-third", artist: "Portishead", album: "Third", year: 2008, month: 11, day: 26,
                     source: .imported, rating: 5,
                     songs: [("Silence", 298, 5), ("Hunter", 237, 4), ("Nylon Smile", 199, 4), ("The Rip", 269, 5),
                             ("Plastic", 207, 4), ("We Carry On", 387, 5), ("Deep Water", 91, 0),
                             ("Machine Gun", 285, 5), ("Small", 405, 4), ("Magic Doors", 212, 4), ("Threads", 345, 5)]),
        DiaryFixture(id: diarySuggestedAlbumID, artist: "Radiohead", album: "Kid A", year: 2000, month: 11, day: 19,
                     source: .played, rating: nil,
                     songs: zip(DemoCatalogue.kidA.tracks, DemoCatalogue.kidA.seconds).enumerated().map {
                         ($0.element.0, $0.element.1, [5, 4, 0, 5, 0, 3, 4, 5, 4, 3][$0.offset])
                     }),
    ]

    /// Noon on a day this December or November, so the Diary has both months.
    private static func diaryDate(month: Int, day: Int) -> Int64 {
        let calendar = Calendar(identifier: .gregorian)
        let year = calendar.component(.year, from: Date())
        let date = calendar.date(from: DateComponents(year: year, month: month, day: day, hour: 12)) ?? Date()
        return Int64(date.timeIntervalSince1970)
    }

    /// The average of the rated songs, rounded, as the server works it out.
    private static func suggestion(_ songs: [(String, Int, Int)]) -> Int? {
        let rated = songs.map(\.2).filter { $0 > 0 }
        guard !rated.isEmpty else { return nil }
        return Int((Double(rated.reduce(0, +)) / Double(rated.count)).rounded())
    }

    private static func diaryEntry(_ fixture: DiaryFixture) -> DiaryEntry {
        DiaryEntry(
            id: "d-\(fixture.id)", albumId: fixture.id, album: fixture.album, artist: fixture.artist, year: fixture.year,
            cover: DemoCovers.address(artist: fixture.artist, album: fixture.album),
            loggedAt: diaryDate(month: fixture.month, day: fixture.day), source: fixture.source, rating: fixture.rating,
            suggested: fixture.rating == nil ? suggestion(fixture.songs) : nil,
            note: fixture.album == "Spirit of Eden" ? "Headphones, lights off." : nil)
    }

    static let diaryEntries: [DiaryEntry] = diaryFixtures.map { diaryEntry($0) }.sorted { $0.loggedAt > $1.loggedAt }

    static func diaryAlbum(_ id: String) -> DiaryAlbum? {
        guard let fixture = diaryFixtures.first(where: { $0.id == id }) else { return nil }
        let logged = diaryEntry(fixture)
        return DiaryAlbum(
            id: fixture.id, album: fixture.album, artist: fixture.artist, year: fixture.year, cover: logged.cover,
            rating: fixture.rating, suggested: logged.suggested,
            songs: fixture.songs.enumerated().map { index, song in
                DiarySong(id: "\(fixture.id)-\(index + 1)", title: song.0, track: index + 1, disc: 1,
                          durationSecs: song.1, rating: song.2 > 0 ? song.2 : nil)
            },
            entry: logged)
    }

    // MARK: Conflicts

    static let ratingConflicts: [RatingConflict] = [
        RatingConflict(id: "c1", songId: "nd-third-6", title: "We Carry On", artist: "Portishead", album: "Third",
                       cover: DemoCovers.address(artist: "Portishead", album: "Third"), navidrome: 5, file: 3),
        RatingConflict(id: "c2", songId: "nd-untrue-2", title: "Archangel", artist: "Burial", album: "Untrue",
                       cover: DemoCovers.address(artist: "Burial", album: "Untrue"), navidrome: 4, file: 5),
    ]
}

extension Router {
    /// `-demo-screen diary...`: the Diary in Profile, Kid A's page with its suggestion, or Conflicts.
    func openDiaryDemoScreen(_ screen: DemoScreen) {
        go(.settings)
        let path: [SettingsRoute] = switch screen {
        case .diaryAlbum: [.diary, .diaryAlbum(DemoFixtures.diarySuggestedAlbumID)]
        case .diaryConflicts: [.diary, .diaryConflicts]
        default: [.diary]
        }
        SettingsNavigation.shared.path = NavigationPath(path)
    }
}
