import Foundation
import Testing

@testable import Delune

@Suite struct DiaryDecodingTests {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try APIClient.decoder.decode(T.self, from: Data(json.utf8))
    }

    @Test func diaryWithMissingAndUnknownFields() throws {
        let diary = try decode(Diary.self, """
        {"entries":[
          {"id":"d1","album_id":"AbC1","album":"Untrue","artist":"Burial","year":2007,
           "cover":"/api/v1/artwork/image?album=Untrue","logged_at":1765972800,"source":"imported",
           "rating":4,"suggested":null,"note":null,"something_new":true},
          {"id":"d2","album_id":"x2","album":"Kid A","logged_at":1763553600,"source":"scrobbled"}
         ],
         "can_rate":true,"file_sync":false,"conflicts":0,"later_field":[1,2]}
        """)
        #expect(diary.entries.count == 2)
        let first = diary.entries[0]
        #expect(first.albumId == "AbC1")
        #expect(first.loggedAt == 1_765_972_800)
        #expect(first.source == .imported)
        #expect(first.rating == 4)
        #expect(first.stars == .rated(4))
        let second = diary.entries[1]
        #expect(second.artist == nil && second.year == nil && second.cover == nil && second.note == nil)
        #expect(second.source == .unknown, "A source this app doesn't know still decodes")
        #expect(second.stars == .unrated)
        #expect(diary.canRate && !diary.fileSync && diary.conflicts == 0)
    }

    @Test func albumWithSongsAndNoEntry() throws {
        let album = try decode(DiaryAlbum.self, """
        {"id":"al-1","album":"Blonde","artist":"Frank Ocean","year":2016,"cover":null,"rating":null,"suggested":4,
         "songs":[{"id":"s1","title":"Nikes","track":1,"disc":1,"duration_secs":314,"rating":4},
                  {"id":"s2","title":"Ivy"}],
         "entry":null}
        """)
        #expect(album.stars == .suggested(4))
        #expect(album.stars.keep == 4)
        #expect(album.songs[0].durationSecs == 314)
        #expect(album.songs[1].rating == nil && album.songs[1].track == nil)
        #expect(album.entry == nil)
    }

    @Test func conflicts() throws {
        let conflicts = try decode([RatingConflict].self, """
        [{"id":"c1","song_id":"s9","title":"We Carry On","artist":"Portishead","album":"Third","cover":null,
          "navidrome":5,"file":3}]
        """)
        #expect(conflicts.first?.songId == "s9")
        #expect(conflicts.first?.navidrome == 5 && conflicts.first?.file == 3)
    }

    @Test func bodiesEncodeLikeTheServerReads() throws {
        func json(_ value: some Encodable) throws -> [String: Any] {
            try #require(try JSONSerialization.jsonObject(with: APIClient.encoder.encode(value)) as? [String: Any])
        }
        #expect(try json(DiaryAdd(albumId: "AbC1"))["album_id"] as? String == "AbC1")
        let cleared = try json(DiaryNote(note: nil))
        #expect(cleared.keys.contains("note") && cleared["note"] is NSNull, "A removed note is sent as null")
        #expect(try json(DiaryNote(note: ""))["note"] is NSNull)
        #expect(try json(DiaryNote(note: "Lights off"))["note"] as? String == "Lights off")
        #expect(try json(RatingUpdate(rating: 4))["rating"] as? Int == 4)
        #expect(try json(ConflictChoice(keep: .file))["keep"] as? String == "file")
        #expect(try json(ConflictChoice(keep: .navidrome))["keep"] as? String == "navidrome")
    }

    @Test func diaryAddedNotifications() throws {
        let inbox = try decode(Inbox.self, """
        {"unread":1,"items":[{"id":"n1","kind":"diary-added","at":1765972800,"title":"Rate Untrue?",
          "detail":"Burial","link":"/diary/AbC1","read":false}]}
        """)
        let item = try #require(inbox.items.first)
        #expect(item.kind == "diary-added")
        #expect(Destination.from(link: item.link) == .diary("AbC1"))
        #expect(NotificationKind(rawValue: "diary-added") == .diaryAdded)
        #expect(NotificationKind.diaryAdded.settingLabel == "Diary", "Diary can be muted in Notifications")
        #expect(InboxText.symbol("diary-added") == "star")
        #expect(InboxText.note(item) == "Burial")
    }
}

