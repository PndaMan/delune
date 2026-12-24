import Foundation
import Observation

/// An album or artist someone opened, for Search's Recent row.
struct OpenedItem: Codable, Sendable, Hashable, Identifiable {
    enum Kind: String, Codable, Sendable { case album, artist }

    var kind: Kind
    /// The album's title, or the artist's name.
    var title: String
    /// Who made the album; the name again for an artist.
    var artist: String
    var cover: String?

    var id: String { "\(kind.rawValue)\u{1F}\(artist.lowercased())\u{1F}\(title.lowercased())" }

    static func album(_ title: String, artist: String, cover: String?) -> OpenedItem {
        OpenedItem(kind: .album, title: title, artist: artist, cover: cover)
    }

    static func artist(_ name: String, picture: String?) -> OpenedItem {
        OpenedItem(kind: .artist, title: name, artist: name, cover: picture)
    }
}

/// Albums and artists opened lately, newest first, kept on this phone per person.
@MainActor
@Observable
final class RecentlyOpened {
    @OnePerLaunch static var shared = RecentlyOpened()
    nonisolated static let limit = 12

    private(set) var items: [OpenedItem] = []
    @ObservationIgnored private var loadedFor: String?

    private var app: AppModel { AppModel.shared }
    private var key: String { "delune.recently-opened.\(app.me?.username ?? "")" }

    /// Reads this person's list if it isn't the one loaded (sign-in changes who that is).
    func load() {
        guard loadedFor != key else { return }
        loadedFor = key
        if DemoMode.isOn {
            items = Self.demo
            return
        }
        guard let data = UserDefaults.standard.data(forKey: key),
              let saved = try? JSONDecoder().decode([OpenedItem].self, from: data) else {
            items = []
            return
        }
        items = saved
    }

    func record(_ item: OpenedItem) {
        load()
        items = Self.recording(item, in: items)
        // Screenshot runs keep the demo's list as it is.
        guard !DemoMode.isOn, let data = try? JSONEncoder().encode(items) else { return }
        UserDefaults.standard.set(data, forKey: key)
    }

    func forget(_ item: OpenedItem) {
        items.removeAll { $0.id == item.id }
        guard !DemoMode.isOn, let data = try? JSONEncoder().encode(items) else { return }
        UserDefaults.standard.set(data, forKey: key)
    }

    /// `item` first, without an older copy of it, at most `limit` long. A newer cover wins.
    nonisolated static func recording(_ item: OpenedItem, in list: [OpenedItem]) -> [OpenedItem] {
        var item = item
        if item.cover == nil { item.cover = list.first { $0.id == item.id }?.cover }
        return Array(([item] + list.filter { $0.id != item.id }).prefix(limit))
    }

    private static var demo: [OpenedItem] {
        let c = DemoCatalogue.self
        return [
            .album(c.okComputer.title, artist: c.okComputer.artist, cover: c.okComputer.cover),
            .artist("Burial", picture: DemoCovers.address(artist: "Burial", album: "artist")),
            .album(c.punisher.title, artist: c.punisher.artist, cover: c.punisher.cover),
            .album(c.untrue.title, artist: c.untrue.artist, cover: c.untrue.cover),
            .album(c.rounds.title, artist: c.rounds.artist, cover: c.rounds.cover),
            .album(c.beTheCowboy.title, artist: c.beTheCowboy.artist, cover: c.beTheCowboy.cover),
        ]
    }
}
