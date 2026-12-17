import Foundation
import Testing

@testable import Delune

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try APIClient.decoder.decode(T.self, from: Data(json.utf8))
}

private func track(problem: String? = nil) -> ReviewTrack {
    ReviewTrack(file: "01.flac", destination: "A/B/01 x.flac", title: "x", artist: "A", track: 1, disc: 1, quality: nil,
                qualityLabel: nil, durationSecs: 60, cutoffHz: nil, suspectTranscode: false, problem: problem, replaces: nil,
                skipped: false)
}

private func check(problem: String? = nil, blocked: String? = nil, faults: [String] = [], conflicts: [String] = []) -> ReviewCheck {
    ReviewCheck(
        report: ReviewReport(albumArtist: "A", album: "B", year: nil, tracks: [track(problem: problem)], cover: nil, warnings: [],
                             conflicts: conflicts, libraryDir: nil, blockedReason: blocked),
        faults: faults)
}

@Suite struct Round3Tests {
    @Test func onlyChecksWithNothingToLookAtAreClean() {
        #expect(check().isClean)
        #expect(!check(problem: "Sounds like an MP3").isClean)
        #expect(!check(blocked: "Track 9 is cut short", faults: ["Track 9 is cut short"]).isClean)
        #expect(!check(conflicts: ["Punisher"]).isClean)
    }

    @Test func findingsReadLikeTheWeb() throws {
        let split = try decode(HealthFinding.self, """
        {"id":"1","key":"k","kind":"split-album","folders":["Phoebe Bridgers/Punisher (2020)","Phoebe Bridgers/Punisher [Deluxe]"],
         "duplicates":[],"files":13,"album":null,"album_artist":null,"retag":0,"strays":[]}
        """)
        #expect(split.wording.title == "Punisher by Phoebe Bridgers is in 2 folders")
        #expect(split.wording.action == "Merge")

        let dupes = try decode(HealthFinding.self, """
        {"id":"2","key":"k","kind":"duplicate-tracks","folders":["Four Tet/Rounds (2003)"],
         "duplicates":[["a.flac","a (1).flac"]],"files":2,"album":null,"album_artist":null,"retag":0,"strays":[]}
        """)
        #expect(dupes.wording.title == "1 track twice in Rounds")
    }

    @Test func trashBatchesCountTheirChanges() {
        let batch = TrashBatch(id: "b", createdAt: 0, label: nil, changes: [
            TrashChange(kind: "moved", path: "a", to: "b"), TrashChange(kind: "moved", path: "c", to: "d"),
            TrashChange(kind: "removed", path: "e", to: nil),
        ])
        #expect(batch.counts == "2 moved, 1 in the trash")
    }

    @Test func scheduleTimesRoundTripInTheirZone() throws {
        let zone = try #require(TimeZone(identifier: "Europe/London"))
        for minute in [0, 18 * 60, 23 * 60 + 30] {
            #expect(SpeedSchedule.minute(of: SpeedSchedule.date(minute: minute, in: zone), in: zone) == minute)
        }
        #expect(SpeedSchedule.evening(timeZone: "Europe/London")["start_minute"] == .int(1080))
    }

    @Test func demoNamingDropsEmptyOptionalParts() {
        let fields = ["album_artist": "Radiohead", "album": "OK Computer", "edition": "", "track": "02", "title": "Airbag"]
        #expect(DemoNaming.render("{album_artist}/{album}[ ({edition})]/{track} - {title}", fields)
            == "Radiohead/OK Computer/02 - Airbag")
        #expect(DemoNaming.render("{album}[ ({edition})]", ["album": "X", "edition": "Deluxe"]) == "X (Deluxe)")
    }

    @Test func bandcampAccountDecodes() throws {
        let account = try decode(BandcampAccount.self, """
        {"linked":true,"username":"moonlit","name":null,"purchases":4,"synced_at":1700000000,"syncing":false,"problem":null}
        """)
        #expect(account.linked && account.purchases == 4 && account.syncedAt == 1_700_000_000)
    }

    @Test func followsKeepWhoAddedThem() throws {
        let follow = try decode(Follow.self, #"{"artist":"Bon Iver","deezer_id":1190,"picture":null,"added_by":"maya"}"#)
        #expect(follow.addedBy == "maya")
        let old = try decode(Follow.self, #"{"artist":"Bon Iver","deezer_id":1190,"picture":null}"#)
        #expect(old.addedBy == nil)
    }
}
