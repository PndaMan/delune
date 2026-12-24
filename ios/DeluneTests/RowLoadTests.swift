#if canImport(UIKit)
import SwiftUI
import Testing

@testable import Delune

/// The demo server, noting what it's asked.
private final class Noting: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://noting.invalid")!
    let token: String? = "noting"
    private let lock = NSLock()
    private var paths: [String] = []

    var asked: [String] { lock.withLock { paths } }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        lock.withLock { paths.append("\(method) \(path)") }
        return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

/// Rows that load themselves, shown for real: a list never runs `.task` for rows that aren't there
/// yet, so a load hung on them alone never starts.
@MainActor
@Suite(.serialized) struct RowLoadTests {
    /// Puts `page` on screen until `done`, for five seconds at most. Whether it was.
    private func show(_ page: some View, _ server: Noting, until done: () -> Bool) async throws -> Bool {
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let app = AppModel(client: server, me: DemoFixtures.me)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIHostingController(
            rootView: NavigationStack { page }.environment(app).environment(Router.shared))
        window.isHidden = false
        defer { window.isHidden = true }
        for _ in 0..<100 where !done() {
            try await Task.sleep(for: .milliseconds(50))
        }
        return done()
    }

    @Test func sharingHasItsSwitchWithoutTheSoulseekTab() async throws {
        // Signed out: forgets what another page loaded.
        await SharingLive.shared.load(AppModel.shared)
        try #require(SharingLive.shared.document == nil)
        let loaded = try await show(SharingSettings(), Noting(), until: { SharingLive.shared.document != nil })
        #expect(loaded)
    }

    @Test func aPersonsStorageLoads() async throws {
        let server = Noting()
        let page = List { PersonStorageRow(username: "sam") }
        let asked = try await show(page, server, until: { server.asked.contains("GET /library/storage") })
        #expect(asked)
    }
}
#endif
