import Foundation

/// Demo answers for saved playlists: "Late Night Drive", with a missing album in every state,
/// and two more in the list.
extension DemoFixtures {
    private static func playlistRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static let savedPlaylistID = "pl-late-night"

    static var playlistRoutes: [Route] {
        [
            playlistRoute("GET", "/playlists/saved") { _ in
                .ok(savedPlaylists.filter { !DemoDeleted.shared.contains($0.id) })
            },
            playlistRoute("POST", "/playlists/saved") { _ in .ok(lateNightDrive) },
            playlistRoute("GET", "/playlists/saved/:id") { request in
                let id = request.segments[2]
                if id == savedPlaylistID { return .ok(lateNightDrive) }
                guard let summary = savedPlaylists.first(where: { $0.id == id }) else {
                    return .failure(404, "not-found", "No such playlist.")
                }
                var playlist = lateNightDrive
                playlist.id = summary.id
                playlist.title = summary.title
                playlist.navidromeId = nil
                playlist.navidromeLink = nil
                return .ok(playlist)
            },
            playlistRoute("DELETE", "/playlists/saved/:id") { request in
                DemoDeleted.shared.insert(request.segments[2])
                return .empty
            },
            playlistRoute("POST", "/playlists/saved/:id/get") { request in
                let asked = (try? JSONSerialization.jsonObject(with: request.body ?? Data()) as? [String: Any])?["albums"] as? [Int] ?? []
                var playlist = lateNightDrive
                let indexes = asked.isEmpty ? playlist.getAllAlbums : asked
                for index in indexes where playlist.albums.indices.contains(index) {
                    playlist.albums[index].state = playlist.albums[index].state == .freeFlac ? .downloading : .looking
                    if playlist.albums[index].state == .downloading { playlist.albums[index].progress = 0 }
                }
                return .ok(playlist)
            },
        ]
    }

    // MARK: Late Night Drive

    /// Albums in every state: in the library, not started, free FLAC, Bandcamp, looking,
    /// downloading, in Review, no FLAC, no full copy and not found.
    static var lateNightDrive: SavedPlaylist {
        typealias Entry = (album: DemoAlbum, missing: Int, state: MissingState?, hunt: String?, progress: Int?, free: String?)
        let entries: [Entry] = [
            (DemoCatalogue.kidA, 0, nil, nil, nil, nil),
            (DemoCatalogue.untrue, 2, .notStarted, nil, nil, nil),
            (DemoCatalogue.rounds, 1, .freeFlac, "hunt-free", nil, "https://archive.org/details/demo-rounds"),
            (DemoCatalogue.jubilee, 1, .bandcamp, nil, nil, "https://japanesebreakfast.bandcamp.com/album/jubilee"),
            (DemoCatalogue.dragon, 1, .looking, nil, nil, nil),
            (DemoCatalogue.okComputer, 1, .downloading, "hunt-ok-computer", 62, nil),
            (DemoCatalogue.punisher, 1, .review, nil, nil, nil),
            (DemoCatalogue.musicHasTheRight, 1, .noFlac, "hunt-boc", nil, nil),
            (DemoCatalogue.desire, 1, .noFullCopy, "hunt-desire", nil, nil),
            (DemoCatalogue.sable, 1, .notFound, "hunt-sable", nil, nil),
            (DemoCatalogue.inRainbows, 0, nil, nil, nil, nil),
        ]
        let albums = entries.map { entry in
            SavedAlbum(
                artist: entry.album.artist, album: entry.album.title, year: entry.album.year, cover: entry.album.cover,
                deezerId: nil, missing: entry.missing, state: entry.state, huntId: entry.hunt, progress: entry.progress,
                freeUrl: entry.free)
        }
        // (album, track): the playlist's order.
        let picks: [(Int, Int)] = [(1, 1), (0, 0), (2, 0), (3, 1), (4, 0), (5, 4), (10, 6), (6, 2), (7, 9), (8, 0), (9, 1), (1, 2)]
        var songs = picks.map { albumIndex, track in
            let entry = entries[albumIndex]
            return SavedSong(
                title: entry.album.tracks[track], artist: entry.album.artist, durationSecs: entry.album.seconds[track],
                album: albumIndex, inLibrary: entry.missing == 0)
        }
        songs.insert(SavedSong(title: "Midnight City", artist: "M83", durationSecs: 244, album: nil, inLibrary: false), at: 9)
        songs.append(SavedSong(title: DemoCatalogue.inRainbows.tracks[2], artist: "Radiohead",
                               durationSecs: DemoCatalogue.inRainbows.seconds[2], album: 10, inLibrary: true))
        return SavedPlaylist(
            id: savedPlaylistID, owner: "aidan", title: "Late Night Drive", provider: "spotify",
            url: demoPlaylistLink, createdAt: ago(minutes: 60 * 26), songs: songs, albums: albums,
            missing: songs.filter { !$0.inLibrary }.count, navidromeId: "nd-late-night",
            navidromeLink: "https://music.example.com/app/#/playlist/nd-late-night")
    }

    static var savedPlaylists: [SavedPlaylistSummary] {
        let late = lateNightDrive
        let covers = { (albums: [DemoAlbum]) in albums.map(\.cover) }
        return [
            SavedPlaylistSummary(id: late.id, title: late.title, provider: late.provider, songs: late.songs.count,
                                 missing: late.missing, covers: late.covers, createdAt: late.createdAt),
            SavedPlaylistSummary(
                id: "pl-sunday", title: "Sunday Records", provider: "spotify", songs: 18, missing: 0,
                covers: covers([DemoCatalogue.inRainbows, DemoCatalogue.punisher, DemoCatalogue.beTheCowboy, DemoCatalogue.kidA]),
                createdAt: ago(minutes: 60 * 24 * 5)),
            SavedPlaylistSummary(
                id: "pl-gym", title: "Gym", provider: "deezer", songs: 56, missing: 2,
                covers: covers([DemoCatalogue.desire, DemoCatalogue.untrue, DemoCatalogue.jubilee, DemoCatalogue.rounds]),
                createdAt: ago(minutes: 60 * 24 * 12)),
        ]
    }
}
