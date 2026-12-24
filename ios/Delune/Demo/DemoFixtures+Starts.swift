import Foundation

/// Demo answers for starting things: a hunt or wishlist entry comes back as what was asked for
/// (not a fixture for some other album), and stays in its list for the rest of the run, as it
/// would on a server. So the placeholder shown at the tap gives way to the same album.
extension DemoFixtures {
    private struct AskedHunt: Decodable {
        var artist: String
        var album: String
        var year: Int?
        var cover: String?
        var minQuality: MinQuality?
        var playlist: String?
    }

    private struct AskedWish: Decodable {
        var query: String
        var track: String?
        var playlist: String?
        var cover: String?
        var minQuality: MinQuality?
    }

    /// The hunt the demo server makes for a `POST /hunts` body.
    static func startedHunt(_ body: Data?) -> Hunt? {
        guard let body, let asked = try? APIClient.decoder.decode(AskedHunt.self, from: body) else { return nil }
        return hunt(for: asked)
    }

    /// The hunts the demo server makes for a `POST /hunts/batch` body.
    static func startedHunts(_ body: Data?) -> [Hunt] {
        guard let body, let asked = try? APIClient.decoder.decode([AskedHunt].self, from: body) else { return [] }
        return asked.map(hunt(for:))
    }

    private static func hunt(for asked: AskedHunt) -> Hunt {
        Hunt(id: "hunt-demo-" + slug(asked.artist, asked.album), artist: asked.artist, album: asked.album,
             year: asked.year, cover: asked.cover, tracks: [], requestedBy: me.username, createdAt: now,
             status: .searching, minQuality: asked.minQuality ?? .any, attempts: [], options: [],
             downloadId: nil, playlist: asked.playlist, message: nil, lastSearched: nil)
    }

    /// The entry the demo server makes for a `POST /wishlist` body.
    static func startedWish(_ body: Data?) -> WishlistItem? {
        guard let body, let asked = try? APIClient.decoder.decode(AskedWish.self, from: body) else { return nil }
        return WishlistItem(
            id: "wish-demo-" + slug(asked.query, asked.track ?? ""), query: asked.query, track: asked.track,
            playlist: asked.playlist, addedBy: me.username, addedAt: now, autoDownload: true,
            minQuality: asked.minQuality ?? .any, paused: false, lastSearched: nil, lastMatches: 0,
            downloadId: nil, cover: asked.cover)
    }

    private static func slug(_ parts: String...) -> String {
        parts.joined(separator: "-").lowercased()
            .components(separatedBy: CharacterSet.alphanumerics.inverted).filter { !$0.isEmpty }.joined(separator: "-")
    }
}

/// What was started during a demo run, newest first. Like `DemoDeleted`, it lasts until the app quits.
final class DemoStarted: @unchecked Sendable {
    static let shared = DemoStarted()
    private let lock = NSLock()
    private var startedHunts: [Hunt] = []
    private var startedWishes: [WishlistItem] = []

    var hunts: [Hunt] { lock.withLock { startedHunts } }
    var wishes: [WishlistItem] { lock.withLock { startedWishes } }

    func clear() { lock.withLock { (startedHunts, startedWishes) = ([], []) } }

    func add(_ hunts: [Hunt]) {
        lock.withLock {
            for hunt in hunts where !startedHunts.contains(where: { $0.id == hunt.id }) {
                startedHunts.insert(hunt, at: 0)
            }
        }
    }

    func add(_ wish: WishlistItem) {
        lock.withLock {
            if !startedWishes.contains(where: { $0.id == wish.id }) { startedWishes.insert(wish, at: 0) }
        }
    }
}
