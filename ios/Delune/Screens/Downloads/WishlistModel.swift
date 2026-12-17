import Foundation
import Observation

@MainActor
@Observable
final class WishlistModel {
    private(set) var items: [WishlistItem] = []
    private(set) var loaded = false
    var error: String? = nil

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
            items = try await app.api { try await $0.wishlist() }
                .filter { Removals.shared.keeps($0.id) }
                .sorted { $0.addedAt > $1.addedAt }
            loaded = true
            error = nil
        } catch {
            if !loaded { self.error = APIError.message(error) }
        }
    }

    /// `cover`: the album's cover, when the caller has it (a Deezer result).
    func add(query: String, cover: String? = nil) async throws {
        let request = WishlistRequest(query: query, autoDownload: true, minQuality: .any, cover: cover)
        do {
            _ = try await app.api { try await $0.addToWishlist(request) }
            Haptics.success()
        } catch {
            Haptics.error()
            throw error
        }
        await refresh()
    }

    func add(_ requests: [WishlistRequest]) async throws -> Int {
        do {
            let added = try await app.api { try await $0.addToWishlist(requests) }
            Haptics.success()
            await refresh()
            return added
        } catch {
            Haptics.error()
            throw error
        }
    }

    func setPaused(_ item: WishlistItem, _ paused: Bool) async {
        do {
            let updated = try await app.api { try await $0.updateWishlist(item.id, WishlistUpdate(paused: paused)) }
            if let index = items.firstIndex(where: { $0.id == item.id }) { items[index] = updated }
        } catch {
            self.error = APIError.message(error)
        }
    }

    func remove(_ item: WishlistItem) async {
        let id = item.id
        let before = items
        await Removals.shared.run(
            "Couldn't remove", id: id,
            take: { items.removeAll { $0.id == id } },
            putBack: { items = before }
        ) {
            try await app.api { try await $0.removeFromWishlist(id) }
        }
        await refresh()
    }
}
