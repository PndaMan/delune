import Foundation
import Testing

@testable import Delune

@Suite struct ServicesTests {
    private let json = #"""
    [{"id":"navidrome","name":"Navidrome","state":"connected","reason":null,"checked_at":100},
     {"id":"ticketmaster","name":"Ticketmaster","state":"failing","reason":"Ticketmaster refused the key","checked_at":100},
     {"id":"soulseek","name":"Soulseek","state":"not-set-up","reason":null,"checked_at":null},
     {"id":"later","name":"Later","state":"something-new","reason":null,"checked_at":null}]
    """#

    @Test func servicesDecodeWithUnknownStatesKept() throws {
        let services = try APIClient.decoder.decode([ServiceStatus].self, from: Data(json.utf8))
        #expect(services.map(\.state) == [.connected, .failing, .notSetUp, .unknown])
        #expect(services[0].checkedAt == 100)
    }

    @Test func onlyAFailureOrATestHasALine() throws {
        let services = try APIClient.decoder.decode([ServiceStatus].self, from: Data(json.utf8))
        let now = Date(timeIntervalSince1970: 100 + 5 * 60)
        #expect(services[0].line(tested: nil, now: now) == nil)
        #expect(services[2].line(tested: nil, now: now) == nil)
        #expect(services[1].line(tested: nil, now: now) == "Ticketmaster refused the key, 5 min ago")
        var tested = services[1]
        tested.state = .connected
        tested.reason = "Working"
        #expect(services[1].line(tested: tested, now: now) == "Working")
    }
}
