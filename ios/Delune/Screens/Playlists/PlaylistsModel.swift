import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Saved playlists: the list in Profile and each open playlist, kept live while one shows.
@MainActor
@Observable
final class PlaylistsModel {
    private(set) var summaries: [SavedPlaylistSummary] = []
    private(set) var loaded = false
    var error: String? = nil
    /// Open playlists by id.
    private(set) var playlists: [String: SavedPlaylist] = [:]
    private(set) var errors: [String: String] = [:]

    /// How this reaches the server; tests give it their own.
    @ObservationIgnored var server = ServerRoute.app

    /// Screens showing now: the list, and each playlist by id (a count, as two can be stacked).
    @ObservationIgnored private var listShowing = 0
    @ObservationIgnored private var showing: [String: Int] = [:]
    /// One refresh at a time per thing; a change meanwhile asks for one more after.
    @ObservationIgnored private var inFlight: Set<String> = []
    @ObservationIgnored private var again: Set<String> = []

    private var app: AppModel { AppModel.shared }

    func reset() {
        summaries = []
        loaded = false
        error = nil
        playlists = [:]
        errors = [:]
    }

    // MARK: Showing

    func listAppeared() { listShowing += 1 }
    func listDisappeared() { listShowing = max(0, listShowing - 1) }

    func appeared(_ id: String) { showing[id, default: 0] += 1 }
    func disappeared(_ id: String) {
        let count = (showing[id] ?? 1) - 1
        showing[id] = count > 0 ? count : nil
    }

    /// Something changed on the server: refresh what's showing. `playlists` (the topic itself)
    /// also refreshes a list loaded earlier; hunts and downloads only touch what's on screen.
    func live(playlists: Bool) {
        if listShowing > 0 || (playlists && loaded) { Task { await refresh() } }
        for id in showing.keys { Task { await refresh(id) } }
    }

    // MARK: Loading

    func refresh() async {
        await once("list") {
            do {
                let list = try await self.server.api { try await $0.savedPlaylists() }
                // A playlist being kept shows until the server has it.
                let saving = self.summaries.filter { StartKey.isPlaceholder($0.id) && Starts.shared.isStarting($0.id) }
                self.summaries = saving + list.filter { Removals.shared.keeps($0.id) }
                self.loaded = true
                self.error = nil
            } catch {
                if !self.loaded { self.error = APIError.message(error) }
            }
        }
    }

    func refresh(_ id: String) async {
        await once(id) {
            do {
                let playlist = try await self.server.api { try await $0.savedPlaylist(id) }
                // A Get on its way shows its albums as started; the server's answer to it says more.
                guard !Starts.shared.isStarting(id) else { return }
                self.store(playlist)
            } catch {
                if self.playlists[id] == nil { self.errors[id] = APIError.message(error) }
            }
        }
    }

    private func once(_ key: String, _ work: @MainActor () async -> Void) async {
        guard !inFlight.contains(key) else {
            again.insert(key)
            return
        }
        inFlight.insert(key)
        defer { inFlight.remove(key) }
        repeat {
            again.remove(key)
            await work()
        } while again.contains(key)
    }

    func store(_ playlist: SavedPlaylist) {
        playlists[playlist.id] = playlist
        errors[playlist.id] = nil
        let summary = SavedPlaylistSummary(
            id: playlist.id, title: playlist.title, provider: playlist.provider, songs: playlist.songs.count,
            missing: playlist.missing, covers: playlist.covers, createdAt: playlist.createdAt)
        if let index = summaries.firstIndex(where: { $0.id == playlist.id }) {
            // The server picks the list's covers; keep those.
            var kept = summary
            kept.covers = summaries[index].covers
            summaries[index] = kept
        } else if loaded, playlist.owner == app.me?.username {
            summaries.insert(summary, at: 0)
        }
    }

    // MARK: Actions

