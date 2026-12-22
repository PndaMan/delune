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
            healthRoute("GET", "/library/health") { _ in .json(libraryHealthJSON) },
            healthRoute("POST", "/library/health/fix") { _ in
                .json(#"{"moved":0,"trashed":10,"retagged":0,"batch":"1765900000-0"}"#)
            },
            healthRoute("GET", "/library/tags") { _ in .json(libraryTagsJSON) },
            healthRoute("POST", "/library/tags/fix") { _ in .json(#"{"retagged":11,"cover":true,"batch":"1765900000-1"}"#) },
            healthRoute("GET", "/library/splits") { _ in .json(splitsJSON) },
            healthRoute("POST", "/library/splits/check") { _ in .json(splitsJSON) },
            healthRoute("POST", "/library/splits/fix") { _ in
                .json(#"{"retagged":2,"batch":"1765900000-2","backup":".delune-trash/1765900000-2/.delune-album-tags"}"#)
            },
            healthRoute("GET", "/library/storage") { _ in .json(storageJSON) },
            healthRoute("GET", "/library/unplayed") { _ in .json(unplayedJSON) },
            healthRoute("DELETE", "/library/unplayed/:id") { _ in .json(#"{"batch":"1765900000-2"}"#) },
            healthRoute("POST", "/library/unplayed/undo/:batch") { _ in .json(#"{"left":[]}"#) },
            healthRoute("GET", "/session/listenbrainz") { _ in .json(#"{"username":"aidan"}"#) },
            healthRoute("PUT", "/session/listenbrainz") { _ in .json(#"{"username":"aidan"}"#) },
            healthRoute("DELETE", "/session/listenbrainz") { _ in .json(#"{"username":null}"#) },
        ]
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

    static var libraryHealthJSON: String {
        let findings = [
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
        return #"{"albums":864,"tracks":10241,"findings":[\#(findings.joined(separator: ","))],"trash":[],"trash_days":30,"ignored":0}"#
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
        return #"{"albums":412,"tracks":5120,"findings":[\#(first),\#(second)],"checking":false,"checked_at":1765900000}"#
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
