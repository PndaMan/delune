import Foundation
import SwiftUI
import UIKit

/// Demo answers for the library check, file naming, Bandcamp and the schedule and profile in
/// Sharing. These come first, so they win where an older route answers the same path.
extension DemoFixtures {
    private static func round3Route(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static var round3Routes: [Route] {
        [
            // Library check
            round3Route("GET", "/library/health") { _ in .ok(libraryHealth) },
            round3Route("POST", "/library/health/fix") { _ in .ok(CheckFixed(moved: 4, trashed: 1, retagged: 4, batch: "batch-new")) },
            round3Route("POST", "/library/trash/:id/restore") { _ in .ok(TrashRestored(left: [])) },

            // Naming
            round3Route("GET", "/naming") { _ in .ok(NamingSettings(template: NamingPresets.all[0].template, options: .standard)) },
            round3Route("GET", "/naming/tokens") { _ in .ok(namingTokens) },
            round3Route("POST", "/naming/preview") { request in
                let settings = request.body.flatMap { try? APIClient.decoder.decode(NamingSettings.self, from: $0) }
                    ?? NamingSettings(template: NamingPresets.all[0].template, options: .standard)
                return .ok(["examples": DemoNaming.examples(settings)])
            },
            round3Route("POST", "/naming/detect") { _ in
                .ok(DetectedLayout(template: NamingPresets.all[1].template, options: .standard, matching: 187, sampled: 200))
            },

            // Bandcamp
            round3Route("GET", "/bandcamp/account") { _ in .ok(bandcampAccount) },
            round3Route("POST", "/bandcamp/purchases/sync") { _ in .ok(bandcampAccount) },
            round3Route("GET", "/bandcamp/purchases") { _ in .ok(bandcampPurchases) },
            round3Route("POST", "/bandcamp/purchases/:id/download") { _ in .ok(downloads[0]) },

            // Sharing, with a schedule, a profile and someone blocked
            round3Route("GET", "/sharing") { _ in .json(sharingRound3JSON) },
            round3Route("PUT", "/sharing") { request in
                // Echo what was saved, so the screen shows it.
                let settings = String(data: request.body ?? Data(), encoding: .utf8) ?? "{}"
                return .json(sharingRound3JSON.replacingOccurrences(of: sharingRound3Settings, with: settings))
            },

            // Ready to check: Punisher checks clean, so "Import all clean" has something to do.
            round3Route("GET", "/downloads/:id/review") { request in
                var report = review(for: job(request.segments[1]))
                guard DemoMode.screen == .readyToCheck, request.segments[1] == "job-punisher" else {
                    return libraryRoutes.first { $0.matches(request) }?.answer(request) ?? .ok(report)
                }
                report.tracks = report.tracks.map { var track = $0; track.problem = nil; track.suspectTranscode = false; return track }
                return .ok(report)
            },
        ]
    }

    static let libraryHealth = LibraryCheckReport(
        albums: 1_284, tracks: 15_902,
        findings: [
            CheckFinding(
                id: "f-1", key: "split:punisher", kind: "split-album",
                folders: ["Phoebe Bridgers/Punisher (2020)", "Phoebe Bridgers/Punisher [Deluxe]"], duplicates: [], files: 13,
                album: "Punisher", albumArtist: "Phoebe Bridgers", retag: 0, strays: []),
            CheckFinding(
                id: "f-2", key: "mixed:kida", kind: "mixed-album",
                folders: ["Radiohead/Kid A (2000)"], duplicates: [], files: 11,
                album: "Kid A", albumArtist: "Radiohead", retag: 3, strays: ["Radiohead/Kid A (2000)/01 Packt Like Sardines.flac"]),
            CheckFinding(
                id: "f-3", key: "dupes:rounds", kind: "duplicate-tracks",
                folders: ["Four Tet/Rounds (2003)"],
                duplicates: [["Four Tet/Rounds (2003)/03 Spirit Fingers.flac", "Four Tet/Rounds (2003)/03 Spirit Fingers (1).flac"]],
                files: 2, album: nil, albumArtist: nil, retag: 0, strays: []),
        ],
        trash: [
            TrashBatch(
                id: "batch-1", createdAt: now - 60 * 60 * 3, label: "Merged Blonde by Frank Ocean",
                changes: [
                    TrashChange(kind: "moved", path: "Frank Ocean/Blonde (Disc 2)/01 Nikes.flac", to: "Frank Ocean/Blonde (2016)/01 Nikes.flac"),
                    TrashChange(kind: "moved", path: "Frank Ocean/Blonde (Disc 2)/02 Ivy.flac", to: "Frank Ocean/Blonde (2016)/02 Ivy.flac"),
                    TrashChange(kind: "removed", path: "Frank Ocean/Blonde (Disc 2)/cover.jpg", to: nil),
                ]),
            TrashBatch(
                id: "batch-2", createdAt: now - 60 * 60 * 30, label: "Upgraded In Rainbows to FLAC",
                changes: [TrashChange(kind: "removed", path: "Radiohead/In Rainbows (2007)/01 15 Step.mp3", to: nil)]),
        ],
        trashDays: 30, ignored: 1)

    static let namingTokens: [NamingToken] = [
        NamingToken(name: "album_artist", description: "The album's artist"),
        NamingToken(name: "album", description: "The album's title"),
        NamingToken(name: "year", description: "The year it came out"),
        NamingToken(name: "track", description: "The track number, padded"),
        NamingToken(name: "title", description: "The track's title"),
        NamingToken(name: "disc", description: "The disc number"),
        NamingToken(name: "edition", description: "Deluxe, remaster and the like"),
        NamingToken(name: "quality", description: "FLAC 24-96 and the like"),
    ]

    static let bandcampAccount = BandcampAccount(
        linked: true, username: "moonlit", name: "Aidan", purchases: 4, syncedAt: now - 60 * 40, syncing: false, problem: nil)

    static let bandcampPurchases: [BandcampPurchase] = [
        BandcampPurchase(id: "bc-1", title: "Untrue", artist: "Burial", purchasedAt: now - 86_400 * 40,
                         art: DemoCovers.address(artist: "Burial", album: "Untrue"), url: "https://example.com", downloadable: true, job: nil),
        BandcampPurchase(id: "bc-2", title: "Rounds", artist: "Four Tet", purchasedAt: now - 86_400 * 90,
                         art: DemoCovers.address(artist: "Four Tet", album: "Rounds"), url: "https://example.com", downloadable: true,
                         job: "job-rounds"),
        BandcampPurchase(id: "bc-3", title: "Punisher", artist: "Phoebe Bridgers", purchasedAt: now - 86_400 * 200,
                         art: DemoCovers.address(artist: "Phoebe Bridgers", album: "Punisher"), url: "https://example.com",
                         downloadable: true, job: "job-punisher"),
        BandcampPurchase(id: "bc-4", title: "Titanic Rising", artist: "Weyes Blood", purchasedAt: now - 86_400 * 400,
                         art: DemoCovers.address(artist: "Weyes Blood", album: "Titanic Rising"), url: "https://example.com",
                         downloadable: false, job: nil),
    ]

    static let sharingRound3Settings = #"""
    {"enabled":true,"share_name":"moonlit","slots":4,"queue_per_user":200,"speed_limit_kib":1024,"download_limit_kib":null,"refuse_leechers":false,"downloads_at_once":3,"upnp":true,"distributed_children":2,"banned":["leech.king","grabber99"],"schedule":{"start_minute":1080,"end_minute":1380,"upload_limit_kib":256,"download_limit_kib":null,"time_zone":"Europe/London"},"description":"Mostly FLAC. Ask before taking whole discographies."}
    """#

    static var sharingRound3JSON: String {
        #"{"settings":"# + sharingRound3Settings + #","scheduled":false,"library_dir":"/srv/music","scanning":false,"files":15902,"folders":1284,"last_scan":"# + String(now - 60 * 60 * 5) + #","error":null}"#
    }
}

/// A rough stand-in for the server's template renderer, so the naming preview moves in the demo.
enum DemoNaming {
    static func examples(_ settings: NamingSettings) -> [NamingExample] {
        let samples: [(String, [String: String])] = [
            ("An album", ["album_artist": "Radiohead", "album": "OK Computer", "year": "1997", "track": "2",
                          "title": "Paranoid Android", "disc": "1", "edition": "", "quality": "FLAC"]),
            ("A deluxe edition", ["album_artist": "Radiohead", "album": "OK Computer OKNOTOK", "year": "2017", "track": "3",
                                  "title": "Lift", "disc": "2", "edition": "Remastered", "quality": "FLAC 24-96"]),
        ]
        return samples.map { label, fields in
            var fields = fields
            let number = Int(fields["track"] ?? "1") ?? 1
            fields["track"] = String(repeating: "0", count: max(0, settings.options.trackPadding - String(number).count)) + String(number)
            return NamingExample(label: label, path: render(settings.template, fields) + ".flac")
        }
    }

    /// `{field}` becomes its value; `[...]` is dropped when a field inside is empty.
    static func render(_ template: String, _ fields: [String: String]) -> String {
        var out = ""
        var optional: String?
        var optionalEmpty = false
        var token: String?
        for char in template {
            if var name = token {
                if char == "}" {
                    let value = fields[name] ?? ""
                    if optional != nil { optional! += value; if value.isEmpty { optionalEmpty = true } } else { out += value }
                    token = nil
                } else {
                    name.append(char)
                    token = name
                }
            } else if char == "{" {
                token = ""
            } else if char == "[" && optional == nil {
                optional = ""
                optionalEmpty = false
            } else if char == "]", let piece = optional {
                if !optionalEmpty { out += piece }
                optional = nil
            } else if optional != nil {
                optional! += String(char)
            } else {
                out.append(char)
            }
        }
        return out
    }
}

/// A spectrogram drawn in code for the demo: bright lows fading up to a cutoff, dark above it.
enum DemoSpectrogram {
    static func image(seed: String, cutoffHz: Int?) -> UIImage {
        let size = CGSize(width: 900, height: 320)
        let top = 22_050.0
        let cutoff = Double(cutoffHz ?? 22_050)
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in seed.utf8 { hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01B3 }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            let cg = context.cgContext
            cg.setFillColor(UIColor(red: 0.02, green: 0.02, blue: 0.06, alpha: 1).cgColor)
            cg.fill(CGRect(origin: .zero, size: size))
            let columns = 180, rows = 64
            let cell = CGSize(width: size.width / CGFloat(columns), height: size.height / CGFloat(rows))
            for x in 0..<columns {
                hash = hash &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
                let loud = 0.55 + Double((hash >> 33) % 450) / 1000
                for y in 0..<rows {
                    let frequency = Double(y) / Double(rows) * top
                    guard frequency < cutoff else { continue }
                    let level = max(0, loud * (1 - pow(frequency / top, 0.6)) - Double((hash >> UInt64(y % 30)) & 7) / 60)
                    let colour = UIColor(hue: 0.75 - level * 0.62, saturation: 0.9, brightness: min(1, 0.15 + level * 1.1), alpha: 1)
                    cg.setFillColor(colour.cgColor)
                    cg.fill(CGRect(x: CGFloat(x) * cell.width, y: size.height - CGFloat(y + 1) * cell.height,
                                   width: cell.width + 0.5, height: cell.height + 0.5))
                }
            }
        }
    }
}

// MARK: - Round 3 demo screens

extension Router {
    func openRound3DemoScreen(_ screen: DemoScreen) {
        switch screen {
        case .libraryCheck, .fileNaming, .transferSettings, .sharingSettings, .follows, .bandcamp:
            go(.settings)
            let path: [SettingsRoute] = switch screen {
            case .libraryCheck: [.libraryHub, .libraryCheck]
            case .fileNaming: [.library, .naming]
            case .transferSettings: [.transfers]
            case .sharingSettings: [.sharing]
            case .follows: [.follows]
            default: [.bandcamp]
            }
            SettingsNavigation.shared.path = NavigationPath(path)
        case .readyToCheck:
            go(.review)
            reviewOpened()
            DownloadsNavigation.shared.show(.readyToCheck)
        case .importedAlbum:
            // Recently imported's row opens the album in Downloads, not in the Search tab.
            go(.review)
            reviewOpened()
            DownloadsNavigation.shared.show(.readyToCheck)
            DownloadsNavigation.shared.openAlbum(title: DemoCatalogue.inRainbows.title, artist: DemoCatalogue.inRainbows.artist)
        case .reviewPlaying, .reviewSpectrogram:
            openReview("job-punisher")
            Task {
                for _ in 0..<50 where ReviewReports.shared.checks["job-punisher"] == nil {
                    try? await Task.sleep(for: .milliseconds(100))
                }
                guard let tracks = ReviewReports.shared.checks["job-punisher"]?.report.tracks, tracks.count > 6 else { return }
                try? await Task.sleep(for: .milliseconds(600))
                ReviewPlayer.shared.toggle(jobID: "job-punisher", file: tracks[1].file)
                if screen == .reviewSpectrogram {
                    let track = tracks[6]
                    ReviewPlayer.shared.spectrogram = SpectrogramTarget(
                        jobID: "job-punisher", file: track.file, title: track.title, cutoffHz: track.cutoffHz)
                }
            }
        default:
            break
        }
    }
}
