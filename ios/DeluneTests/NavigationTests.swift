#if canImport(SwiftUI)
    import SwiftUI
#endif
import Testing

@testable import Delune

/// Where pages open (simplicity audit S29 to S31, S33, S36): one Profile sheet whose place
/// survives a swipe down, artists and checks pushed where you are, and no tab jumps for them.
/// Each test runs on the main actor without awaiting, so the shared stacks stay its own.
@MainActor
@Suite(.serialized) struct NavigationTests {
    private func me(_ permissions: Permissions) -> Me {
        Me(username: "sam", admin: false, permissions: permissions, role: nil, canImport: false, mode: .navidrome, avatar: nil)
    }

    private func clearStacks() {
        SettingsNavigation.shared.reset()
        ExploreNavigation.shared.path = NavigationPath()
        DownloadsNavigation.shared.path = NavigationPath()
        SoulseekNavigation.shared.path = NavigationPath()
    }

    @Test func profilesPlaceSurvivesASwipeDown() {
        clearStacks()
        let router = Router()
        router.open(link: "/settings/bandcamp")
        #expect(router.sheet == .profile)
        #expect(SettingsNavigation.shared.path.count == 2)
        // The swipe down: the sheet goes, its place doesn't.
        router.sheet = nil
        router.openProfile()
        #expect(router.sheet == .profile)
        #expect(SettingsNavigation.shared.path.count == 2, "the avatar opens Profile where it was left")
        // A link to Profile itself starts at the top.
        router.open(link: "/profile")
        #expect(SettingsNavigation.shared.path.isEmpty)
    }

    @Test func aSectionSomeoneCantUseOpensProfilesTop() {
        let member = me(Permissions(search: true, download: true, request: true))
        #expect(Router.profileStack(.settingsSection(.people), me: member) == [])
        #expect(Router.profileStack(.settingsSection(.account), me: member) == [.account])
        #expect(Router.profileStack(.settingsSection(.bandcamp), me: member) == [.linkedAccounts, .bandcamp])
    }

    @Test func anArtistPushesWhereYouAre() {
        clearStacks()
        let router = Router()
        router.tab = .downloads
        DownloadsNavigation.shared.path.append(DownloadsRoute.history)
        router.open(link: "/artist/Four%20Tet")
        #expect(router.tab == .downloads, "no jump to Explore")
        #expect(router.sheet == nil)
        #expect(DownloadsNavigation.shared.path.count == 2, "pushed over History, which stays")
        #expect(ExploreNavigation.shared.path.isEmpty)
    }

    @Test func anArtistPushesInProfileWhileItsUp() {
        clearStacks()
        let router = Router()
        router.open(link: "/diary")
        router.open(link: "/artist/Burial")
        #expect(router.sheet == .profile)
        #expect(SettingsNavigation.shared.path.count == 2)
    }

    /// Upgrades is a page in Downloads: its albums went into Profile's stack, where nobody saw them.
    @Test func anAlbumRowOpensWhereYouAre() {
        clearStacks()
        let upgrade = UpgradeAlbum(id: "nd-1", artist: "Mitski", title: "Puberty 2", year: 2016, cover: nil, quality: "MP3 320",
                                   lossy: true, target: .lossless, better: nil)
        let router = Router()
        router.go(.upgrades)
        upgrade.open(in: router)
        #expect(DownloadsNavigation.shared.path == NavigationPath([DownloadsRoute.upgrades]).appending(upgrade.albumRoute))
        #expect(SettingsNavigation.shared.path.isEmpty)

        // The library's checks are in Profile.
        clearStacks()
        router.open(link: "/profile")
        UnplayedAlbum(id: "u", folder: "Four Tet/Rounds", artist: "Four Tet", album: "Rounds", bytes: 10).open(in: router)
        #expect(SettingsNavigation.shared.path.count == 1)
        #expect(DownloadsNavigation.shared.path.isEmpty)
    }

    /// Asked, on an album's page in any tab, opens Requests there: its rows stay in that tab.
    @Test func aRequestOpensItsAlbumWhereYouAre() throws {
        clearStacks()
        let request = try #require(DemoFixtures.requests.first)
        let router = Router()
        router.tab = .explore
        request.open(in: router)
        #expect(ExploreNavigation.shared.path == NavigationPath([request.albumRoute]))
        #expect(DownloadsNavigation.shared.path.isEmpty)
    }

    @Test func anArtistFromTheInboxClosesItAndPushesInTheTab() {
        clearStacks()
        let router = Router()
        router.tab = .search
        router.go(.inbox)
        router.open(link: "/artist/Burial")
        #expect(router.sheet == nil)
        #expect(router.tab == .search)
        #expect(router.pendingPush == .artist("Burial"))
        #expect(router.pendingPath == nil, "Search keeps what it showed")
    }

    @Test func withoutExploreAnArtistLandsInDownloads() {
        #expect(Router.frontStack(tab: .explore, sheet: nil, canExplore: false, canSoulseek: true) == .tab(.downloads))
        #expect(Router.frontStack(tab: .soulseek, sheet: nil, canExplore: true, canSoulseek: false) == .tab(.downloads))
        #expect(Router.frontStack(tab: .explore, sheet: nil, canExplore: true, canSoulseek: false) == .tab(.explore))
        #expect(Router.frontStack(tab: .search, sheet: .inbox, canExplore: false, canSoulseek: false) == .tab(.search))
        #expect(Router.frontStack(tab: .explore, sheet: .profile, canExplore: false, canSoulseek: false) == .profile)
    }

    @Test func reviewPushesOverDownloadsWithoutWipingIt() {
        clearStacks()
        let router = Router()
        router.tab = .downloads
        DownloadsNavigation.shared.path.append(DownloadsRoute.requests)
        router.openReview("job-1")
        #expect(router.tab == .downloads)
        #expect(DownloadsNavigation.shared.path.count == 2, "Requests stays under the check")
    }

    @Test func reviewFromProfileKeepsProfilesPlace() {
        clearStacks()
        let router = Router()
        router.open(link: "/playlists/pl-1/missing")
        router.tab = .explore
        router.openReview("job-1")
        #expect(router.sheet == nil)
        #expect(router.tab == .downloads)
        #expect(DownloadsNavigation.shared.path.count == 1)
        #expect(SettingsNavigation.shared.path.count == 3, "back in Profile, Missing is still there")
    }

    @Test func identifyHandsItsResultToSearch() {
        let router = Router()
        router.go(.identify)
        #expect(router.identify != nil)
        router.openInSearch(.artist("Burial"))
        #expect(router.identify == nil)
        #expect(router.tab == .search)
        #expect(router.pendingPath == [.artist("Burial")])
    }
}

private extension NavigationPath {
    func appending(_ route: SearchRoute) -> NavigationPath {
        var path = self
        path.append(route)
        return path
    }
}
