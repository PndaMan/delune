import Foundation
#if canImport(WidgetKit)
    import UIKit
    import WidgetKit

/// Writes what the widgets show (`WidgetSnapshot`) into the App Group whenever the app's data
/// changes, with small JPEG covers, and asks WidgetKit to redraw. The widgets never call the server,
/// so no token ever leaves the app. Signing out clears it all.
///
/// To feed a new widget: fill its part of the snapshot in `build()`.
@MainActor
final class WidgetPublisher {
    @OnePerLaunch static var shared = WidgetPublisher()

    private let store: SnapshotStore?
    private var pending: Task<Void, Never>?
    private var recent: [RecentAlbum] = []
    private var recentLoadedAt: Date?
    /// Followed artists' releases and the upgrades count, asked for at most every half hour.
    private var radar: [RadarRelease] = []
    private var upgrades: Int?
    private var watchLoadedAt: Date?
    private var last: WidgetSnapshot?

    init(store: SnapshotStore? = DemoMode.isOn ? nil : SnapshotStore.shared) {
        self.store = store
    }

    /// A live topic arrived (or everything refreshed): publish shortly, once for a burst of changes.
    /// Download progress waits longer, so a running download redraws every few seconds, not constantly.
    func changed(_ topic: String) {
        if topic == "downloads" || topic == "all" { recentLoadedAt = nil }
        schedule(after: topic == "progress" ? .seconds(6) : .seconds(1.5))
    }

    /// Going to the background: publish what's here now.
    func publishNow() {
        pending?.cancel()
        pending = nil
        schedule(after: .zero)
    }

    /// The widgets' Refresh (`RefreshWidgetsIntent`), maybe with the app just woken in the
    /// background: ask the server for everything the widgets show, then publish and redraw.
    func refreshNow() async {
        let app = AppModel.shared
        guard store != nil, app.phase == .ready else { return }
        if app.me == nil { await app.refreshSession() }
        async let downloads: Void = app.downloads.refresh()
        async let explore: Void = ExploreModel.shared.refresh()
        _ = await (downloads, explore)
        recentLoadedAt = nil
        watchLoadedAt = nil
        pending?.cancel()
        pending = nil
        await publish(force: true)
    }

    /// Signed out or switched servers: the widgets forget everything.
    func clear() {
        pending?.cancel()
        pending = nil
        recent = []
        recentLoadedAt = nil
        radar = []
        upgrades = nil
        watchLoadedAt = nil
        last = nil
        guard let store else { return }
        store.clear()
        try? store.write(.signedOut)
        WidgetCenter.shared.reloadAllTimelines()
    }

    private func schedule(after delay: Duration) {
        guard store != nil, pending == nil else { return }
        pending = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard let self, !Task.isCancelled else { return }
            await self.publish()
            self.pending = nil
        }
    }

    /// `force`: redraw even if nothing changed, as after a tap on Refresh.
    private func publish(force: Bool = false) async {
        guard let store else { return }
        var images: [String: Data] = [:]
        let snapshot = await build(store: store, images: &images)
        // Only the time changed: nothing to redraw.
        var unchanged = snapshot
        unchanged.updatedAt = last?.updatedAt ?? snapshot.updatedAt
        if unchanged == last, images.isEmpty, !force { return }
        do {
            try store.write(snapshot, images: images)
            last = snapshot
            for kind in WidgetKind.fed { WidgetCenter.shared.reloadTimelines(ofKind: kind) }
        } catch {
            // A full disk or no container: the widgets keep the last snapshot.
        }
    }

    /// The snapshot from the app's live models, fetching any covers the store doesn't have yet.
    private func build(store: SnapshotStore, images: inout [String: Data]) async -> WidgetSnapshot {
        let app = AppModel.shared
        guard app.phase == .ready, let client = app.client else { return .signedOut }

        var snapshot = WidgetSnapshot(updatedAt: Date(), signedIn: true, accent: WidgetTone(Palette.current.brand))

        // Downloads (kept from last time until the app has loaded its own).
        if app.downloads.loaded {
            // Only what this person may import, as on the tab's badge.
            snapshot.readyToCheck = app.downloads.readyForReview.filter { app.me?.mayImport($0) ?? false }.count
            for job in app.downloads.active.filter(\.isRunning).prefix(4) {
                let album = Format.albumName(job.title)
                let address = await coverAddress(artist: job.parent, album: album)
                var item = WidgetDownload(job: job)
                item.image = await image(address, maxPixels: 420, client: client, store: store, into: &images)
                snapshot.downloads.append(item)
            }
        } else if let last {
            snapshot.downloads = last.downloads
            snapshot.readyToCheck = last.readyToCheck
        }

        // Explore's pick.
        if app.canExplore, let pick = ExploreModel.shared.hero {
            var album = WidgetAlbum(pick: pick)
            album.image = await image(pick.cover, maxPixels: 700, client: client, store: store, into: &images)
            snapshot.pick = album
        } else if !ExploreModel.shared.loaded {
            snapshot.pick = last?.pick
        }

        // Recently added: asked for again after imports, else every ten minutes.
        if recentLoadedAt.map({ Date().timeIntervalSince($0) > 600 }) ?? true {
            if let fresh = try? await app.api({ try await $0.recentlyAdded() }) {
                recent = fresh
                recentLoadedAt = Date()
            }
        }
        for added in recent.prefix(4) {
            var album = WidgetAlbum(recent: added)
            album.image = await image(added.cover, maxPixels: 300, client: client, store: store, into: &images)
            snapshot.recent.append(album)
        }

        // Followed artists' releases (as on Search's radar) and the upgrades count (approvers only,
        // as on Library › Upgrades). Kept from last time when the server doesn't answer.
        let canSearch = app.permissions?.search ?? false
        // Asked once who this is: before that, what they may see isn't known.
        if app.me != nil, watchLoadedAt.map({ Date().timeIntervalSince($0) > 30 * 60 }) ?? true {
            watchLoadedAt = Date()
            if canSearch, let fresh = try? await app.api({ try await $0.radar() }) {
                radar = fresh
                await FollowsModel.shared.refreshIfStale()
            }
            if !app.canApprove {
                upgrades = nil
            } else if let fresh = try? await app.api({ try await $0.upgrades() }) {
                upgrades = fresh.albums.count
            }
        }
        if canSearch {
            let now = Date()
            if let lead = Self.followedNew(radar, now: now) {
                var album = WidgetAlbum(release: lead)
                album.image = await image(lead.cover, maxPixels: 500, client: client, store: store, into: &images)
                let picture = FollowsModel.shared.artist(lead.artist)?.picture
                album.artistImage = await image(picture, maxPixels: 160, client: client, store: store, into: &images)
                snapshot.followedNew = album
            }
            for release in Self.outThisWeek(radar, now: now) {
                var album = WidgetAlbum(release: release)
                album.image = await image(release.cover, maxPixels: 300, client: client, store: store, into: &images)
                snapshot.outThisWeek.append(album)
            }
        }
        snapshot.upgrades = app.canApprove ? upgrades : nil
        return snapshot
    }

    private func coverAddress(artist: String?, album: String) async -> String? {
        let app = AppModel.shared
        let artwork = await ArtworkCache.shared.lookup(artist: artist, album: album, context: nil) {
            do {
                return .some(try await app.api { try await $0.artwork(artist: artist, album: album, context: nil) })
            } catch {
                return nil
            }
        }
        return artwork?.thumb
    }

    /// The store's key for a cover, fetching and saving it first if it's new.
    private func image(
        _ address: String?, maxPixels: CGFloat, client: any DeluneAPI, store: SnapshotStore, into images: inout [String: Data]
    ) async -> String? {
        guard let address, let url = client.resolve(address) else { return nil }
        let key = SnapshotStore.key(for: "\(address)@\(Int(maxPixels))")
        if store.hasImage(key) || images[key] != nil { return key }
        guard let picture = await ImageLoader.shared.image(url, client: client, maxPixels: maxPixels),
              let data = picture.jpegData(compressionQuality: 0.82) else { return nil }
        images[key] = data
        return key
    }
}
#endif

