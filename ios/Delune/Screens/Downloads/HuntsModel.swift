import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Album hunts: delune finds the best complete copy of an album, downloads it, checks every
/// track and moves on to another copy when one fails (web: lib/hunts.ts).
@MainActor
@Observable
final class HuntsModel {
    private(set) var hunts: [Hunt] = []
    private(set) var loaded = false
    var error: String? = nil

    @ObservationIgnored private var refreshing = false
    /// How this reaches the server; tests give it their own.
    @ObservationIgnored var server = ServerRoute.app
    /// What each placeholder asked for, so Retry can send it again.
    @ObservationIgnored private var asked: [String: HuntRequest] = [:]
    /// The status a hunt had when a change to it didn't go. Its reason shows until this changes.
    @ObservationIgnored private var failedAt: [String: HuntStatus] = [:]
    /// Placeholders stopped before the server answered.
    @ObservationIgnored private var stopped: Set<String> = []
    /// Placeholders from Upgrade, so Retry upgrades again rather than starting a plain hunt.
    @ObservationIgnored private var upgrading: [String: UpgradeAlbum] = [:]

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
        asked = [:]
        failedAt = [:]
        stopped = []
        upgrading = [:]
        sending = nil
    }

    func refresh() async {
        guard !refreshing else { return }
        refreshing = true
        defer { refreshing = false }
        do {
            let fresh = try await server.api { try await $0.hunts() }.filter { Removals.shared.keeps($0.id) }
            hunts = merged(fresh)
            loaded = true
            error = nil
        } catch {
            if !loaded { self.error = APIError.message(error) }
        }
    }

    /// The server's list, with what this phone knows and it doesn't yet: placeholders still
    /// starting or that didn't start, hunts changed here whose answer hasn't come, and the reason
    /// on one whose change didn't go (until the server moves it on).
    private func merged(_ fresh: [Hunt]) -> [Hunt] {
        let starts = Starts.shared
        let waiting = hunts.filter { hunt in
            hunt.isPlaceholder && (starts.isStarting(hunt.id) || hunt.didntStart)
                && Self.find(in: fresh.filter { !$0.isPlaceholder }, artist: hunt.artist, album: hunt.album) == nil
        }
        let server = fresh.map { hunt -> Hunt in
            if starts.isStarting(hunt.id), let shown = self.hunt(id: hunt.id) { return shown }
            guard let why = starts.reason(hunt.id) else { return hunt }
            guard failedAt[hunt.id] == hunt.status else {
                // It moved on since: the reason is old news.
                failedAt[hunt.id] = nil
                starts.clear(hunt.id)
                return hunt
            }
            var marked = hunt
            marked.reason = why
            marked.message = why
            return marked
        }
        return waiting + server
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

    /// A hunt for this album that ended with it in the library.
    func finished(artist: String, album: String) -> Bool {
        Self.finished(in: hunts, artist: artist, album: album)
    }

    nonisolated static func finished(in hunts: [Hunt], artist: String, album: String) -> Bool {
        let (a, t) = (key(artist), key(album))
        return hunts.contains { $0.status == .done && key($0.artist) == a && key($0.album) == t }
    }

    nonisolated private static func key(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    // MARK: Actions

    /// Shows the album as starting at once, then waits for the server, so a caller still hears
    /// the 409 `in-library` question (the placeholder goes, nothing failed) or why it didn't go
    /// (the placeholder stays, marked). `begin` is the same without the wait.
    @discardableResult
    func start(_ request: HuntRequest) async throws -> Hunt {
        try await launch(request, asking: true).task.value.get()
    }

    /// Get best copy without waiting: the placeholder is returned at once. A refusal, `in-library`
    /// included, stays on it with the reason; Retry sends it again (with `again` after `in-library`).
    @discardableResult
    func begin(_ request: HuntRequest) -> Hunt {
        launch(request, asking: false).placeholder
    }

    private func launch(
        _ request: HuntRequest, asking: Bool
    ) -> (placeholder: Hunt, task: Task<Result<Hunt, APIError>, Never>) {
        let placeholder = Hunt.placeholder(for: request, by: app.me?.username ?? "")
        let id = placeholder.id
        asked[id] = request
        let server = server
        let task = Starts.shared.run(id, show: { self.place(placeholder) }) {
            try await server.api { try await $0.startHunt(request) }
        } done: { hunt in
            self.asked[id] = nil
            if self.stopped.remove(id) != nil {
                // Stopped while it was starting: stop the real one too.
                Task { try? await server.api { try await $0.stopHunt(hunt.id) } }
                return
            }
            self.hunts.removeAll { $0.id == id }
            self.upsert(hunt)
            if server.isApp { Task { await PushManager.shared.askAfterFirstDownload() } }
        } failed: { error in
            if self.stopped.remove(id) != nil { return }
            if asking, !request.again, error.code == "in-library" {
                // A question for the caller, not a failure.
                self.hunts.removeAll { $0.id == id }
                self.asked[id] = nil
                Starts.shared.clear(id)
                return
            }
            if error.code == "in-library" { self.asked[id]?.again = true }
            self.markDidntStart(id, Starts.reason(error))
        }
        return (placeholder, task)
    }

    /// Many albums at once. Each shows as starting straight away; they go to the server a batch
    /// of 200 at a time in the background, and this returns before the first is sent. One that
    /// didn't go stays with its reason; the rest give way to the server's hunts.
    @discardableResult
    func startMany(_ requests: [HuntRequest]) async throws -> HuntBatch {
        let me = app.me?.username ?? ""
        var placeholders: [Hunt] = []
        var already = 0
        for request in requests {
            let placeholder = Hunt.placeholder(for: request, by: me)
            if let going = hunt(artist: request.artist, album: request.album), !going.didntStart {
                already += 1
            } else if !placeholders.contains(where: { $0.id == placeholder.id }) {
                placeholders.append(placeholder)
                asked[placeholder.id] = request
            }
        }
        let ids = Set(placeholders.map(\.id))
        Starts.shared.begin(Array(ids))
        withAnimation(.smooth) { for placeholder in placeholders.reversed() { place(placeholder) } }
        Haptics.impact()

        let server = server
        sending = Task {
            var failed = false
            for offset in stride(from: 0, to: requests.count, by: Self.batchSize) {
                let part = Array(requests[offset..<min(offset + Self.batchSize, requests.count)])
                let partIDs = Array(Set(part.map { StartKey.id($0.artist, $0.album) }).intersection(ids))
                do {
                    _ = try await server.api { try await $0.startHunts(part) }
                    Starts.shared.finish(partIDs)
                    for id in partIDs { self.asked[id] = nil }
                } catch {
                    let error = APIError.from(error)
                    failed = true
                    Starts.shared.finish(partIDs, error)
                    withAnimation(.smooth) {
                        for id in partIDs { self.markDidntStart(id, Starts.reason(error)) }
                    }
                }
            }
            if failed {
                Haptics.error()
            } else if server.isApp {
                Task { await PushManager.shared.askAfterFirstDownload() }
            }
            await self.refresh()
        }
        return HuntBatch(started: requests.count - already, already: already)
    }

    /// The last `startMany`'s batches, for tests and anything that wants to wait for them.
    @ObservationIgnored private(set) var sending: Task<Void, Never>?

    /// Get this copy. The hunt shows as downloading at once; if the server says no it goes back
    /// with the reason.
    func pick(_ option: HuntOption, for hunt: Hunt) async throws {
        let (id, candidate) = (hunt.id, option.candidate.id)
        let server = server
        change(hunt, to: { $0.status = .downloading }) {
            try await server.api { try await $0.pickCopy(id, candidateID: candidate) }
        }
    }

    /// Get the free copy on offer. It goes through the album check to Review.
    func getFree(_ hunt: Hunt) async throws {
        let id = hunt.id
        let server = server
        change(hunt, to: { $0.status = .downloading; $0.freeOffer = nil }) {
            try await server.api { try await $0.getFree(id) }
        }
    }

    /// Not now: that source isn't offered again; the hunt keeps watching Soulseek. The offer goes
    /// at once; if the server says no it comes back with the reason.
    func declineFree(_ hunt: Hunt) async throws {
        let id = hunt.id
        let server = server
        change(hunt, to: { $0.freeOffer = nil }) {
            try await server.api { try await $0.declineFree(id) }
        }
    }

    /// Upgrade a library album: it shows at once as a hunt looking for a better copy (web: watch.ts
    /// useUpgrade). A refusal stays on the placeholder with the reason; Retry upgrades again.
    @discardableResult
    func upgrade(_ album: UpgradeAlbum) -> Hunt {
        let placeholder = Hunt.placeholder(for: Self.upgradeRequest(album), by: app.me?.username ?? "")
        let id = placeholder.id
        let albumID = album.id
        upgrading[id] = album
        let server = server
        Starts.shared.run(id, show: { self.place(placeholder) }) {
            try await server.api { try await $0.upgrade(albumID) }
        } done: { hunt in
            self.upgrading[id] = nil
            if self.stopped.remove(id) != nil {
                Task { try? await server.api { try await $0.stopHunt(hunt.id) } }
                return
            }
            self.hunts.removeAll { $0.id == id }
            self.upsert(hunt)
        } failed: { error in
            if self.stopped.remove(id) != nil { return }
            self.markDidntStart(id, Starts.reason(error))
        }
        return placeholder
    }

    /// Where Upgrade all's own start is kept, for its button.
    static let upgradeAllID = StartKey.id("upgrade-all")

    /// The next twenty upgrades: each of `albums` shows as looking at once (web: useUpgradeAll).
    /// If the server says no they all show the reason; otherwise the server's hunts take over.
    func upgradeAll(_ albums: [UpgradeAlbum]) {
        let me = app.me?.username ?? ""
        var placeholders: [Hunt] = []
        for album in albums where hunt(artist: album.artist, album: album.title).map(\.didntStart) ?? true {
            let placeholder = Hunt.placeholder(for: Self.upgradeRequest(album), by: me)
            guard !placeholders.contains(where: { $0.id == placeholder.id }) else { continue }
            placeholders.append(placeholder)
            upgrading[placeholder.id] = album
        }
        let ids = placeholders.map(\.id)
        Starts.shared.begin(ids)
        let server = server
        Starts.shared.run(Self.upgradeAllID, show: {
            for placeholder in placeholders.reversed() { self.place(placeholder) }
        }) {
            try await server.api { try await $0.upgradeAll() }
        } done: { _ in
            Starts.shared.finish(ids)
            for id in ids { self.upgrading[id] = nil }
            Task { await self.refresh() }
        } failed: { error in
            Starts.shared.finish(ids, error)
            for id in ids { self.markDidntStart(id, Starts.reason(error)) }
        }
    }

    nonisolated static func upgradeRequest(_ album: UpgradeAlbum) -> HuntRequest {
        HuntRequest(artist: album.artist, album: album.title, year: album.year, cover: album.cover,
                    minQuality: album.target, again: true)
    }

    /// "Fetch with <downloader>": the server's outside downloader gets the album now, through its
    /// hunt, so the hunt says where it is and what it gets waits in Review. An album with no hunt
    /// yet starts one `via: external`; a waiting hunt hands over and keeps its picks.
    func fetchWith(artist: String, album: String, year: Int? = nil, cover: String? = nil, joins: TargetAlbum? = nil) {
        if let hunt = hunt(artist: artist, album: album), !hunt.isPlaceholder {
            let id = hunt.id
            let server = server
            change(hunt, to: { $0.status = .downloading; $0.fallbackTried = true }) {
                try await server.api { try await $0.fetchExternal(id) }
            }
            return
        }
        var request = HuntRequest(artist: artist, album: album, year: year, cover: cover, minQuality: .lossless)
        request.external = true
        request.targetAlbum = joins
        begin(request)
    }

    /// "Fetch with Deezer": the integration fetches it now, at once on screen; a refusal puts the
    /// hunt back with the reason (web: integrations.ts useFetchWithIntegration).
    func fetchWithIntegration(_ hunt: Hunt, provider: String) async throws {
        let id = hunt.id
        let server = server
        change(hunt, to: { $0.status = .downloading }) {
            try await server.api { try await $0.fetchHuntWith(id, provider: provider) }
        }
    }

    /// Look again. A placeholder that didn't start is started again.
    func retry(_ hunt: Hunt) async throws {
        if let album = upgrading[hunt.id], hunt.isPlaceholder {
            upgrade(album)
            return
        }
        if hunt.isPlaceholder {
            begin(asked[hunt.id] ?? HuntRequest(artist: hunt.artist, album: hunt.album, year: hunt.year,
                                                cover: hunt.cover, minQuality: hunt.minQuality,
                                                playlist: hunt.playlist))
            return
        }
        let id = hunt.id
        let server = server
        change(hunt, to: { $0.status = .searching }) {
            try await server.api { try await $0.retryHunt(id) }
        }
    }

    /// Shows `hunt` changed at once, sends the change, then takes the server's version; if the
    /// server says no, the hunt goes back as it was with the reason as its message.
    @discardableResult
    private func change(
        _ hunt: Hunt, to shown: (inout Hunt) -> Void,
        _ call: @escaping @MainActor @Sendable () async throws -> Hunt
    ) -> Task<Result<Hunt, APIError>, Never> {
        let id = hunt.id
        let before = self.hunt(id: id) ?? hunt
        var changed = before
        shown(&changed)
        changed.reason = nil
        failedAt[id] = nil
        let server = server
        return Starts.shared.run(id, show: { self.upsert(changed) }, call) { updated in
            self.upsert(updated)
            if server.isApp { Task { await self.app.downloads.refresh() } }
        } failed: { error in
            var back = before
            back.reason = Starts.reason(error)
            back.message = back.reason
            self.failedAt[id] = back.status
            self.upsert(back)
        }
    }

    /// Stops getting it now (a copy downloading for it is thrown away); screens use `stopWithUndo`.
    /// A placeholder only goes from this phone (and stops the real hunt if the server makes it
    /// after all).
    func stop(_ hunt: Hunt) async {
        let id = hunt.id
        if hunt.isPlaceholder {
            withAnimation(.smooth) { hunts.removeAll { $0.id == id } }
            Starts.shared.clear(id)
            if Starts.shared.isStarting(id) { stopped.insert(id) } else { asked[id] = nil; upgrading[id] = nil }
            return
        }
        let before = hunts
        await Removals.shared.run(
            "Couldn't stop it", id: id,
            take: { hunts.removeAll { $0.id == id } },
            putBack: { hunts = before }
        ) {
            try await server.api { try await $0.stopHunt(id) }
        }
        await refresh()
        await app.downloads.refresh()
    }

    /// Stops getting it at once with Undo, so nothing asks first: the server (which throws away a
    /// copy downloading for it) hears only when the toast goes.
    func stopWithUndo(_ hunt: Hunt) {
        if hunt.isPlaceholder {
            Task { await stop(hunt) }
            return
        }
        let id = hunt.id
        let before = hunts
        Removals.shared.runWithUndo(
            "Stopped", id: id,
            take: { hunts.removeAll { $0.id == id } },
            putBack: { [weak self] in
                guard let self, !self.hunts.contains(where: { $0.id == id }),
                      let old = before.first(where: { $0.id == id }) else { return }
                self.hunts.insert(old, at: min(before.firstIndex { $0.id == id } ?? 0, self.hunts.count))
            },
            { [weak self] in
                guard let self else { return }
                try await self.server.api { try await $0.stopHunt(id) }
            },
            then: { [weak self] in
                await self?.refresh()
                await self?.app.downloads.refresh()
            }
        )
    }

    func upsert(_ hunt: Hunt) {
        if let index = hunts.firstIndex(where: { $0.id == hunt.id }) {
            hunts[index] = hunt
        } else {
            hunts.insert(hunt, at: 0)
        }
    }

    /// A placeholder goes first, replacing one for the same album that didn't start.
    private func place(_ placeholder: Hunt) {
        hunts.removeAll { $0.id == placeholder.id }
        hunts.insert(placeholder, at: 0)
    }

    private func markDidntStart(_ id: String, _ reason: String) {
        guard let index = hunts.firstIndex(where: { $0.id == id }) else { return }
        hunts[index].status = .cancelled
        hunts[index].reason = reason
        hunts[index].message = reason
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