    /// Keep a pasted playlist with every album its songs are on. It shows in the list at once;
    /// the caller waits for the kept playlist (it opens it). If the server says no, the row goes
    /// again and the caller hears why: there's nothing to open.
    func save(url: String, albums: [PlaylistAlbum]) async throws -> SavedPlaylist {
        let id = StartKey.id(url)
        let placeholder = SavedPlaylistSummary(
            id: id, title: "New playlist", provider: nil, songs: albums.reduce(0) { $0 + $1.songs.count },
            missing: albums.filter { !$0.inLibrary }.reduce(0) { $0 + $1.songs.count },
            covers: Array(albums.compactMap(\.cover).prefix(4)), createdAt: Int64(Date().timeIntervalSince1970))
        let server = server
        let shows = loaded
        let task = Starts.shared.run(id, show: {
            if shows { self.summaries.removeAll { $0.id == id }; self.summaries.insert(placeholder, at: 0) }
        }) {
            try await server.api { try await $0.savePlaylist(url: url, albums: albums) }
        } done: { playlist in
            self.summaries.removeAll { $0.id == id }
            self.store(playlist)
        } failed: { _ in
            self.summaries.removeAll { $0.id == id }
        }
        return try await task.value.get()
    }

    /// Get these albums (indexes into `albums`); empty gets everything "Get all" covers. They
    /// show as looking at once. The caller waits, so it still hears why if the server says no;
    /// the albums go back as they were and the reason stays in `Starts` under the playlist's id.
    func get(_ id: String, albums: [Int]) async throws {
        let before = playlists[id]
        let server = server
        let task = Starts.shared.run(id, show: {
            guard var shown = before else { return }
            let picked = albums.isEmpty ? shown.getAllAlbums : albums
            for index in picked where shown.albums.indices.contains(index) {
                shown.albums[index].state = .looking
            }
            self.playlists[id] = shown
        }) {
            try await server.api { try await $0.getSavedPlaylistAlbums(id, albums: albums) }
        } done: { playlist in
            self.store(playlist)
            if server.isApp { Task { await PushManager.shared.askAfterFirstDownload() } }
        } failed: { _ in
            if let before { self.playlists[id] = before }
        }
        _ = try await task.value.get()
        if server.isApp { await app.hunts.refresh() }
    }

    /// Made into a Navidrome playlist, so it plays there (and in Nautiline). The saved playlist
    /// picks up its Navidrome copy, which turns Add to Navidrome into Play.
    @discardableResult
    func addToNavidrome(_ playlist: SavedPlaylist) async throws -> NavidromePlaylist {
        let url = playlist.url
        let made = try await server.api { try await $0.makeNavidromePlaylist(url: url) }
        await refresh(playlist.id)
        return made
    }

    /// Why the last Get on this playlist didn't go.
    func reason(_ id: String) -> String? { Starts.shared.reason(id) }

    /// Out of delune at once with Undo (Navidrome keeps its copy); the server hears when the toast goes.
    func removeWithUndo(_ id: String) {
        let before = summaries
        Removals.shared.runWithUndo(
            "Removed", id: id,
            take: { summaries.removeAll { $0.id == id } },
            putBack: { [weak self] in
                guard let self, !self.summaries.contains(where: { $0.id == id }),
                      let old = before.first(where: { $0.id == id }) else { return }
                self.summaries.insert(old, at: min(before.firstIndex { $0.id == id } ?? 0, self.summaries.count))
            },
            { [weak self] in
                guard let self else { return }
                try await self.server.api { try await $0.removeSavedPlaylist(id, navidrome: false) }
            }
        )
    }

    /// Takes it out of delune, and out of Navidrome too when asked. Gone from the list at once;
    /// back if the server says no.
    func remove(_ id: String, navidrome: Bool) async {
        let before = summaries
        await Removals.shared.run(
            "Couldn't remove it", id: id,
            take: { summaries.removeAll { $0.id == id } },
            putBack: { summaries = before }
        ) {
            try await server.api { try await $0.removeSavedPlaylist(id, navidrome: navidrome) }
        }
    }
}
