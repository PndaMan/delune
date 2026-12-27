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

    @Test func theServersAnswerShowsInEveryState() {
        var expired = connected
        expired.state = "needs-reconnect"
        expired.lastError = "Deezer said the login has expired"
        #expect(IntegrationText.state(expired) == "Needs reconnecting")
        #expect(IntegrationText.problem(expired) == "Deezer said the login has expired")

        var failed = notConnected
        failed.credentialSet = true
        failed.lastError = "Couldn't reach Qobuz"
        #expect(IntegrationText.problem(failed) == "Couldn't reach Qobuz")

        // A failed check keeps the service connected and says why; a good one clears it.
        var stillConnected = connected
        stillConnected.lastError = "Deezer didn't answer"
        #expect(IntegrationText.state(stillConnected).hasPrefix("Connected as "))
        #expect(IntegrationText.problem(stillConnected) == "Deezer didn't answer")
        #expect(IntegrationText.problem(connected) == nil)
        var blank = connected
        blank.lastError = ""
        #expect(IntegrationText.problem(blank) == nil)
    }

    @Test func aSavedLoginThatFailedItsCheckSaysSo() {
        var failed = notConnected
        failed.credentialSet = true
        failed.lastError = "Couldn't reach Qobuz"
        failed.checkedAt = 1_766_000_000
        #expect(IntegrationText.state(failed) == "Check failed")

        var noReason = failed
        noReason.lastError = nil
        #expect(IntegrationText.state(noReason) == "Check failed", "checked once and not connected")

        var unchecked = notConnected
        unchecked.credentialSet = true
        unchecked.checkedAt = nil
        unchecked.lastError = nil
        #expect(IntegrationText.state(unchecked) == "Not checked yet")
        #expect(IntegrationText.state(notConnected) == "Not connected")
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

    @Test func onButExpiredSaysHuntsSkipItUntilReconnected() {
        var expired = connected
        expired.state = "needs-reconnect"
        expired.inUse = false
        #expect(IntegrationText.offNote(expired) == "On, but hunts skip it until it's reconnected")
        expired.enabled = false
        #expect(IntegrationText.offNote(expired) == nil)
    }

    @Test func onWithAFailedCheckSaysHuntsSkipItUntilItPasses() {
        var failed = notConnected
        failed.credentialSet = true
        failed.enabled = true
        failed.lastError = "Couldn't reach Qobuz"
        #expect(IntegrationText.offNote(failed) == "On, but hunts skip it until its check passes")
        failed.enabled = false
        #expect(IntegrationText.offNote(failed) == nil)
    }

    @Test func theSwitchNeedsAWorkingLogin() {
        #expect(IntegrationText.canSwitch(connected))
        #expect(!IntegrationText.canSwitch(notConnected), "no login: greyed, as on the web")
        var expired = connected
        expired.state = "needs-reconnect"
        #expect(!IntegrationText.canSwitch(expired))
        var failed = notConnected
        failed.credentialSet = true
        failed.lastError = "Couldn't reach Qobuz"
        #expect(IntegrationText.canSwitch(failed), "a saved login can still be switched")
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
