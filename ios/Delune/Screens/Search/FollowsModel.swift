import Foundation
import Observation

/// What a follow switch is for: an artist (their new releases go on the wishlist) or one album
/// kept complete.
enum FollowTarget: Equatable, Sendable {
    case artist(String)
    case album(artist: String, title: String)

    /// The `Starts` id while it's on its way, and for why it didn't go.
    var startID: String {
        switch self {
        case .artist(let name): StartKey.id("follow", name)
        case .album(let artist, let title): StartKey.id("keep", artist, title)
        }
    }
}

/// Artists followed and albums kept complete, shared by every follow switch. A switch flips the
/// moment it's tapped; the server is asked in the background, and if it says no the switch goes
/// back and `reason` says why.
@MainActor
@Observable
final class FollowsModel {
    @OnePerLaunch static var shared = FollowsModel()

    private(set) var artists: [Follow] = []
    private(set) var albums: [AlbumFollow] = []
    /// What a tap asked for, shown until the server answers.
    private(set) var asked: [String: Bool] = [:]
    @ObservationIgnored private var lastLoad: Date = .distantPast
    private let server: ServerRoute

    init(server: ServerRoute = .app) {
        self.server = server
    }

    /// At most once a minute, unless something changed.
    func refreshIfStale() async {
        guard Date().timeIntervalSince(lastLoad) > 60 else { return }
        lastLoad = Date()
        if let artists = try? await server.api({ try await $0.follows() }) { self.artists = artists }
        if let albums = try? await server.api({ try await $0.albumFollows() }) { self.albums = albums }
    }

    /// Deezer's spelling may differ from the one asked for ("Beyonce", "Beyoncé"), so names
    /// compare by letters and digits only.
    func artist(_ name: String) -> Follow? {
        let key = SearchModel.key(name)
        return artists.first { SearchModel.key($0.artist) == key }
    }

    func album(artist: String, title: String) -> AlbumFollow? {
        let a = SearchModel.key(artist), t = SearchModel.key(title)
        return albums.first { SearchModel.key($0.artist) == a && SearchModel.key($0.title) == t }
    }

    /// On, as the server last said.
    func saved(_ target: FollowTarget) -> Bool {
        switch target {
        case .artist(let name): artist(name) != nil
        case .album(let artist, let title): album(artist: artist, title: title) != nil
        }
    }

    /// On, as the last tap left it: what was asked while the server answers, then the server's word.
    func isOn(_ target: FollowTarget) -> Bool {
        asked[target.startID] ?? saved(target)
    }

    func reason(_ target: FollowTarget) -> String? { Starts.shared.reason(target.startID) }

    /// Turn `target` on or off. Shows at once; goes back if the server says no.
    @discardableResult
    func set(_ target: FollowTarget, on: Bool) -> Task<Result<Void, APIError>, Never>? {
        let id = target.startID
        guard on != isOn(target), !Starts.shared.isStarting(id) else { return nil }
        let call: @MainActor @Sendable () async throws -> Void
        switch target {
        case .artist(let name):
            if on {
                call = { try await self.follow(artist: name) }
            } else if let follow = artist(name) {
                call = { try await self.unfollow(follow) }
            } else {
                return nil
            }
        case .album(let artist, let title):
            if on {
                call = { try await self.keep(artist: artist, album: title) }
            } else if let follow = album(artist: artist, title: title) {
                call = { try await self.stopKeeping(follow) }
            } else {
                return nil
            }
        }
        return Starts.shared.run(id, show: { self.asked[id] = on }, call,
                                 done: { _ in
                                     self.asked[id] = nil
                                     Haptics.success()
                                 },
                                 failed: { _ in self.asked[id] = nil })
    }

    func follow(artist: String) async throws {
        let follow = try await server.api { try await $0.follow(artist: artist) }
        artists.removeAll { $0.deezerId == follow.deezerId }
        artists.append(follow)
    }

    func unfollow(_ follow: Follow) async throws {
        try await server.api { try await $0.unfollow(follow) }
        artists.removeAll { $0.deezerId == follow.deezerId }
    }

    func keep(artist: String, album: String) async throws {
        let follow = try await server.api { try await $0.followAlbum(artist: artist, album: album) }
        albums.removeAll { $0.id == follow.id }
        albums.append(follow)
    }

    func stopKeeping(_ follow: AlbumFollow) async throws {
        try await server.api { try await $0.unfollowAlbum(follow) }
        albums.removeAll { $0.id == follow.id }
    }
}
