import Testing

@testable import Delune

// MARK: - Settings → Integrations: one main action per row, the rest under ⋯, one line per state

@Suite struct IntegrationRowTests {
    private var connected: Integration { DemoFixtures.demoIntegrations[0] }
    private var notConnected: Integration { DemoFixtures.demoIntegrations[1] }

    @Test func oneMainActionByState() {
        #expect(IntegrationText.main(notConnected) == .connect)
        #expect(IntegrationText.main(connected) == .check)
        var expired = connected
        expired.state = "needs-reconnect"
        #expect(IntegrationText.main(expired) == .reconnect)
    }

    @Test func theRestWaitUnderMore() {
        #expect(IntegrationText.more(connected, first: true, last: false) == [.reconnect, .disconnect, .moveDown])
        #expect(IntegrationText.more(notConnected, first: false, last: true) == [.moveUp])
        var expired = connected
        expired.state = "needs-reconnect"
        let more = IntegrationText.more(expired, first: false, last: false)
        #expect(!more.contains(.reconnect), "never the main button and a menu item at once")
        #expect(more == [.check, .disconnect, .moveUp, .moveDown])
    }

    @Test func oneLinePerState() {
        var expired = connected
        expired.state = "needs-reconnect"
        expired.lastError = "Deezer said the login has expired"
        #expect(IntegrationText.state(expired) == "Needs reconnecting")
        #expect(IntegrationText.problem(expired) == nil, "the state says it once")

        var failed = notConnected
        failed.credentialSet = true
        failed.lastError = "Couldn't reach Qobuz"
        #expect(IntegrationText.problem(failed) == "Couldn't reach Qobuz")
        #expect(IntegrationText.problem(connected) == nil)
    }

    @Test func offButConnectedSaysHuntsSkipIt() {
        var off = connected
        off.enabled = false
        off.inUse = false
        #expect(IntegrationText.offNote(off) == "Off. Hunts skip it.")
        #expect(IntegrationText.offNote(connected) == nil)
        var offUnconnected = notConnected
        offUnconnected.enabled = false
        #expect(IntegrationText.offNote(offUnconnected) == nil)
    }

    @Test func soulseekIsAlwaysSearchedFirst() {
        #expect(IntegrationText.soulseekFirst == "Always searched first")
    }

    @Test func menuItemsSayWhatTheyDo() {
        #expect(IntegrationText.Action.check.title == "Check")
        #expect(IntegrationText.Action.disconnect.title == "Disconnect")
        #expect(IntegrationText.Action.moveUp.title == "Move up")
    }
}
