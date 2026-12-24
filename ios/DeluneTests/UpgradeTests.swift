import Foundation
import Testing
#if canImport(SwiftUI)
    import SwiftUI
#endif

@testable import Delune

/// Upgrades found ahead (`better`) and the `/settings/library` link a better-copy alert opens.
@Suite struct UpgradeTests {
    private func album(target: MinQuality = .lossless, better: String? = nil) -> UpgradeAlbum {
        UpgradeAlbum(id: "nd-1", artist: "Mitski", title: "Puberty 2", year: 2016, cover: nil, quality: "MP3 320",
                     lossy: true, target: target, better: better)
    }

    @Test func decodesBetterAndOlderServersWithout() throws {
        let json = #"{"id":"nd-1","artist":"A","title":"B","year":null,"cover":null,"quality":"MP3 320","lossy":true,"target":"lossless","better":"FLAC 24/96"}"#
        let found = try APIClient.decoder.decode(UpgradeAlbum.self, from: Data(json.utf8))
        #expect(found.better == "FLAC 24/96")
        let older = #"{"id":"nd-1","artist":"A","title":"B","year":null,"cover":null,"quality":"MP3 320","lossy":true,"target":"lossless"}"#
        #expect(try APIClient.decoder.decode(UpgradeAlbum.self, from: Data(older.utf8)).better == nil)
    }

    @Test func aFirstLookSaysHowFarItHasGot() throws {
        let partial = #"{"albums":[],"checked_at":null,"progress":{"done":312,"total":1500}}"#
        let upgrades = try APIClient.decoder.decode(Upgrades.self, from: Data(partial.utf8))
        #expect(upgrades.progress?.checkedText == "\(312.formatted()) of \(1500.formatted()) checked")
        let older = #"{"albums":[],"checked_at":1765900000}"#
        #expect(try APIClient.decoder.decode(Upgrades.self, from: Data(older.utf8)).progress == nil)
    }

    @Test(arguments: [
        ("FLAC 24/96", true),
        ("FLAC 24/44.1", true),
        ("FLAC 16/88.2", true),
        ("FLAC 16/44.1", false),
        ("FLAC 16/48", false),
        ("FLAC", false),
    ])
    func hiResIsDeeperOrFaster(label: String, hiRes: Bool) {
        #expect(UpgradeAlbum.isHiRes(label) == hiRes)
    }

    @Test func aCopyFoundAheadIsWhatTheRowPointsAt() {
        let found = album(better: "FLAC 24/96")
        #expect(found.found == "FLAC 24/96")
        #expect(found.toLabel == "FLAC 24/96")
        #expect(found.toIsHiRes)
        let cd = album(target: .hiRes, better: "FLAC 16/44.1")
        #expect(cd.toLabel == "FLAC 16/44.1")
        #expect(!cd.toIsHiRes)
    }

    @Test func nothingFoundPointsAtTheTarget() {
        #expect(album().found == nil)
        #expect(album().toLabel == "FLAC")
        #expect(!album().toIsHiRes)
        #expect(album(target: .hiRes).toLabel == "Hi-res FLAC")
        #expect(album(target: .hiRes).toIsHiRes)
        #expect(album(better: "  ").found == nil)
    }

    @Test(arguments: [
        ("/settings/library", Destination.upgrades),
        ("/settings/library/", .upgrades),
        ("https://delune.example.com/settings/library", .upgrades),
        ("delune://open/settings/library", .upgrades),
        ("/settings/libraryish", .settings),
        ("/settings", .settings),
    ])
    func upgradeLinksOpenUpgrades(link: String, expected: Destination) {
        #expect(Destination.from(link: link) == expected)
    }

    @MainActor @Test func upgradesOpenAsAPageInDownloads() {
        let router = Router()
        router.go(.settings)
        router.open(link: "/settings/library")
        #expect(router.sheet == nil, "no sheet: Upgrades is Downloads content, like History")
        #expect(router.tab == .downloads)
        #expect(DownloadsNavigation.shared.path == NavigationPath([DownloadsRoute.upgrades]))
    }
}
