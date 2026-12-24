import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

@MainActor
@Observable
final class WishlistModel {
    private(set) var items: [WishlistItem] = []
    private(set) var loaded = false
    var error: String? = nil

    /// How this reaches the server; tests give it their own.
    @ObservationIgnored var server = ServerRoute.app

    private var app: AppModel { AppModel.shared }

    /// Still being looked for: not paused, nothing downloaded for it yet.
    var waiting: Int { items.filter { !$0.paused && $0.downloadId == nil }.count }

    func reset() {
        items = []
        loaded = false
    }

    func refresh() async {
        guard app.me?.permissions.download ?? true else { return }
        do {
            let fresh = try await server.api { try await $0.wishlist() }
                .filter { Removals.shared.keeps($0.id) }
            items = merged(fresh)
            loaded = true
            error = nil
        } catch {
            if !loaded { self.error = APIError.message(error) }
        }
    }

    /// The server's list, newest first, after placeholders it doesn't have yet: still being added,
    /// or not added (with a reason in `Starts`).
    private func merged(_ fresh: [WishlistItem]) -> [WishlistItem] {
        let queries = Set(fresh.map { Self.key($0.query) })
        let waiting = items.filter { item in
            StartKey.isPlaceholder(item.id) && !queries.contains(Self.key(item.query))
                && (Starts.shared.isStarting(item.id) || Starts.shared.reason(item.id) != nil)
        }
        return waiting + fresh.sorted { $0.addedAt > $1.addedAt }
    }

    /// Why this didn't get added, for a placeholder that didn't.
    func reason(for item: WishlistItem) -> String? { Starts.shared.reason(item.id) }
    func isAdding(_ item: WishlistItem) -> Bool { Starts.shared.isStarting(item.id) }

    /// Adds it to the list at once, then waits for the server so the caller still hears why if
    /// it says no (the row stays, with the reason). `begin(query:)` doesn't wait.
    /// `cover`: the album's cover, when the caller has it (a Deezer result).
    func add(query: String, cover: String? = nil) async throws {
        _ = try await launch(query: query, cover: cover).value.get()
        await refresh()
    }

    /// Adds it without waiting: the row shows as added straight away.
    @discardableResult
    func begin(query: String, cover: String? = nil) -> WishlistItem {
        let placeholder = Self.placeholder(WishlistRequest(query: query, autoDownload: true, minQuality: .any, cover: cover),
                                           by: app.me?.username ?? "")
        let task = launch(query: query, cover: cover)
        Task { if case .success = await task.value { await self.refresh() } }
        return placeholder
    }

    private func launch(query: String, cover: String?) -> Task<Result<WishlistItem, APIError>, Never> {
        let request = WishlistRequest(query: query, autoDownload: true, minQuality: .any, cover: cover)
        let placeholder = Self.placeholder(request, by: app.me?.username ?? "")
        let id = placeholder.id
        let server = server
        return Starts.shared.run(id, show: { self.place([placeholder]) }) {
            try await server.api { try await $0.addToWishlist(request) }
        } done: { added in
            if let index = self.items.firstIndex(where: { $0.id == id }) {
                self.items[index] = added
            }
        }
    }

    /// Many at once: every row shows straight away; the server is asked once and the caller waits
    /// for how many it took.
    func add(_ requests: [WishlistRequest]) async throws -> Int {
        let me = app.me?.username ?? ""
        var placeholders: [WishlistItem] = []
        for request in requests {
            let placeholder = Self.placeholder(request, by: me)
            if !placeholders.contains(where: { $0.id == placeholder.id }) { placeholders.append(placeholder) }
        }
        let ids = placeholders.map(\.id)
        Starts.shared.begin(ids)
        withAnimation(.smooth) { place(placeholders) }
        Haptics.impact()
        do {
            let added = try await server.api { try await $0.addToWishlist(requests) }
            Starts.shared.finish(ids)
            await refresh()
            return added
        } catch {
            let error = APIError.from(error)
            Starts.shared.finish(ids, error)
            Haptics.error()
            throw error
        }
    }

    /// Flips at once; back, with why, if the server says no.
    func setPaused(_ item: WishlistItem, _ paused: Bool) async {
        guard !StartKey.isPlaceholder(item.id) else { return }
        if let index = items.firstIndex(where: { $0.id == item.id }) { items[index].paused = paused }
        do {
            let updated = try await server.api { try await $0.updateWishlist(item.id, WishlistUpdate(paused: paused)) }
            if let index = items.firstIndex(where: { $0.id == item.id }) { items[index] = updated }
        } catch {
            if let index = items.firstIndex(where: { $0.id == item.id }) { items[index].paused = !paused }
            Toasts.shared.error(APIError.message(error))
        }
    }

    /// Off the list at once with Undo; the server hears when the toast goes.
    func removeWithUndo(_ item: WishlistItem) {
        let id = item.id
        if StartKey.isPlaceholder(id) {
            Task { await remove(item) }
            return
        }
        let before = items
        Removals.shared.runWithUndo(
            "Removed", id: id,
            take: { items.removeAll { $0.id == id } },
            putBack: { [weak self] in
                guard let self, !self.items.contains(where: { $0.id == id }),
                      let old = before.first(where: { $0.id == id }) else { return }
                self.items.insert(old, at: min(before.firstIndex { $0.id == id } ?? 0, self.items.count))
            },
            { [weak self] in
                guard let self else { return }
                try await self.server.api { try await $0.removeFromWishlist(id) }
            },
            then: { [weak self] in await self?.refresh() }
        )
    }

    /// A placeholder only leaves this phone; the rest go through `Removals`.
    func remove(_ item: WishlistItem) async {
        let id = item.id
        if StartKey.isPlaceholder(id) {
            withAnimation(.smooth) { items.removeAll { $0.id == id } }
            Starts.shared.clear(id)
            return
        }
        let before = items
        await Removals.shared.run(
            "Couldn't remove", id: id,
            take: { items.removeAll { $0.id == id } },
            putBack: { items = before }
        ) {
            try await server.api { try await $0.removeFromWishlist(id) }
        }
        await refresh()
    }

    /// Placeholders go first, replacing ones for the same thing that didn't get added.
    private func place(_ placeholders: [WishlistItem]) {
        let ids = Set(placeholders.map(\.id))
        items.removeAll { ids.contains($0.id) }
        items.insert(contentsOf: placeholders, at: 0)
    }

    static func placeholder(_ request: WishlistRequest, by username: String) -> WishlistItem {
        WishlistItem(id: StartKey.id(request.query, request.track ?? ""), query: request.query, track: request.track,
                     playlist: request.playlist, addedBy: username, addedAt: Int64(Date().timeIntervalSince1970),
                     autoDownload: request.autoDownload, minQuality: request.minQuality, paused: false,
                     lastSearched: nil, lastMatches: 0, downloadId: nil, cover: request.cover)
    }

    private static func key(_ query: String) -> String {
        query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }
}
