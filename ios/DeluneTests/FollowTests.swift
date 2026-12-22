import Foundation
import Testing

@testable import Delune

/// The demo server, except that a follow or unfollow waits until the test lets it through, and
/// then fails with `failure` when one is set.
private final class HeldFollows: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://held.invalid")!
    let token: String? = "held"

    private let lock = NSLock()
    private var open = false
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var failing: APIError?

    var failure: APIError? {
        get { lock.withLock { failing } }
        set { lock.withLock { failing = newValue } }
    }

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

/// The + on an artist: on at once, in the list once the server says so, back off if it says no.
/// (Serialized: they share `Starts.shared`.)
@MainActor
@Suite(.serialized) struct FollowTests {
    @Test func followingShowsAtOnceAndStaysOnceTheServerHasIt() async {
        let server = HeldFollows()
        let follows = FollowsModel(server: ServerRoute(client: server))
        let target = FollowTarget.artist("Burial")
        Starts.shared.clear(target.startID)
        #expect(!follows.isOn(target))

        let sent = follows.set(target, on: true)
        #expect(follows.isOn(target), "on before the server answers")
        #expect(Starts.shared.isStarting(target.startID))

        server.release()
        let outcome = await sent?.value
        guard case .success? = outcome else {
            Issue.record("the follow didn't go: \(String(describing: outcome))")
            return
        }
        #expect(follows.isOn(target))
        #expect(follows.saved(target), "in the list the server gave back")
        #expect(follows.artist("burial")?.deezerId == 399)
        #expect(follows.reason(target) == nil)
    }

    @Test func aRefusedFollowGoesBackAndSaysWhy() async {
        let server = HeldFollows()
        server.failure = .server(status: 502, code: "lookup-failed", message: "Couldn't look the artist up right now.")
        let follows = FollowsModel(server: ServerRoute(client: server))
        let target = FollowTarget.artist("Mount Kimbie")
        Starts.shared.clear(target.startID)

        let sent = follows.set(target, on: true)
        #expect(follows.isOn(target), "on at once")

        server.release()
        _ = await sent?.value
        #expect(!follows.isOn(target), "back off: the server didn't take it")
        #expect(!follows.saved(target))
        #expect(follows.reason(target) == "Couldn't look the artist up right now.")
    }

    @Test func deezersSpellingStillCountsAsTheArtistAskedFor() async {
        let server = HeldFollows()
        server.release()
        let follows = FollowsModel(server: ServerRoute(client: server))
        try? await follows.follow(artist: "Beyoncé")
        #expect(follows.saved(.artist("beyonce")))
        #expect(follows.saved(.artist("BEYONCÉ")))
    }
}