// MARK: - Choosing releases

extension WidgetPublisher {
    /// The release "New from" leads with: the newest one out that the library doesn't have, else
    /// the soonest coming.
    nonisolated static func followedNew(_ radar: [RadarRelease], now: Date) -> RadarRelease? {
        let fresh = radar.filter { !$0.inLibrary && releaseDay($0.releaseDate) != nil }
        let out = fresh.filter { release in !release.upcoming && releaseDay(release.releaseDate).map { $0 <= now } == true }
        if let newest = out.max(by: { $0.releaseDate < $1.releaseDate }) { return newest }
        return fresh.filter(\.upcoming).min { $0.releaseDate < $1.releaseDate }
    }

    /// Up to four releases out in the last seven days that the library doesn't have, newest first.
    nonisolated static func outThisWeek(_ radar: [RadarRelease], now: Date) -> [RadarRelease] {
        let week = radar.filter { release in
            guard !release.inLibrary, !release.upcoming, let day = releaseDay(release.releaseDate) else { return false }
            return day <= now && now.timeIntervalSince(day) < WidgetSnapshot.weekLong
        }
        return Array(week.sorted { $0.releaseDate > $1.releaseDate }.prefix(4))
    }

    /// `2026-12-24` as the start of that day, here.
    nonisolated static func releaseDay(_ iso: String) -> Date? {
        let parts = iso.prefix(10).split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return Calendar.current.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2]))
    }
}

// MARK: - From the app's models

extension WidgetTone {
    init(_ tone: Tone) {
        self.init(light: tone.light, dark: tone.dark)
    }
}

extension WidgetDownload {
    init(job: DownloadJob) {
        let audio = job.files.filter { JobDescription.isAudio($0.name) }
        self.init(
            id: job.id, title: Format.albumName(job.title), artist: job.parent,
            status: job.status == .downloading ? .downloading : .queued, progress: job.progress,
            filesDone: audio.filter { $0.status == .done }.count, filesTotal: audio.count, image: nil)
    }
}

extension WidgetAlbum {
    init(pick: Pick) {
        self.init(id: pick.id, title: pick.album, artist: pick.artist, year: pick.year, image: nil,
                  link: DeluneLink.pick(pick.id))
    }

    init(release: RadarRelease) {
        self.init(id: "radar-\(release.id)", title: release.title, artist: release.artist,
                  year: Int(release.releaseDate.prefix(4)), image: nil,
                  link: DeluneLink.album(artist: release.artist, title: release.title),
                  released: WidgetPublisher.releaseDay(release.releaseDate))
    }

    init(recent: RecentAlbum) {
        self.init(id: recent.id, title: recent.title, artist: recent.artist, year: recent.year, image: nil,
                  link: DeluneLink.album(artist: recent.artist, title: recent.title))
    }
}
