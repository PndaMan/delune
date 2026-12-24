import Foundation
import Testing

@testable import Delune

/// The web's routes and where the iPhone opens each (Fixtures/links.json, which the web's
/// nav-links test checks against web/src/router.tsx). A web link from a notification, a widget
/// or a shared URL opens the same page on both.
@Suite struct LinkTableTests {
    private struct Table: Decodable {
        struct Entry: Decodable {
            var route: String?
            var link: String
            var ios: String
            /// The Profile pages it opens, bottom first, joined by "/"; "" for Profile's top.
            var profile: String?
        }
        var links: [Entry]
    }

    private static let table: Table = {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appending(path: "Fixtures/links.json")
        // A missing or broken table fails every test below (no entries), and this one.
        return (try? JSONDecoder().decode(Table.self, from: Data(contentsOf: url))) ?? Table(links: [])
    }()

    @Test func tableReads() {
        #expect(Self.table.links.count > 30)
    }

    @Test func everyLinkLandsWhereTheTableSays() {
        for entry in Self.table.links {
            #expect(kind(Destination.from(link: entry.link)) == entry.ios, "\(entry.link)")
        }
    }

    /// Old and new settings paths, /profile, /diary and saved playlists open the whole stack, so
    /// back goes where a tap would have come from.
    @Test func profileLinksOpenTheirWholeStack() {
        let rows = Self.table.links.filter { $0.profile != nil }
        #expect(rows.count >= 15)
        for entry in rows {
            let stack = Router.profileStack(Destination.from(link: entry.link), me: nil)
            #expect(stack?.map { String(describing: $0) }.joined(separator: "/") == entry.profile, "\(entry.link)")
        }
        // Everything else isn't a Profile page.
        for entry in Self.table.links where entry.profile == nil {
            #expect(Router.profileStack(Destination.from(link: entry.link), me: nil) == nil, "\(entry.link)")
        }
    }

    @Test func webAlbumAndSongPathsKeepTheirCase() {
        #expect(Destination.from(link: "/album/Burial/Untrue") == .album(AlbumHit(title: "Untrue", artist: "Burial")))
        #expect(Destination.from(link: "/album/-/Untitled") == .album(AlbumHit(title: "Untitled", artist: "")))
        #expect(Destination.from(link: "/album/AC%2FDC/Back%20in%20Black") == .album(AlbumHit(title: "Back in Black", artist: "AC/DC")))
        #expect(Destination.from(link: "/song/Burial/Archangel?album=Untrue&secs=238")
            == .song(SongRef(title: "Archangel", artist: "Burial", album: "Untrue", durationSecs: 238)))
        #expect(Destination.from(link: "/?q=Burial%20Untrue") == .search("Burial Untrue"))
        #expect(Destination.from(link: "/playlists/pl-1/missing") == .playlists("pl-1", missing: true))
    }

    @Test func settingsLinksOpenTheirSectionInProfile() {
        #expect(Destination.from(link: "/settings/connections") == .settingsSection(.connections))
        #expect(Destination.from(link: "/settings/account") == .settingsSection(.account))
        #expect(Destination.from(link: "/settings") == .settings)
        #expect(Destination.from(link: "/settings/nothing-here") == .settings)
        #expect(Destination.from(link: "/settings/library") == .upgrades)
        // The library check is the Library page now; old links land there.
        #expect(Destination.from(link: "/settings/library-check") == .settingsSection(.libraryHub))
    }

    @Test func widgetAlbumLinksUseTheWebPath() {
        let link = DeluneLink.album(artist: "AC/DC", title: "Back in Black")
        #expect(link.absoluteString.hasPrefix("delune://open/album/"))
        #expect(Destination.from(link: link.absoluteString) == .album(AlbumHit(title: "Back in Black", artist: "AC/DC")))
        #expect(Destination.from(link: DeluneLink.album(artist: nil, title: "Untitled").absoluteString)
            == .album(AlbumHit(title: "Untitled", artist: "")))
    }

    /// Every link a widget opens is in the table, and lands where it says.
    @Test func widgetLinksAreInTheTable() {
        let links = Set(Self.table.links.map(\.link))
        for link in [DeluneLink.radar, DeluneLink.upgrades] {
            #expect(links.contains(link.absoluteString), "\(link)")
        }
        #expect(Destination.from(link: DeluneLink.radar.absoluteString) == .radar)
        #expect(Destination.from(link: DeluneLink.upgrades.absoluteString) == .upgrades)
        #expect(Destination.from(link: DeluneLink.review.absoluteString) == .review)
        #expect(Destination.from(link: DeluneLink.downloads.absoluteString) == .tab(.downloads))
    }

    @Test func sharedCopyLinksOpenTheAlbumOverItsOwner() {
        let link = Destination.from(link: "/soulseek/users/crate.digger?copy=Music%5CBurial%5CUntrue")
        #expect(link == .soulseek(.copy("crate.digger", folder: "Music\\Burial\\Untrue")))
        #expect(SoulseekLink.copy("crate.digger", folder: "Music\\Burial\\Untrue").routes
            == [.user("crate.digger"), .sharedCopy("crate.digger", folder: "Music\\Burial\\Untrue")])
        #expect(Destination.from(link: "/soulseek/users/crate.digger") == .soulseek(.user("crate.digger")))
        #expect(Destination.from(link: "/soulseek/users/crate.digger?copy=") == .soulseek(.user("crate.digger")))
    }

    @MainActor @Test func searchPagesOpenInTheSearchTab() {
        let router = Router()
        router.go(.inbox)
        router.open(link: "/album/Burial/Untrue")
        #expect(router.sheet == nil)
        #expect(router.tab == .search)
        #expect(router.pendingPath == [.album(AlbumHit(title: "Untrue", artist: "Burial"))])
        router.open(link: "/stats")
        #expect(router.pendingPath == [.stats])
        router.open(link: "/playlists/pl-1")
        #expect(router.sheet == .profile, "Saved playlists live in Profile")
    }

    private func kind(_ destination: Destination) -> String {
        switch destination {
        case .tab(let tab): "tab:\(tab.rawValue)"
        case .review: "review"
        case .requests: "requests"
        case .settings, .settingsSection: "settings"
        case .upgrades: "upgrades"
        case .wishlist: "wishlist"
        case .inbox: "inbox"
        case .history: "history"
        case .radar: "radar"
        case .soulseek(.copy): "copy"
        case .soulseek: "soulseek"
        case .artist: "artist"
        case .diary: "diary"
        case .identify: "identify"
        case .pick: "pick"
        case .album: "album"
        case .song: "song"
        case .search: "search"
        case .stats: "stats"
        case .playlists: "playlists"
        case .shelf: "shelf"
        }
    }
}
