import Foundation

/// Demo answers for Profile › Library (duplicates, tags and covers, storage) and the
/// ListenBrainz link.
extension DemoFixtures {
    private static func healthRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    private static let gb: Int64 = 1_000_000_000

    static var healthRoutes: [Route] {
        [
            healthRoute("GET", "/library/health") { _ in
                .json(DemoMode.screen == .libraryDuplicatesPartial ? libraryHealthCheckingJSON : libraryHealthJSON)
            },
            // Every fix answers at once with a job; the demo's are done already, with Undo.
            healthRoute("POST", "/library/health/fix") { _ in .json(job("health-fix", "Kept the best copy of Kid A by Radiohead")) },
            healthRoute("POST", "/library/health/fix-all") { _ in .json(job("health-fix-all", "Tidied 3 albums", fixed: 3)) },
            healthRoute("GET", "/library/checks") { _ in .json(checksJSON) },
            healthRoute("POST", "/library/checks/run") { _ in .json(checksJSON) },
            healthRoute("POST", "/library/fix-all") { _ in .json(job("fix-all", "Fixed 12 albums", fixed: 12)) },
            healthRoute("POST", "/library/trash/:id/restore") { _ in .json(job("trash-restore", "Undid it", batch: nil)) },
            healthRoute("GET", "/library/jobs/:id") { request in
                .json(job("health-fix", "Kept the best copy of Kid A by Radiohead", id: request.segments[2], state: "done"))
            },
            healthRoute("GET", "/library/tags") { _ in .json(libraryTagsJSON) },
            healthRoute("POST", "/library/tags/fix") { _ in .json(job("tag-fix", "Fixed the tags of Rounds by Four Tet")) },
            healthRoute("GET", "/library/splits") { _ in .json(splitsJSON) },
            healthRoute("POST", "/library/splits/check") { _ in .json(splitsJSON) },
            healthRoute("POST", "/library/splits/fix") { _ in .json(job("split-fix", "Made Wish You Were Here 50 one album")) },
            healthRoute("POST", "/library/splits/fix-all") { _ in .json(job("split-fix-all", "Tidied 2 albums", fixed: 2)) },
            healthRoute("GET", "/library/storage") { _ in .json(storageJSON) },
            healthRoute("GET", "/library/unplayed") { _ in .json(unplayedJSON) },
            healthRoute("DELETE", "/library/unplayed/:id") { _ in .json(job("unplayed-remove", "Removed Sable, fable", batch: "1765900000-2")) },
            healthRoute("POST", "/library/unplayed/undo/:batch") { _ in .json(job("unplayed-undo", "Put it back", batch: nil)) },
            healthRoute("GET", "/session/listenbrainz") { _ in .json(#"{"username":"aidan"}"#) },
            healthRoute("PUT", "/session/listenbrainz") { _ in .json(#"{"username":"aidan"}"#) },
            healthRoute("DELETE", "/session/listenbrainz") { _ in .json(#"{"username":null}"#) },
        ]
    }

    /// A library job as the server sends it (a real one answers `running`, then ends).
    static func job(_ kind: String, _ label: String, id: String = "lj-demo", state: String = "done", fixed: Int = 1,
                    batch: String? = "1765900000-9") -> String {
        let done = state != "running"
        let batch = done ? batch.map { #""\#($0)""# } ?? "null" : "null"
        return #"{"id":"\#(id)","kind":"\#(kind)","state":"\#(state)","label":"\#(label)","items":[],"progress":null,"fixed":\#(done ? fixed : 0),"skipped":0,"batch":\#(batch),"left":[],"error":null,"code":null,"started_at":1765900000,"finished_at":\#(done ? "1765900001" : "null")}"#
    }

    private static func copy(_ folder: String, _ codec: String, _ depth: Int?, _ rate: Int?, _ kbps: Int?, _ label: String,
                             tracks: Int, bytes: Int64) -> String {
        let quality = #"{"codec":"\#(codec)","bit_depth":\#(depth.map(String.init) ?? "null"),"sample_rate":\#(rate.map(String.init) ?? "null"),"bitrate_kbps":\#(kbps.map(String.init) ?? "null"),"vbr":false}"#
        return #"{"folder":"\#(folder)","quality":\#(quality),"quality_label":"\#(label)","tracks":\#(tracks),"bytes":\#(bytes)}"#
    }

    private static func duplicate(_ id: String, _ artist: String, _ album: String, _ copies: [String]) -> String {
        #"{"id":"\#(id)","key":"k-\#(id)","kind":"duplicate-album","folders":[],"duplicates":[],"files":10,"album":"\#(album)","album_artist":"\#(artist)","retag":0,"strays":[],"copies":[\#(copies.joined(separator: ","))]}"#
    }

    private static func mixed(_ id: String, _ artist: String, _ album: String, _ qualities: [String]) -> String {
        #"{"id":"\#(id)","key":"k-\#(id)","kind":"mixed-quality","folders":["\#(artist)/\#(album)"],"duplicates":[],"files":0,"album":"\#(album)","album_artist":"\#(artist)","retag":0,"strays":[],"copies":[\#(qualities.joined(separator: ","))]}"#
    }

    private static func twice(_ id: String, _ artist: String, _ album: String, _ tracks: [String]) -> String {
        let folder = "\(artist)/\(album)"
        let pairs = tracks.map { #"["\#(folder)/\#($0).flac","\#(folder)/\#($0) (1).flac"]"# }.joined(separator: ",")
        let copies = [copy(folder, "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: tracks.count * 2, bytes: 180_000_000)]
        return #"{"id":"\#(id)","key":"k-\#(id)","kind":"duplicate-tracks","folders":["\#(folder)"],"duplicates":[\#(pairs)],"files":\#(tracks.count * 2),"album":"\#(album)","album_artist":"\#(artist)","retag":0,"strays":[],"copies":[\#(copies.joined(separator: ","))]}"#
    }

    /// One check as Library's page hears of it. `read`: how much of the library, while it's being read.
    private static func check(_ found: Int, read: Double? = nil, of total: Int = 1512, checked: Bool = true, error: String? = nil) -> String {
        let progress = read.map { #"{"done":\#(Int(($0 * Double(total)).rounded(.up))),"total":\#(total)}"# } ?? "null"
        let at = read == nil && checked ? "1765900000" : "null"
        return #"{"found":\#(found),"checking":\#(read != nil),"progress":\#(progress),"checked_at":\#(at),"error":\#(error.map { #""\#($0)""# } ?? "null")}"#
    }

    /// Library's lights: 12 to fix, or being read, or nothing to fix, or a check that couldn't be done.
    private static var checksJSON: String {
        let now = Int64(Date().timeIntervalSince1970)
        func change(_ id: String, _ ago: Int64, _ label: String) -> String {
            #"{"id":"\#(id)","created_at":\#(now - ago),"label":"\#(label)"}"#
        }
        var lights = [check(4), check(3), check(2), check(5)]
        var fixable = 12
        var changes = [change("batch-1", 3 * 3600, "Merged Blonde by Frank Ocean")]
        switch DemoMode.screen {
        case .libraryHubReading:
            lights = [check(2, read: 0.42), check(3), check(0, read: 0.42), check(0, read: 0.18)]
            fixable = 0
        case .libraryHubClear:
            lights = Array(repeating: check(0), count: 4)
            fixable = 0
            changes.insert(change("batch-3", 5, "Fixed 12 albums"), at: 0)
        case .libraryHubFailed:
            lights[3] = check(0, checked: false, error: "Couldn't reach Deezer.")
            fixable = 7
        case .libraryHubLargeText:
            lights = [check(1204), check(3), check(0, read: 0.42), check(0, checked: false, error: "Couldn't reach Deezer.")]
            changes = [change("batch-1", 3 * 3600, "Merged The Rise and Fall of Ziggy Stardust and the Spiders from Mars by David Bowie")]
        default: break
        }
        let ids = (0..<fixable).map { #""fix-\#($0)""# }.joined(separator: ",")
        let checks = zip(["duplicates", "split_albums", "mixed_quality", "tags"], lights).map { #""\#($0)":\#($1)"# }
        return #"{"albums":1512,\#(checks.joined(separator: ",")),"fixable":[\#(ids)],"unplayed":214,"upgrades":37,"library_bytes":612000000000,"changes":[\#(changes.joined(separator: ","))],"ignored":0}"#
    }

    /// Recent changes in the library check's own answer, for a server without `/library/checks`.
    private static var trashJSON: String {
        let blonde = #"{"id":"batch-1","created_at":\#(Int64(Date().timeIntervalSince1970) - 3 * 3600),"label":"Merged Blonde by Frank Ocean","changes":[{"kind":"moved","path":"Frank Ocean/Blonde (Disc 2)/01 Nikes.flac","to":"Frank Ocean/Blonde (2016)/01 Nikes.flac"}]}"#
        let rainbows = #"{"id":"batch-2","created_at":\#(Int64(Date().timeIntervalSince1970) - 30 * 3600),"label":"Kept the best copy of In Rainbows by Radiohead","changes":[{"kind":"removed","path":"Radiohead/In Rainbows (2007)/01 15 Step.mp3","to":null}]}"#
        return "[\(blonde),\(rainbows)]"
    }

    /// The first check, part way: albums held twice are in, the tracks are still being read.
    static var libraryHealthCheckingJSON: String {
        let partial = [
            duplicate("dup-kid-a", "Radiohead", "Kid A", [
                copy("Radiohead/Kid A (2000)", "flac", 24, 96_000, nil, "FLAC 24/96", tracks: 10, bytes: 812_000_000),
                copy("Radiohead/Kid A", "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: 10, bytes: 402_000_000),
            ]),
            duplicate("dup-untrue", "Burial", "Untrue", [
                copy("Burial/Untrue (2007)", "flac", 24, 44_100, nil, "FLAC 24/44.1", tracks: 13, bytes: 610_000_000),
                copy("Burial/Untrue [MP3]", "mp3", nil, nil, 320, "MP3 320", tracks: 13, bytes: 132_000_000),
            ]),
        ]
        return #"{"albums":0,"tracks":0,"findings":[],"trash":[],"trash_days":30,"ignored":0,"checking":true,"checked_at":null,"progress":{"done":312,"total":864},"partial":[\#(partial.joined(separator: ","))]}"#
    }

    static var libraryHealthJSON: String {
        let findings = [
            twice("dup-rounds", "Four Tet", "Rounds", ["03 Spirit Fingers", "05 She Moves She"]),
            mixed("mixed-in-rainbows", "Radiohead", "In Rainbows", [
                copy("Radiohead/In Rainbows", "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: 8, bytes: 240_000_000),
                copy("Radiohead/In Rainbows", "mp3", nil, nil, 320, "MP3 320", tracks: 2, bytes: 21_000_000),
            ]),
            mixed("mixed-blonde", "Frank Ocean", "Blonde", [
                copy("Frank Ocean/Blonde", "flac", 24, 48_000, nil, "FLAC 24/48", tracks: 15, bytes: 1_020_000_000),
                copy("Frank Ocean/Blonde", "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: 2, bytes: 61_000_000),
            ]),
            duplicate("dup-kid-a", "Radiohead", "Kid A", [
                copy("Radiohead/Kid A (2000)", "flac", 24, 96_000, nil, "FLAC 24/96", tracks: 10, bytes: 812_000_000),
                copy("Radiohead/Kid A", "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: 10, bytes: 402_000_000),
            ]),
            duplicate("dup-untrue", "Burial", "Untrue", [
                copy("Burial/Untrue (2007)", "flac", 24, 44_100, nil, "FLAC 24/44.1", tracks: 13, bytes: 610_000_000),
                copy("Burial/Untrue [MP3]", "mp3", nil, nil, 320, "MP3 320", tracks: 13, bytes: 132_000_000),
            ]),
            duplicate("dup-punisher", "Phoebe Bridgers", "Punisher", [
                copy("Phoebe Bridgers/Punisher (2020)", "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: 11, bytes: 398_000_000),
                copy("Phoebe Bridgers/Punisher", "flac", 16, 44_100, nil, "FLAC 16/44.1", tracks: 9, bytes: 331_000_000),
            ]),
        ]
        return #"{"albums":864,"tracks":10241,"findings":[\#(findings.joined(separator: ","))],"trash":\#(trashJSON),"trash_days":30,"ignored":1,"checked_at":1765900000,"partial":[]}"#
    }

    /// Wish You Were Here 50 as Navidrome showed it, and an album with another's tracks in it.
    static var splitsJSON: String {
        let wywh = "Pink Floyd/Wish You Were Here 50 [Explicit]"
        let dates = #"{"tag":"date","from":["2011-09-26"],"to":["2025-12-12"]},{"tag":"year","from":["2011"],"to":["2025"]}"#
        let stray = #"{"tag":"release-id","from":["b1a2c3"],"to":[]}"#
        let changes = [
            #"{"file":"\#(wywh)/04 - Wish You Were Here.flac","changes":[\#(dates)]}"#,
            #"{"file":"\#(wywh)/05 - Shine On You Crazy Diamond (Parts VI-IX).flac","changes":[\#(stray)]}"#,
        ].joined(separator: ",")
        let first = #"{"id":"wywh","artist":"Pink Floyd","album":"Wish You Were Here 50 [Explicit]","folders":["\#(wywh)"],"tracks":9,"pieces":3,"differs":["date","year","release-id"],"blocked":null,"changes":[\#(changes)]}"#
        let second = #"{"id":"kid-a","artist":"Radiohead","album":"Kid A Mnesia","folders":["Radiohead/Kid A Mnesia"],"tracks":34,"pieces":2,"differs":["album","date"],"blocked":"other-album","changes":[]}"#
        let folders = #"{"id":"punisher","artist":"Phoebe Bridgers","album":"Punisher","folders":["Phoebe Bridgers/Punisher (2020)","Phoebe Bridgers/Punisher [Disc 2]"],"tracks":11,"pieces":2,"differs":[],"blocked":null,"changes":[],"kind":"folders"}"#
        // Guests in the artist and no album artist: nothing here makes it one album.
        let guests = #"{"id":"donda","artist":"Kanye West","album":"Donda","folders":["Kanye West/Donda (2021)"],"tracks":27,"pieces":14,"differs":[],"blocked":"no-album-artist","changes":[]}"#
        // Spelt two ways with nothing to tell which: no fix of its own, one per name.
        let orchard = "Kite Union/1998 - Glass Orchard", orchrd = "Kite Union/1998 - Glass Orchrd"
        let retag = { (folder: String, numbers: ClosedRange<Int>, from: String, to: String) in
            numbers.map { #"{"file":"\#(folder)/\#(String(format: "%02d", $0)).flac","changes":[{"tag":"album","from":["\#(from)"],"to":["\#(to)"]}]}"# }
                .joined(separator: ",")
        }
        let keepRight = #"{"spelling":"Glass Orchard","into":"\#(orchard)","changes":[\#(retag(orchrd, 7...11, "Glass Orchrd", "Glass Orchard"))]}"#
        let keepTypo = #"{"spelling":"Glass Orchrd","into":"\#(orchrd)","changes":[\#(retag(orchard, 1...6, "Glass Orchard", "Glass Orchrd"))]}"#
        let spelt = #"{"id":"glass-orchard","artist":"Kite Union","album":"Glass Orchard / Glass Orchrd","folders":["\#(orchard)","\#(orchrd)"],"tracks":11,"pieces":2,"differs":["album"],"blocked":null,"changes":[],"into":null,"asks":true,"spellings":["Glass Orchard","Glass Orchrd"],"plans":[\#(keepRight),\#(keepTypo)]}"#
        // Only on their own screens: Library's light says three.
        let own: [String] = switch DemoMode.screen {
        case .librarySplitGuests: [guests]
        case .librarySplitSpelt, .librarySplitSpeltPicked: [spelt]
        default: []
        }
        let findings = [first, folders, second] + own
        return #"{"albums":412,"tracks":5120,"findings":[\#(findings.joined(separator: ","))],"checking":false,"checked_at":1765900000}"#
    }

    static var libraryTagsJSON: String {
        let rounds = DemoCatalogue.rounds
        let okComputer = DemoCatalogue.okComputer
        let untrue = DemoCatalogue.untrue
        let kidA = DemoCatalogue.kidA
        return #"""
        {"albums":864,"unmatched":2,"findings":[
         {"id":"tag-rounds","folder":"Four Tet/Rounds","artist":"\#(rounds.artist)","album":"\#(rounds.title)","cover_problem":"missing","cover":"\#(rounds.cover)","changes":[]},
         {"id":"tag-kid-a","folder":"Radiohead/Kid A","artist":"\#(kidA.artist)","album":"\#(kidA.title)","cover_problem":null,"cover":null,"changes":[{"field":"year","file":null,"from":null,"to":"2000"}]},
         {"id":"tag-untrue","folder":"Burial/Untrue","artist":"\#(untrue.artist)","album":"\#(untrue.title)","cover_problem":null,"cover":null,"changes":[{"field":"title","file":"Burial/Untrue/03.flac","from":"Track 03","to":"Near Dark"}]},
         {"id":"tag-ok","folder":"Radiohead/OK Computer","artist":"\#(okComputer.artist)","album":"\#(okComputer.title)","cover_problem":"small","cover":"\#(okComputer.cover)","changes":[{"field":"album-artist","file":null,"from":"Radiohead feat. Thom","to":"Radiohead"}]}
        ]}
        """#
    }

    static var storageJSON: String {
        let rows = [("aidan", 840), ("maya", 480), ("jonah", 290), ("priya", 120), ("theo", 70)]
            .map { #"{"username":"\#($0.0)","bytes":\#(Int64($0.1) * gb),"albums":\#($0.1 / 3)}"# }
        let biggest = [(DemoCatalogue.okComputer, 2_400_000_000), (DemoCatalogue.kidA, 2_100_000_000)]
            .map { album, bytes in
                #"{"folder":"\#(album.artist)/\#(album.title)","artist":"\#(album.artist)","album":"\#(album.title)","bytes":\#(bytes)}"#
            }
        return #"{"library_bytes":\#(1_800 * gb),"disk_bytes":\#(4_000 * gb),"disk_free_bytes":\#(2_200 * gb),"people":[\#(rows.joined(separator: ","))],"biggest":[\#(biggest.joined(separator: ","))],"measured_at":1765900000}"#
    }

    static var unplayedJSON: String {
        let rows = [
            (DemoCatalogue.sable, "maya", 1_480_000_000, 1_752_000_000),
            (DemoCatalogue.desire, "jonah", 1_120_000_000, 1_748_000_000),
            (DemoCatalogue.jubilee, "aidan", 690_000_000, 1_741_000_000),
            (DemoCatalogue.beTheCowboy, "priya", 410_000_000, 1_730_000_000),
        ].map { album, owner, bytes, added in
            #"{"id":"nd-\#(album.title.lowercased().replacingOccurrences(of: " ", with: "-"))","folder":"\#(album.artist)/\#(album.title)","artist":"\#(album.artist)","album":"\#(album.title)","bytes":\#(bytes),"added_at":\#(added),"cover":"\#(album.cover)","owner":"\#(owner)"}"#
        }
        return #"{"albums":[\#(rows.joined(separator: ","))],"measured_at":1765900000}"#
    }
}
