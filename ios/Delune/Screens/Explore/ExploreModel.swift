import Foundation
import Observation

/// Your Explore: the picks, what you've done with them, and the albums they come from. Shared, so
/// Explore, the album page and Profile's "Explore listens to" agree. Reloads on the `explore` topic.
@MainActor
@Observable
final class ExploreModel {
    @OnePerLaunch static var shared = ExploreModel()

    private(set) var explore: Explore?
    private(set) var loaded = false
    private(set) var error: String?
    /// The server is from before Explore (it answered 404).
    private(set) var outdated = false
    /// What happened to picks acted on here, before the server's next answer says so.
    private(set) var states: [String: PickState] = [:]
    /// Not for me, until Undo or the next build drops them.
    private(set) var dismissed: Set<String> = []
    /// A Get the library already has, waiting on "Download anyway", by pick.
    private var repeats: [String: RepeatDownload] = [:]

    private var app: AppModel { AppModel.shared }
    /// How this reaches the server; tests give it their own.
    @ObservationIgnored var server = ServerRoute.app

    var status: ExploreStatus { explore?.status ?? .building }
    var seeds: [Seed] { explore?.seeds ?? [] }
    /// Picks built from the library, not plays: "Because you have".
    var fromLibrary: Bool { explore?.fromLibrary == true }
    /// A build has finished at least once.
    var built: Bool { (explore?.generatedAt ?? 0) > 0 }
    var hero: Pick? { explore?.hero.flatMap { dismissed.contains($0.id) ? nil : $0 } }
    var rows: [ExploreRow] {
        (explore?.rows ?? []).compactMap { row in
            var row = row
            row.picks.removeAll { dismissed.contains($0.id) }
            return row.picks.isEmpty ? nil : row
        }
    }
    /// Out now: new albums from artists you follow or play.
    var newReleases: [Pick] { explore?.newReleases ?? [] }
    var concerts: [Concert] { explore?.concerts ?? [] }
    var concertCity: String? { explore?.concertCity }
    /// More shelves, strongest first, without albums said no to here.
    var shelves: [ExploreShelf] {
        (explore?.shelves ?? []).compactMap { shelf in
            var shelf = shelf
            shelf.items.removeAll { dismissed.contains($0.id) }
            return shelf.items.isEmpty ? nil : shelf
        }
    }
    var isEmpty: Bool { hero == nil && rows.isEmpty && newReleases.isEmpty && concerts.isEmpty && shelves.isEmpty }

    /// A row of picks by its route key, wherever pull to refresh moved it.
    func row(_ key: String) -> ExploreRow? { rows.first { $0.routeKey == key } }

    /// One "New releases" row: Explore's out-now picks first (Get best copy), then the followed
    /// artists' releases Explore didn't already have, out now before upcoming. Never one twice,
    /// never one the library has.
    nonisolated static func newReleases(picks: [Pick], radar: [RadarRelease], limit: Int = 15) -> [NewRelease] {
        var seen = Set<String>()
        var out: [NewRelease] = []
        for pick in picks where seen.insert(releaseKey(pick.artist, pick.album)).inserted {
            out.append(.pick(pick))
        }
        let fresh = radar.filter { !$0.inLibrary }
        for release in fresh.filter({ !$0.upcoming }) + fresh.filter(\.upcoming)
        where seen.insert(releaseKey(release.artist, release.title)).inserted {
            out.append(.radar(release))
        }
        return Array(out.prefix(limit))
    }

    /// The same album however it's written: case, accents and spacing aside.
    nonisolated static func releaseKey(_ artist: String, _ album: String) -> String {
        let fold = { (s: String) in
            s.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
                .split(whereSeparator: \.isWhitespace).joined(separator: " ")
        }
        return "\(fold(artist))\u{1F}\(fold(album))"
    }

    /// A pick by id, wherever it shows.
    func pick(_ id: String) -> Pick? {
        if let hero = explore?.hero, hero.id == id { return hero }
        if let release = newReleases.first(where: { $0.id == id }) { return release }
        if let found = explore?.rows.lazy.flatMap(\.picks).first(where: { $0.id == id }) { return found }
        return explore?.shelves?.lazy.flatMap(\.items).first { $0.id == id && !$0.inLibrary }?.pick
    }

    func state(of pick: Pick) -> PickState? { states[pick.id] ?? pick.state }
    func repeatDownload(for pick: Pick) -> RepeatDownload? { repeats[pick.id] }
    func clearRepeat(for pick: Pick) { repeats[pick.id] = nil }
    /// Why a Get best copy didn't go, until it's tried again.
    func problem(for pick: Pick) -> String? { Starts.shared.reason(Self.startID(pick.id)) }
    /// Get best copy on its way to the server.
    func isStarting(_ pick: Pick) -> Bool { Starts.shared.isStarting(Self.startID(pick.id)) }

    /// Where a pick's Get is kept in `Starts`.
    nonisolated static func startID(_ pickID: String) -> String { StartKey.id("pick", pickID) }

    /// The seeds a pick came from, in its own order, with their covers.
    func seeds(for pick: Pick) -> [Seed] {
        pick.because.compactMap { title in seeds.first { $0.album.caseInsensitiveCompare(title) == .orderedSame } }
    }

    func refresh() async {
        guard app.canExplore else { return }
        // Stale while it revalidates: the last Explore shows at once, the fresh one replaces it.
        if explore == nil, let cached = ExploreCache.load() {
            explore = cached
            loaded = true
        }
        do {
            let fresh = try await app.api { try await $0.explore() }
            explore = fresh
            ExploreCache.save(fresh)
            // The server now knows what it knows; local guesses give way.
            states = states.filter { id, _ in pickState(id, in: fresh) == nil }
            loaded = true
            outdated = false
            error = nil
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            if case .server(404, _, _) = failed {
                outdated = true
                loaded = true
                self.error = nil
                return
            }
            if !loaded { self.error = failed.localizedDescription }
        }
    }

