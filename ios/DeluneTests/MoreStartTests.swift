import Foundation
import Testing

@testable import Delune

/// The demo server, except that every change (anything but GET) waits until the test lets it
/// through, and then fails with `failure` when one is set. Reads answer at once.
private final class HeldChanges: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://held.invalid")!
    let token: String? = "held"

    private let lock = NSLock()
    private var open = false
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var failing: APIError?
    private var sent: [String] = []

    var failure: APIError? {
        get { lock.withLock { failing } }
        set { lock.withLock { failing = newValue } }
    }

    /// Changes that reached the server, as "POST /library/upgrades/all".
    var changes: [String] { lock.withLock { sent } }

    func release() {
        let woken = lock.withLock { () -> [CheckedContinuation<Void, Never>] in
            open = true
            defer { waiting = [] }
            return waiting
        }
        for continuation in woken { continuation.resume() }
    }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        if method != "GET" {
            lock.withLock { sent.append("\(method) \(path)") }
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                let go = lock.withLock { () -> Bool in
                    if open { return true }
                    waiting.append(continuation)
                    return false
                }
                if go { continuation.resume() }
            }
            if let error = failure { throw error }
        }
        return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

/// Waits (up to two seconds) for something the background task does.
@MainActor
private func eventually(_ condition: @MainActor () -> Bool) async -> Bool {
    for _ in 0..<200 {
        if condition() { return true }
        try? await Task.sleep(for: .milliseconds(10))
    }
    return condition()
}

/// Explore's Get, Upgrade and Upgrade all start at once; a refusal stays with its reason, and
/// signing out forgets every start. (Serialized: they share `Starts.shared`.)
@MainActor
@Suite(.serialized) struct MoreStartTests {
    private func explore(_ server: HeldChanges) -> ExploreModel {
        let model = ExploreModel()
        model.server = ServerRoute(client: server)
        return model
    }

    private func hunts(_ server: HeldChanges) -> HuntsModel {
        let model = HuntsModel()
        model.server = ServerRoute(client: server)
        return model
    }

    private func heroPick() async throws -> Pick {
        try #require(try await DemoAPI(latency: .zero).explore().hero)
    }

    private func upgrades() async throws -> [UpgradeAlbum] {
        try await DemoAPI(latency: .zero).upgrades().albums
    }

    @Test func aPickShowsAsGettingBeforeTheServerAnswers() async throws {
        let server = HeldChanges()
        let model = explore(server)
        let pick = try await heroPick()
        Starts.shared.clear(ExploreModel.startID(pick.id))

        let task = model.begin(pick)
        #expect(task != nil)
        #expect(model.isStarting(pick))
        #expect(model.state(of: pick) == .getting || model.state(of: pick) == .requested, "says so at once")
        #expect(model.begin(pick) == nil, "a second tap while it's on its way does nothing")
        #expect(await eventually { server.changes.count == 1 }, "sent in the background")

        server.release()
        _ = await task?.value
        #expect(!model.isStarting(pick))
        #expect(model.state(of: pick) == .getting, "the server made a hunt")
        #expect(model.problem(for: pick) == nil)
    }

    @Test func aRefusedPickGoesBackWithTheReason() async throws {
        let server = HeldChanges()
        server.failure = .offline
        let model = explore(server)
        let pick = try await heroPick()

        let task = model.begin(pick)
        server.release()
        _ = await task?.value
        #expect(!model.isStarting(pick))
        #expect(model.state(of: pick) == pick.state, "back as it was")
        #expect(model.problem(for: pick) == "Can't reach your server.")
        #expect(model.repeatDownload(for: pick) == nil)

        server.failure = nil
        let again = model.begin(pick)
        #expect(model.problem(for: pick) == nil, "trying again clears the reason")
        _ = await again?.value
    }

    @Test func aPickTheLibraryHasAsksInsteadOfFailing() async throws {
        let server = HeldChanges()
        server.failure = .server(status: 409, code: "in-library", message: "You have every track already.")
        server.release()
        let model = explore(server)
        let pick = try await heroPick()

        _ = await model.begin(pick)?.value
        #expect(model.problem(for: pick) == nil, "a question, not a failure")
        #expect(await eventually { model.repeatDownload(for: pick) != nil })
    }

    @Test func anUpgradeShowsAsAHuntAtOnceAndKeepsWhyItDidntStart() async throws {
        let server = HeldChanges()
        server.failure = .offline
        let model = hunts(server)
        let album = try #require(try await upgrades().first)

        let placeholder = model.upgrade(album)
        #expect(placeholder.isPlaceholder)
        #expect(model.hunt(artist: album.artist, album: album.title)?.id == placeholder.id, "there before the answer")
        #expect(placeholder.minQuality == album.target)
        #expect(Starts.shared.isStarting(placeholder.id))

        server.release()
        #expect(await eventually { !Starts.shared.isStarting(placeholder.id) })
        let failed = model.hunt(id: placeholder.id)
        #expect(failed?.didntStart == true)
        #expect(failed?.reason == "Can't reach your server.")

        // Search again upgrades again, rather than starting a plain hunt.
        server.failure = nil
        try await model.retry(try #require(failed))
        #expect(await eventually { server.changes.count == 2 })
        #expect(server.changes.allSatisfy { $0.hasPrefix("POST /library/upgrades/") && $0 != "POST /library/upgrades/all" })
        #expect(await eventually { !Starts.shared.isStarting(placeholder.id) })
        #expect(model.hunt(id: placeholder.id) == nil, "the placeholder gave way to the server's hunt")
        #expect(model.hunt(artist: album.artist, album: album.title)?.isPlaceholder == false)
    }

    @Test func upgradeAllShowsEveryAlbumAtOnceAndEachKeepsTheReason() async throws {
        let server = HeldChanges()
        server.failure = .server(status: 503, code: "http", message: "")
        let model = hunts(server)
        let albums = Array(try await upgrades().prefix(3))
        #expect(!albums.isEmpty)

        model.upgradeAll(albums)
        #expect(Starts.shared.isStarting(HuntsModel.upgradeAllID))
        for album in albums {
            #expect(model.hunt(artist: album.artist, album: album.title)?.isPlaceholder == true)
        }

        server.release()
        #expect(await eventually { !Starts.shared.isStarting(HuntsModel.upgradeAllID) })
        #expect(Starts.shared.reason(HuntsModel.upgradeAllID) == "Can't reach your server.")
        for album in albums {
            let hunt = model.hunt(artist: album.artist, album: album.title)
            #expect(hunt?.didntStart == true)
            #expect(hunt?.reason == "Can't reach your server.")
        }
        Starts.shared.clear(HuntsModel.upgradeAllID)
    }

    @Test func signingOutForgetsEveryStart() {
        Starts.shared.begin(["starting:on-its-way"])
        Starts.shared.finish(["starting:refused"], .offline)
        #expect(Starts.shared.isStarting("starting:on-its-way"))
        #expect(Starts.shared.reason("starting:refused") != nil)

        AppModel.shared.resetData()
        #expect(!Starts.shared.isStarting("starting:on-its-way"))
        #expect(Starts.shared.reason("starting:refused") == nil)
    }
}
