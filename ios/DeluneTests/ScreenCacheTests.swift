import Foundation
import Testing

@testable import Delune

@Suite struct ScreenCacheTests {
    private let folder = FileManager.default.temporaryDirectory
        .appendingPathComponent("screen-cache-\(UUID().uuidString)", isDirectory: true)
    private let server = URL(string: "https://music.example")!

    @Test func whatWasSavedComesBackForTheSameSignIn() {
        let me = ScreenCache.owner(server: server, token: "a")
        ScreenCache.save(["one", "two"], "list", owner: me, in: folder)
        #expect(ScreenCache.load([String].self, "list", owner: me, in: folder) == ["one", "two"])
        ScreenCache.forget(in: folder)
    }

    @Test func anotherSignInNeverReadsIt() {
        let first = ScreenCache.owner(server: server, token: "a")
        let second = ScreenCache.owner(server: server, token: "b")
        let elsewhere = ScreenCache.owner(server: URL(string: "https://other.example")!, token: "a")
        #expect(Set([first, second, elsewhere]).count == 3)
        ScreenCache.save(["mine"], "list", owner: first, in: folder)
        #expect(ScreenCache.load([String].self, "list", owner: second, in: folder) == nil)
        #expect(ScreenCache.load([String].self, "list", owner: elsewhere, in: folder) == nil)
        ScreenCache.forget(in: folder)
    }

    @Test func savingForOneSignInDeletesTheOthers() {
        let first = ScreenCache.owner(server: server, token: "a")
        let second = ScreenCache.owner(server: server, token: "b")
        ScreenCache.save(["old"], "list", owner: first, in: folder)
        ScreenCache.save(["new"], "list", owner: second, in: folder)
        let files = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        #expect(files.allSatisfy { $0.hasPrefix(second + "-") })
        ScreenCache.forget(in: folder)
    }

    @Test func signingOutForgetsEverything() {
        let me = ScreenCache.owner(server: server, token: "a")
        ScreenCache.save(["mine"], "list", owner: me, in: folder)
        ScreenCache.forget(in: folder)
        #expect(ScreenCache.load([String].self, "list", owner: me, in: folder) == nil)
    }

    @Test func nobodySignedInKeepsNothing() {
        ScreenCache.save(["x"], "list", owner: nil, in: folder)
        #expect(!FileManager.default.fileExists(atPath: folder.path))
    }

    @Test func downloadsSurviveTheRoundTrip() {
        let me = ScreenCache.owner(server: server, token: "a")
        ScreenCache.save(DemoFixtures.downloads, "downloads", owner: me, in: folder)
        #expect(ScreenCache.load([DownloadJob].self, "downloads", owner: me, in: folder) == DemoFixtures.downloads)
        ScreenCache.forget(in: folder)
    }
}
