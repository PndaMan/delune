import Foundation
import Testing

@testable import Delune

/// The demo server, except that requests whose "METHOD /path" starts with `refuse` fail with
/// `error`.
private final class RefusingServer: DeluneAPI, @unchecked Sendable {
    let base = URL(string: "http://refusing.invalid")!
    let token: String? = "refusing"
    let refuse: String?
    let error: APIError

    init(refuse: String? = nil, error: APIError = .server(status: 409, code: "remove-failed", message: "That didn't work, and nothing changed.")) {
        self.refuse = refuse
        self.error = error
    }

    func exchange(
        _ method: String, _ path: String, query: [URLQueryItem], body: Data?, slow: Bool
    ) async throws -> (status: Int, data: Data) {
        if let refuse, "\(method) \(path)".hasPrefix(refuse) { throw error }
        return try await DemoAPI(latency: .zero).exchange(method, path, query: query, body: body, slow: slow)
    }

    func eventStream(_ path: String, query: [URLQueryItem], timeout: TimeInterval) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { $0.finish() }
    }

    func imageData(_ url: URL) async throws -> Data { Data() }
}

/// Never played: biggest first, Remove takes the row at once and offers Undo, and a refusal
/// either way puts things back with the reason. (Serialized: they share `Removals` and `Starts`.)
@MainActor
@Suite(.serialized) struct UnplayedTests {
    private func model(_ server: RefusingServer) async -> UnplayedModel {
        Toasts.shared.dismiss()
        Starts.shared.reset()
        let model = UnplayedModel()
        model.server = ServerRoute(client: server)
        await model.load()
        return model
    }

    private func ids(_ model: UnplayedModel) -> [String] { model.albums?.map(\.id) ?? [] }

    @Test func biggestFirstWithSizeDateAndCover() async throws {
        let model = await model(RefusingServer())
        let albums = try #require(model.albums)
        #expect(albums.count == 4)
        #expect(albums.map(\.bytes) == albums.map(\.bytes).sorted(by: >))
        #expect(albums.allSatisfy { $0.cover != nil && $0.added != nil })
        #expect(model.freed == albums.reduce(0) { $0 + $1.bytes })
        #expect(model.error == nil)
    }

    @Test func removeTakesTheRowAndUndoPutsItBackInPlace() async throws {
        let model = await model(RefusingServer())
        let first = try #require(model.albums?.first)
        let before = ids(model)

        await model.remove(first)
        #expect(!ids(model).contains(first.id))
        #expect(model.undoable == UnplayedModel.Removed(album: first, batch: "1765900000-2"))
        #expect(Toasts.shared.current?.tone != .error)

        let undo = try #require(model.undo())
        #expect(ids(model) == before, "back at once, in its place, before the server answers")
        #expect(model.undoable == nil)
        _ = await undo.value
        #expect(ids(model) == before)
        #expect(model.undoFailure("1765900000-2") == nil)
    }

    @Test func aRefusedRemoveComesBackWithTheReason() async throws {
        let model = await model(RefusingServer(refuse: "DELETE /library/unplayed/"))
        let first = try #require(model.albums?.first)
        let before = ids(model)

        await model.remove(first)
        #expect(ids(model) == before, "put back")
        #expect(model.undoable == nil, "nothing to undo")
        #expect(Toasts.shared.current?.tone == .error)
        #expect(Toasts.shared.current?.message.hasSuffix("That didn't work, and nothing changed.") == true)
    }

    @Test func aRefusedUndoTakesTheRowOutAgainWithTheReason() async throws {
        let refused = APIError.server(status: 404, code: "not-found", message: "There's nothing of yours to put back.")
        let model = await model(RefusingServer(refuse: "POST /library/unplayed/undo/", error: refused))
        let first = try #require(model.albums?.first)

        await model.remove(first)
        let undo = try #require(model.undo())
        #expect(ids(model).contains(first.id))
        _ = await undo.value
        #expect(!ids(model).contains(first.id))
        #expect(model.undoFailure("1765900000-2") == "There's nothing of yours to put back.")
    }
}
