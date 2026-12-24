import Foundation
import Testing

@testable import Delune

@Suite struct SavedPlaylistTests {
    @Test func decodesTheServersPlaylist() throws {
        let json = #"""
        {"id":"pl-1","owner":"aidan","title":"Late Night Drive","provider":"spotify",
         "url":"https://open.spotify.com/playlist/x","created_at":1765000000,
         "songs":[
           {"title":"Archangel","artist":"Burial","duration_secs":239,"album":0,"in_library":false},
           {"title":"Midnight City","artist":null,"duration_secs":null,"album":null,"in_library":false}
         ],
         "albums":[
           {"artist":"Burial","album":"Untrue","year":2007,"cover":null,"deezer_id":12345,"missing":1,
            "state":"no-full-copy","hunt_id":"h1","progress":null,"free_url":null},
           {"artist":"Four Tet","album":"Rounds","year":null,"cover":"/c","deezer_id":null,"missing":1,
            "state":"something-new","hunt_id":null,"progress":40,"free_url":"https://archive.org/x"}
         ],
         "missing":2,"navidrome_id":"nd-1","navidrome_link":null}
        """#
        let playlist = try APIClient.decoder.decode(SavedPlaylist.self, from: Data(json.utf8))
        #expect(playlist.createdAt == 1_765_000_000)
        #expect(playlist.songs[0].durationSecs == 239)
        #expect(playlist.songs[1].album == nil)
        #expect(playlist.albums[0].state == .noFullCopy)
        #expect(playlist.albums[0].huntId == "h1")
        #expect(playlist.albums[0].deezerId == 12345)
        // States the app doesn't know yet still decode.
        #expect(playlist.albums[1].state == .unknown)
        #expect(playlist.albums[1].freeUrl == "https://archive.org/x")
        #expect(playlist.navidromeId == "nd-1")
        #expect(playlist.facts == "Spotify playlist, 2 songs")
        #expect(playlist.missingList == "Archangel, Burial\nMidnight City")
    }

    @Test func playlistAlbumsGoBackWithTheServersKeys() throws {
        let album = PlaylistAlbum(artist: "Burial", album: "Untrue", year: 2007, cover: nil, deezerId: 1, trackCount: 13,
                                  songs: ["Archangel"], inLibrary: false, ownedTracks: 2)
        let data = try APIClient.encoder.encode(SavePlaylistRequest(url: "u", albums: [album]))
        let object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let sent = try #require((object["albums"] as? [[String: Any]])?.first)
        #expect(sent["deezer_id"] as? Int == 1)
        #expect(sent["track_count"] as? Int == 13)
        #expect(sent["in_library"] as? Bool == false)
        #expect(sent["owned_tracks"] as? Int == 2)
    }

    @Test func missingIsGroupedByWhatCanBeDone() {
        let playlist = DemoFixtures.lateNightDrive
        let groups = playlist.missingGroups()
        #expect(groups.map(\.group) == [.available, .onTheWay, .unavailable])

        func states(_ group: MissingGroup) -> [MissingState] {
            groups.first { $0.group == group }?.items.compactMap {
                if case .album(_, let album) = $0 { return album.state }
                return nil
            } ?? []
        }
        #expect(states(.available) == [.notStarted, .freeFlac, .bandcamp])
        #expect(states(.onTheWay) == [.looking, .downloading, .review])
        #expect(states(.unavailable) == [.noFlac, .noFullCopy, .notFound])

        // A song no album was found for counts as not found.
        let songs = groups.first { $0.group == .unavailable }?.items.filter {
            if case .song = $0 { return true }
            return false
        }
        #expect(songs?.count == 1)
        // Albums the library has aren't missing.
        let all = groups.flatMap(\.items)
        let listsOwned = all.contains { item in
            if case .album(_, let album) = item { return album.missing == 0 }
            return false
        }
        #expect(!listsOwned)
    }

    @Test func getAllOnlyCoversNotStartedAndFreeFlac() {
        let playlist = DemoFixtures.lateNightDrive
        let states = playlist.getAllAlbums.map { playlist.albums[$0].state }
        #expect(states == [.notStarted, .freeFlac])
        #expect(MissingState.allCases.filter(\.inGetAll) == [.notStarted, .freeFlac])

        var nothingToGet = playlist
        for index in nothingToGet.albums.indices where nothingToGet.albums[index].state?.inGetAll == true {
            nothingToGet.albums[index].state = .looking
        }
        #expect(nothingToGet.getAllAlbums.isEmpty)
    }
}

@Suite struct NautilineTests {
    private func playlist(navidromeId: String?) -> SavedPlaylist {
        var playlist = DemoFixtures.lateNightDrive
        playlist.navidromeId = navidromeId
        return playlist
    }

    @Test func urlsPointAtTheAppAndItsStorePage() {
        #expect(Nautiline.appURL.absoluteString == "nautiline://")
        #expect(Nautiline.appURL.scheme == Nautiline.scheme)
        #expect(Nautiline.storeURL.absoluteString == "https://apps.apple.com/app/id6755918140")
    }

    @Test func installedOpensTheApp() throws {
        let item = try #require(Nautiline.item(for: playlist(navidromeId: "nd-1"), installed: true))
        #expect(item.title == "Open in Nautiline")
        #expect(item.url == Nautiline.appURL)
    }

    @Test func notInstalledOpensTheStorePage() throws {
        let item = try #require(Nautiline.item(for: playlist(navidromeId: "nd-1"), installed: false))
        #expect(item.title == "Get Nautiline")
        #expect(item.url == Nautiline.storeURL)
    }

    @Test func playlistsNotInNavidromeGetNoItem() {
        #expect(Nautiline.item(for: playlist(navidromeId: nil), installed: true) == nil)
        #expect(Nautiline.item(for: playlist(navidromeId: nil), installed: false) == nil)
    }

    #if canImport(UIKit)
    @Test func theProbedSchemeIsDeclared() throws {
        // canOpenURL answers false for any scheme missing from LSApplicationQueriesSchemes.
        let schemes = Bundle.main.object(forInfoDictionaryKey: "LSApplicationQueriesSchemes") as? [String]
        #expect(schemes?.contains(Nautiline.scheme) == true)
    }
    #endif
}