@Suite struct DiaryLogicTests {
    private static let utc: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        calendar.locale = Locale(identifier: "en_US")
        return calendar
    }()

    private func entry(_ id: String, _ iso: String, rating: Int? = nil, suggested: Int? = nil) -> DiaryEntry {
        let date = ISO8601DateFormatter().date(from: iso)!
        return DiaryEntry(id: id, albumId: "al-\(id)", album: id, artist: nil, year: nil, cover: nil,
                          loggedAt: Int64(date.timeIntervalSince1970), source: .played, rating: rating,
                          suggested: suggested, note: nil)
    }

    @Test func groupsByMonthNewestFirst() {
        let now = ISO8601DateFormatter().date(from: "2026-12-17T12:00:00Z")!
        let months = DiaryMonth.group([
            entry("third", "2026-11-26T12:00:00Z"),
            entry("untrue", "2026-12-17T12:00:00Z"),
            entry("eden", "2026-12-14T12:00:00Z"),
            entry("old", "2025-12-30T12:00:00Z"),
            entry("kida", "2026-11-19T12:00:00Z"),
        ], calendar: Self.utc, now: now)
        #expect(months.map(\.title) == ["December", "November", "December 2025"])
        #expect(months.map(\.id) == ["2026-12", "2026-11", "2025-12"])
        #expect(months[0].entries.map(\.id) == ["untrue", "eden"])
        #expect(months[1].entries.map(\.id) == ["third", "kida"])
        #expect(DiaryMonth.group([], calendar: Self.utc, now: now).isEmpty)
    }

    @Test func dayNumberAndWeekday() {
        let date = ISO8601DateFormatter().date(from: "2026-12-17T12:00:00Z")!
        let day = DiaryMonth.day(date, calendar: Self.utc)
        #expect(day.day == "17")
        #expect(day.weekday == "Thu")
    }

    @Test func ratingWinsOverSuggestion() {
        #expect(StarDisplay(rating: 3, suggested: 5) == .rated(3))
        #expect(StarDisplay(rating: nil, suggested: 4) == .suggested(4))
        #expect(StarDisplay(rating: 0, suggested: 4) == .suggested(4), "0 is Navidrome's no rating")
        #expect(StarDisplay(rating: nil, suggested: nil) == .unrated)
        #expect(StarDisplay(rating: nil, suggested: 9) == .unrated)
        #expect(StarDisplay.suggested(4).isFaded && !StarDisplay.rated(4).isFaded)
        #expect(StarDisplay.suggested(4).keep == 4)
        #expect(StarDisplay.rated(4).keep == nil, "Keep is only offered for a suggestion")
        #expect(StarDisplay.unrated.stars == 0)
        #expect(StarDisplay.suggested(1).spoken == "Suggested 1 star")
    }
}

@Suite struct DiaryLinkTests {
    @Test(arguments: [
        ("/diary", Destination.diary(nil)),
        ("/diary/", .diary(nil)),
        ("/diary/AbC123", .diary("AbC123")),
        ("/Diary/AbC123", .diary("AbC123")),
        ("/diary/a%20b?from=push", .diary("a b")),
        ("/diary/conflicts", .diary(nil)),
        ("delune://open/diary/XyZ", .diary("XyZ")),
        ("https://music.example.com/diary/XyZ", .diary("XyZ")),
        ("/diaryish", .tab(.search)),
    ])
    func routes(link: String, expected: Destination) {
        #expect(Destination.from(link: link) == expected)
    }

    @MainActor @Test func opensTheAlbumInsideProfile() {
        let router = Router()
        router.go(.inbox)
        router.open(link: "/diary/AbC123")
        #expect(router.sheet == nil)
        #expect(router.tab == .profile, "The Diary lives in Profile")
        #expect(SettingsNavigation.shared.path.count == 2)
        router.open(link: "/diary")
        #expect(SettingsNavigation.shared.path.count == 1)
    }
}

@Suite struct DiaryFixtureTests {
    let api = DemoAPI(latency: .zero)

    @Test func diaryAndAlbums() async throws {
        let diary = try await api.diary()
        #expect(diary.entries.count == 6)
        #expect(diary.fileSync && diary.conflicts > 0)
        let suggested = try await api.diaryAlbum(DemoFixtures.diarySuggestedAlbumID)
        #expect(suggested.stars == .suggested(4))
        #expect(!suggested.songs.isEmpty)
        let rated = try await api.rateAlbum(suggested.id, rating: 4)
        #expect(rated.stars == .rated(4))
        try await api.rateSong(suggested.songs[0].id, rating: 5)
        let found = try await api.diaryAlbum(artist: "Radiohead", album: "Kid A")
        #expect(found.id == suggested.id)
        await #expect(throws: APIError.self) { try await api.diaryAlbum(artist: "Nobody", album: "Nothing") }
        let logged = try await api.logAlbum(suggested.id)
        #expect(logged.albumId == suggested.id)
        let noted = try await api.setDiaryNote(diary.entries[0].id, note: "Lights off")
        #expect(noted.note == "Lights off")
        try await api.deleteDiaryEntry(diary.entries[0].id)
    }

    @Test func conflicts() async throws {
        let conflicts = try await api.ratingConflicts()
        #expect(conflicts.count == 2)
        try await api.resolveConflict(conflicts[0].id, keep: .navidrome)
    }
}