    /// Pull to refresh: build the picks again. Too soon just stops the spinner.
    func rebuild() async {
        do {
            try await app.api { try await $0.refreshExplore() }
        } catch APIError.server(409, let code, _) {
            let status: ExploreStatus = code == "needs-sign-in" ? .needsSignIn : .needsPlays
            if explore == nil {
                explore = Explore(status: status, generatedAt: 0, hero: nil, rows: [], seeds: [])
            } else {
                explore?.status = status
            }
            return
        } catch {
            // 429 too soon, or offline: what's showing stays.
        }
        await refresh()
    }

    /// Get best copy, or Ask for it without download, and wait for the answer.
    func get(_ pick: Pick, again: Bool = false) async {
        _ = await begin(pick, again: again)?.value
    }

    /// Get best copy, or Ask for it, without waiting: the card says so at once, and goes back with
    /// the reason if the server says no. A confirm only when the library already has it at this
    /// quality (the server's 409 `in-library`). Nil when one is already on its way.
    @discardableResult
    func begin(_ pick: Pick, again: Bool = false) -> Task<Result<PickGot, APIError>, Never>? {
        let id = Self.startID(pick.id)
        guard !Starts.shared.isStarting(id) else { return nil }
        let pickID = pick.id
        let before = states[pickID]
        let shown: PickState = app.canHunt ? .getting : .requested
        let server = server
        return Starts.shared.run(id, show: { self.states[pickID] = shown }) {
            try await server.api { try await $0.getPick(pickID, again: again, hint: pick) }
        } done: { got in
            if let hunt = got.hunt {
                self.app.hunts.upsert(hunt)
                self.states[pickID] = .getting
            } else if got.request != nil {
                self.states[pickID] = .requested
                if server.isApp { Task { await RequestsModel.shared.refresh() } }
            }
        } failed: { error in
            self.states[pickID] = before
            guard error.code == "in-library", !again else { return }
            // A question, not a failure.
            Starts.shared.clear(id)
            Task {
                let holding = await self.app.holding(artist: pick.artist, album: pick.album, context: nil)
                self.repeats[pickID] = RepeatDownload(album: pick.album, fact: LibraryCopy.fact(holding)) {
                    _ = self.begin(pick, again: true)
                }
            }
        }
    }

    /// Not for me. The card leaves at once; `undismiss` brings it back.
    func dismiss(_ pick: Pick) async {
        dismissed.insert(pick.id)
        Haptics.impact()
        try? await app.api { try await $0.dismissPick(pick.id, hint: pick) }
    }

    func undismiss(_ pick: Pick) async {
        dismissed.remove(pick.id)
        try? await app.api { try await $0.undismissPick(pick.id) }
    }

    /// Leave one of your albums out of your picks, or put it back.
    func setSeed(_ seed: Seed, leftOut: Bool) async {
        guard let index = explore?.seeds.firstIndex(where: { $0.key == seed.key }) else { return }
        explore?.seeds[index].leftOut = leftOut
        if let saved = try? await app.api({ try await $0.setSeed(seed.key, leftOut: leftOut) }),
           let index = explore?.seeds.firstIndex(where: { $0.key == saved.key }) {
            explore?.seeds[index] = saved
        } else {
            await refresh()
        }
    }

    func reset() {
        ExploreCache.clear()
        explore = nil
        loaded = false
        error = nil
        outdated = false
        states = [:]
        dismissed = []
        repeats = [:]
    }

    private func pickState(_ id: String, in explore: Explore) -> PickState? {
        if let hero = explore.hero, hero.id == id { return hero.state }
        if let release = explore.newReleases?.first(where: { $0.id == id }) { return release.state }
        return explore.rows.lazy.flatMap(\.picks).first { $0.id == id }?.state
    }
}

/// One card in Explore's "New releases": a pick, or a followed artist's release.
enum NewRelease: Identifiable, Equatable, Sendable {
    case pick(Pick)
    case radar(RadarRelease)

    var id: String {
        switch self {
        case .pick(let pick): "pick-\(pick.id)"
        case .radar(let release): "radar-\(release.id)"
        }
    }
}

extension ExploreRow {
    /// What a row's own page is found by: its seed for a "because" row, else its kind. Never its
    /// place in the feed, which a pull to refresh can change.
    var routeKey: String {
        if let seed { return "because:\(seed.key)" }
        return kind.rawValue
    }
}

/// The last Explore this phone was sent, per account, so the next launch opens on it instead of a
/// spinner. Only picks and covers; it goes when the account signs out. Off in demo mode, where
/// each screenshot brings its own.
enum ExploreCache {
    private static var folder: URL? {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("explore", isDirectory: true)
    }

    private static var file: URL? {
        guard !DemoMode.isOn, let user = Store.username, let folder else { return nil }
        let name = user.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "me"
        return folder.appendingPathComponent("\(name).json")
    }

    static func load() -> Explore? {
        guard let file, let data = try? Data(contentsOf: file) else { return nil }
        return try? APIClient.decoder.decode(Explore.self, from: data)
    }

    static func save(_ explore: Explore) {
        guard let file, let folder else { return }
        Task.detached(priority: .utility) {
            guard let data = try? APIClient.encoder.encode(explore) else { return }
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? data.write(to: file, options: [.atomic, .completeFileProtection])
        }
    }

    static func clear() {
        guard let folder else { return }
        try? FileManager.default.removeItem(at: folder)
    }
}
