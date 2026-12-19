import Foundation
import Testing

@testable import Delune

/// The demo server, except that every change (anything but GET) waits until the test lets it
/// through, and then fails with `failure` when one is set. Reads answer at once.
private final class HeldServer: DeluneAPI, @unchecked Sendable {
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

    /// Changes that reached the server, as "POST /hunts".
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

/// Things tapped show as started before the server answers, and a refusal stays with its reason.
/// (Serialized: they share `Starts.shared`.)
@MainActor
@Suite(.serialized) struct StartTests {
    private func hunts(_ server: HeldServer) -> HuntsModel {
        let model = HuntsModel()
        model.server = ServerRoute(client: server)
        return model
    }

    @Test func aHuntShowsBeforeTheServerAnswersThenBecomesTheRealOne() async {
        let server = HeldServer()
        let model = hunts(server)
        let request = HuntRequest(artist: "Burial", album: "Untrue", minQuality: .lossless)

        let placeholder = model.begin(request)
        let shown = model.hunt(artist: "burial", album: "UNTRUE")
        #expect(shown?.id == placeholder.id, "there before the server has answered")
        #expect(shown?.isPlaceholder == true)
        #expect(shown?.label == "Starting")
        #expect(shown?.isBusy == true)
        #expect(Starts.shared.isStarting(placeholder.id))
        #expect(await eventually { server.changes == ["POST /hunts"] }, "sent in the background")

        server.release()
        #expect(await eventually { !Starts.shared.isStarting(placeholder.id) })
        let real = model.hunt(artist: "Burial", album: "Untrue")
        #expect(real?.isPlaceholder == false)
        #expect(real?.album == "Untrue")
        #expect(model.hunts.filter { $0.album == "Untrue" }.count == 1, "the placeholder gave way")
        #expect(Starts.shared.reason(placeholder.id) == nil)
    }

    @Test func aRefusedHuntStaysWithItsReason() async {
        let server = HeldServer()
        server.failure = .offline
        let model = hunts(server)
        let placeholder = model.begin(HuntRequest(artist: "Mount Kimbie", album: "Love What Survives"))
        #expect(model.active.contains { $0.id == placeholder.id })

        server.release()
        #expect(await eventually { !Starts.shared.isStarting(placeholder.id) })
        let failed = model.hunt(artist: "Mount Kimbie", album: "Love What Survives")
        #expect(failed?.didntStart == true, "kept, not taken away")
        #expect(failed?.isBusy == false)
        #expect(failed?.label == "Didn't start")
        #expect(failed?.message == "Can't reach your server.")
        #expect(Starts.shared.reason(placeholder.id) == "Can't reach your server.")
        #expect(model.active.contains { $0.id == placeholder.id })

        await model.refresh()
        #expect(model.hunt(id: placeholder.id)?.didntStart == true, "a refresh keeps it")

        await model.stop(failed!)
        #expect(model.hunt(id: placeholder.id) == nil)
        #expect(Starts.shared.reason(placeholder.id) == nil)
    }

    @Test func startStillAsksWhenTheLibraryHasItAlready() async {
        let server = HeldServer()
        server.failure = .server(status: 409, code: "in-library", message: "You have every track already.")
        server.release()
        let model = hunts(server)
        do {
            try await model.start(HuntRequest(artist: "Floating Points", album: "Promises"))
            Issue.record("the caller should hear the question")
        } catch {
            #expect(APIError.from(error).code == "in-library")
        }
        #expect(model.hunt(artist: "Floating Points", album: "Promises") == nil, "a question, not a failure")
    }

    @Test func manyAlbumsShowAtOnceAndReturnBeforeAnyIsSent() async throws {
        let server = HeldServer()
        server.failure = .server(status: 503, code: "http", message: "")
        let model = hunts(server)
        let albums = ["Kid A", "Amnesiac", "Hail to the Thief"]
        let batch = try await model.startMany(albums.map { HuntRequest(artist: "Radiohead", album: $0) })
        #expect(batch.started == 3)
        #expect(albums.allSatisfy { model.hunt(artist: "Radiohead", album: $0)?.isPlaceholder == true })

        server.release()
        await model.sending?.value
        for album in albums {
            let hunt = model.hunt(artist: "Radiohead", album: album)
            #expect(hunt?.didntStart == true)
            #expect(hunt?.reason == "Can't reach your server.")
        }
    }

    @Test func aRefusedPickGoesBackWithTheReason() async throws {
        let server = HeldServer()
        server.failure = .server(status: 409, code: "already-downloading", message: "Someone else's copy is downloading.")
        let model = hunts(server)
        await model.refresh()
        let hunt = try #require(model.hunts.first { $0.status == .needsPick && !$0.options.isEmpty })

        try await model.pick(hunt.options[0], for: hunt)
        #expect(model.hunt(id: hunt.id)?.status == .downloading, "shown as downloading straight away")
        #expect(Starts.shared.isStarting(hunt.id))

        server.release()
        #expect(await eventually { !Starts.shared.isStarting(hunt.id) })
        #expect(model.hunt(id: hunt.id)?.status == .needsPick)
        #expect(model.hunt(id: hunt.id)?.message == "Someone else's copy is downloading.")

        await model.refresh()
        #expect(model.hunt(id: hunt.id)?.reason == "Someone else's copy is downloading.", "still there after a refresh")
    }

    @Test func aWishlistEntryShowsAtOnceAndKeepsWhyItWasntAdded() async {
        let server = HeldServer()
        let model = WishlistModel()
        model.server = ServerRoute(client: server)
        let placeholder = model.begin(query: "Jessica Pratt Here in the Pitch")
        #expect(model.items.first?.id == placeholder.id)
        #expect(model.isAdding(placeholder))

        server.failure = .server(status: 403, code: "not-allowed", message: "You can't add to the wishlist.")
        server.release()
        #expect(await eventually { !model.isAdding(placeholder) })
        #expect(model.items.first?.id == placeholder.id, "kept, not taken away")
        #expect(model.reason(for: placeholder) == "You can't add to the wishlist.")

        await model.refresh()
        #expect(model.items.contains { $0.id == placeholder.id }, "a refresh keeps it")
    }

    @Test func demoStartsComeBackAsTheAlbumAsked() async throws {
        let api = DemoAPI(latency: .zero)
        let hunt = try await api.startHunt(HuntRequest(artist: "Arca", album: "KiCk i"))
        #expect(hunt.album == "KiCk i")
        #expect(try await api.hunts().contains { $0.id == hunt.id })
        let wish = try await api.addToWishlist(WishlistRequest(query: "Arca KiCk ii"))
        #expect(wish.query == "Arca KiCk ii")
        #expect(try await api.wishlist().contains { $0.id == wish.id })
    }
}
