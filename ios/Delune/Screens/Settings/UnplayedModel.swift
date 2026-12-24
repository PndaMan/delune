import Foundation
import Observation

@MainActor
@Observable
final class UnplayedModel {
    /// nil until the first answer.
    private(set) var albums: [UnplayedAlbum]?
    var error: String?
    /// The last album removed here, while Undo is offered.
    private(set) var undoable: Removed?
    var server = ServerRoute.app

    struct Removed: Equatable, Sendable {
        let album: UnplayedAlbum
        let batch: String
    }

    var freed: Int64 { albums?.reduce(0) { $0 + $1.bytes } ?? 0 }

    func load() async {
        do {
            let found = try await server.api { try await $0.unplayedAlbums() }
            albums = found.albums.filter { Removals.shared.keeps($0.id) }
            error = nil
        } catch {
            if albums == nil { self.error = APIError.message(error) }
        }
    }

    /// Takes the row out at once and moves the album to the trash; puts it back with the reason
    /// if the server says no.
    func remove(_ album: UnplayedAlbum) async {
        let before = albums
        var batch: String?
        await Removals.shared.run(
            "Couldn't remove", id: album.id,
            take: { albums?.removeAll { $0.id == album.id } },
            putBack: { albums = before }
        ) {
            batch = try await server.api { try await $0.removeUnplayed(album.id) }.batch
        }
        if let batch { undoable = Removed(album: album, batch: batch) }
    }

    /// Puts the last removed album back: the row returns at once, and leaves again with the reason
    /// if that fails.
    @discardableResult
    func undo() -> Task<Result<TrashRestored, APIError>, Never>? {
        guard let removed = undoable else { return nil }
        undoable = nil
        let server = server
        return Starts.shared.run(
            removed.batch,
            show: { insert(removed.album) },
            { try await server.api { try await $0.undoUnplayed(removed.batch) } },
            failed: { [weak self] _ in self?.albums?.removeAll { $0.id == removed.album.id } }
        )
    }

    /// Why the last Undo didn't go.
    func undoFailure(_ batch: String) -> String? { Starts.shared.reason(batch) }

    func dismissUndo() { undoable = nil }

    private func insert(_ album: UnplayedAlbum) {
        guard var list = albums, !list.contains(where: { $0.id == album.id }) else { return }
        list.append(album)
        list.sort { $0.bytes != $1.bytes ? $0.bytes > $1.bytes : $0.folder < $1.folder }
        albums = list
    }
}

extension UnplayedAlbum {
    /// "Mar 2026".
    var added: String? {
        addedAt.map { Date(timeIntervalSince1970: TimeInterval($0)).formatted(.dateTime.month(.abbreviated).year()) }
    }
}
