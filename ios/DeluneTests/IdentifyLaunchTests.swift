import Testing

@testable import Delune

/// The Identify control, the Action button and Siri run `OpenIdentifyIntent` in the app, which
/// hands the request to the router, even when the request comes before the router is ready.
@MainActor
@Suite(.serialized) struct IdentifyLaunchTests {
    @Test func aRequestBeforeLaunchWaitsForTheApp() {
        IdentifyLaunch.reset()
        defer { IdentifyLaunch.reset() }
        IdentifyLaunch.request()
        #expect(IdentifyLaunch.pending)

        var opened = 0
        IdentifyLaunch.attach { opened += 1 }
        #expect(opened == 1)
        #expect(!IdentifyLaunch.pending)
    }

    @Test func aRequestAfterLaunchOpensAtOnce() {
        IdentifyLaunch.reset()
        defer { IdentifyLaunch.reset() }
        var opened = 0
        IdentifyLaunch.attach { opened += 1 }
        #expect(opened == 0)

        IdentifyLaunch.request()
        IdentifyLaunch.request()
        #expect(opened == 2)
        #expect(!IdentifyLaunch.pending)
    }

    @Test func theLinkItOpensIsIdentify() {
        #expect(Destination.from(link: DeluneLink.identify.absoluteString) == .identify)
    }

    #if canImport(AppIntents)
    @Test func itRunsInTheApp() {
        #expect(OpenIdentifyIntent.supportedModes == .foreground)
    }
    #endif
}
