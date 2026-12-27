import Testing

@testable import Delune

// MARK: - "Fetch with Deezer" under ⋯, as the web's hunt menu (hunt-plan.ts `fetch-with`)

@Suite struct HuntIntegrationsTests {
    private let admin = Me(username: "sam", admin: true, permissions: .all, role: .admin, canImport: true,
                           mode: .navidrome, avatar: nil, token: nil)
    private let listener = Me(username: "sam", admin: false, permissions: Role.listener.permissions ?? .all, role: .listener,
                              canImport: false, mode: .navidrome, avatar: nil, token: nil)
    private let services = [
        IntegrationDownloader(provider: "deezer", name: "Deezer"),
        IntegrationDownloader(provider: "qobuz", name: "Qobuz"),
    ]

    private func hunt(_ status: HuntStatus, options: Int = 0) -> Hunt {
        var hunt = Hunt.placeholder(for: HuntRequest(artist: "Burial", album: "Untrue"), by: "sam")
        hunt.id = "h1"
        hunt.status = status
        let candidate = Candidate(
            id: "c1", username: "lowtide", folder: "@@music\\Burial", title: "Untrue", parent: "Burial",
            files: [], audioFiles: 13, totalBytes: 1, durationSecs: 1, quality: nil, qualityLabel: "FLAC",
            qualityRank: 0, mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0, queueLength: 0, peer: nil)
        hunt.options = Array(repeating: HuntOption(candidate: candidate, matched: 13, expected: 13, problems: []), count: options)
        return hunt
    }

    private func plan(_ hunt: Hunt, me: Me? = nil, fetchWith: String? = nil) -> HuntSheetPlan {
        HuntSheetPlan(hunt: hunt, me: me ?? admin, fetchWith: fetchWith, integrations: services)
    }

    private func withIntegrations(_ items: [HuntSheetPlan.MenuItem]) -> [String] {
        items.compactMap { if case .fetchWithIntegration(let service) = $0 { service.provider } else { nil } }
    }

    @Test func eachServiceInSourceOrderAfterTheDownloader() {
        let waiting = plan(hunt(.watching), fetchWith: "SpotiFLAC")
        #expect(waiting.menu == [.searchAgain,
                                 .fetchWithIntegration(services[0]), .fetchWithIntegration(services[1]),
                                 .findOnSoulseek, .stop])
        #expect(HuntSheetPlan.MenuItem.fetchWithIntegration(services[0]).title == "Fetch with Deezer")
    }

    @Test func pickACopyHuntsOfferThemToo() {
        let picks = plan(hunt(.needsPick, options: 2))
        #expect(picks.status == "Pick a copy")
        #expect(withIntegrations(picks.menu) == ["deezer", "qobuz"])
    }

    @Test func notWhileBusyOrOnTheWayOrFillingIn() {
        for status in [HuntStatus.searching, .downloading, .checking, .review, .done, .cancelled] {
            #expect(withIntegrations(plan(hunt(status)).menu).isEmpty, "\(status)")
        }
        var placeholder = hunt(.watching)
        placeholder.id = StartKey.id("Burial", "Untrue")
        #expect(withIntegrations(plan(placeholder).menu).isEmpty)
        var fillsIn = hunt(.watching)
        fillsIn.onlyMissing = true
        #expect(withIntegrations(plan(fillsIn).menu).isEmpty)
    }

    @Test func onlyPeopleWhoMayChangeSettings() {
        var me = admin
        me.integrations = services
        #expect(GetAbilities(me).integrations == services)
        var listener = listener
        listener.integrations = services
        #expect(GetAbilities(listener).integrations.isEmpty)
        #expect(GetAbilities(admin).integrations.isEmpty, "older servers leave it out")
    }
}
