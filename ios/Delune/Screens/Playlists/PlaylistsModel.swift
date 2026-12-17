import Foundation
import Observation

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
                let list = try await self.app.api { try await $0.savedPlaylists() }
                self.summaries = list.filter { Removals.shared.keeps($0.id) }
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
                let playlist = try await self.app.api { try await $0.savedPlaylist(id) }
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

    /// Keep a pasted playlist with every album its songs are on.
    func save(url: String, albums: [PlaylistAlbum]) async throws -> SavedPlaylist {
        let playlist = try await app.api { try await $0.savePlaylist(url: url, albums: albums) }
        store(playlist)
        return playlist
    }

    /// Get these albums (indexes into `albums`); empty gets everything "Get all" covers.
    func get(_ id: String, albums: [Int]) async throws {
        do {
            let playlist = try await app.api { try await $0.getSavedPlaylistAlbums(id, albums: albums) }
            store(playlist)
            Haptics.success()
            Task { await PushManager.shared.askAfterFirstDownload() }
        } catch {
            Haptics.error()
            throw error
        }
        await app.hunts.refresh()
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
            try await app.api { try await $0.removeSavedPlaylist(id, navidrome: navidrome) }
        }
    }
}
