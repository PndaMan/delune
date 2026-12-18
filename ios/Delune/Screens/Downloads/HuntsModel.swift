import Foundation
import Observation

/// Album hunts: delune finds the best complete copy of an album, downloads it, checks every
/// track and moves on to another copy when one fails (web: lib/hunts.ts).
@MainActor
@Observable
final class HuntsModel {
    private(set) var hunts: [Hunt] = []
    private(set) var loaded = false
    var error: String? = nil

    @ObservationIgnored private var refreshing = false

    /// The server takes this many albums per batch.
    static let batchSize = 200

    private var app: AppModel { AppModel.shared }

    /// Still going: ones waiting on a pick first, then newest.
    var active: [Hunt] {
        hunts.filter(\.isActive).sorted { a, b in
            let pickA = a.status == .needsPick, pickB = b.status == .needsPick
            if pickA != pickB { return pickA }
            return a.createdAt > b.createdAt
        }
    }

    func reset() {
        hunts = []
        loaded = false
        error = nil
    }

    func refresh() async {
        guard !refreshing else { return }
        refreshing = true
        defer { refreshing = false }
        do {
            hunts = try await app.api { try await $0.hunts() }.filter { Removals.shared.keeps($0.id) }
            loaded = true
            error = nil
        } catch {
            if !loaded { self.error = APIError.message(error) }
        }
    }

    func hunt(id: String) -> Hunt? { hunts.first { $0.id == id } }

    /// The hunt going for this album, matched without regard to case (as the server does).
    func hunt(artist: String, album: String) -> Hunt? {
        Self.find(in: hunts, artist: artist, album: album)
    }

    nonisolated static func find(in hunts: [Hunt], artist: String, album: String) -> Hunt? {
        let (a, t) = (key(artist), key(album))
        return hunts.first { $0.isActive && key($0.artist) == a && key($0.album) == t }
    }

    nonisolated private static func key(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    // MARK: Actions

    @discardableResult
    func start(_ request: HuntRequest) async throws -> Hunt {
        do {
            let hunt = try await app.api { try await $0.startHunt(request) }
            upsert(hunt)
            Haptics.success()
            Task { await PushManager.shared.askAfterFirstDownload() }
            return hunt
        } catch {
            Haptics.error()
            throw error
        }
    }

    /// Many albums at once, a batch of 200 at a time.
    func startMany(_ requests: [HuntRequest]) async throws -> HuntBatch {
        var total = HuntBatch(started: 0, already: 0)
        do {
            for offset in stride(from: 0, to: requests.count, by: Self.batchSize) {
                let part = Array(requests[offset..<min(offset + Self.batchSize, requests.count)])
                let batch = try await app.api { try await $0.startHunts(part) }
                total.started += batch.started
                total.already += batch.already
                total.inLibrary = (total.inLibrary ?? 0) + (batch.inLibrary ?? 0)
            }
            Haptics.success()
            Task { await PushManager.shared.askAfterFirstDownload() }
        } catch {
            Haptics.error()
            await refresh()
            throw error
        }
        await refresh()
        return total
    }

    func pick(_ option: HuntOption, for hunt: Hunt) async throws {
        let (id, candidate) = (hunt.id, option.candidate.id)
        do {
            let updated = try await app.api { try await $0.pickCopy(id, candidateID: candidate) }
            upsert(updated)
            Haptics.success()
        } catch {
            Haptics.error()
            await refresh()
            throw error
        }
        await app.downloads.refresh()
    }

    /// Get the free copy on offer. It goes through the album check to Review.
    func getFree(_ hunt: Hunt) async throws {
        let id = hunt.id
        do {
            let updated = try await app.api { try await $0.getFree(id) }
            upsert(updated)
            Haptics.success()
        } catch {
            Haptics.error()
            await refresh()
            throw error
        }
        await app.downloads.refresh()
    }

    /// Not now: that source isn't offered again; the hunt keeps watching Soulseek.
    func declineFree(_ hunt: Hunt) async throws {
        let id = hunt.id
        do {
            let updated = try await app.api { try await $0.declineFree(id) }
            upsert(updated)
        } catch {
            Haptics.error()
            await refresh()
            throw error
        }
    }

    func retry(_ hunt: Hunt) async throws {
        let id = hunt.id
        do {
            let updated = try await app.api { try await $0.retryHunt(id) }
            upsert(updated)
        } catch {
            Haptics.error()
            await refresh()
            throw error
        }
    }

    /// Stops getting it. A copy downloading for it is thrown away, so ask first when there is one
    /// (`needsConfirmToStop`).
    func stop(_ hunt: Hunt) async {
        let id = hunt.id
        let before = hunts
        await Removals.shared.run(
            "Couldn't stop it", id: id,
            take: { hunts.removeAll { $0.id == id } },
            putBack: { hunts = before }
        ) {
            try await app.api { try await $0.stopHunt(id) }
        }
        await refresh()
        await app.downloads.refresh()
    }

    /// From the hunt's sheet: let it close first, so the row is seen going.
    func stopAfterTransition(_ hunt: Hunt) {
        Task {
            try? await Task.sleep(for: Removals.afterTransition)
            await stop(hunt)
        }
    }

    func upsert(_ hunt: Hunt) {
        if let index = hunts.firstIndex(where: { $0.id == hunt.id }) {
            hunts[index] = hunt
        } else {
            hunts.insert(hunt, at: 0)
        }
    }
}

extension AttemptOutcome {
    /// How a copy went, in a few words.
    var label: String {
        switch self {
        case .running: "Trying it now"
        case .failed: "Didn't download"
        case .stalled: "Stalled"
        case .faulty: "Not the whole album"
        case .ready: "Went to Review"
        case .unknown: ""
        }
    }
}
