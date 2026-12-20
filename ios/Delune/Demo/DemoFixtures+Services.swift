import Foundation

/// Demo answers for Settings › Server › Services: most connected, Ticketmaster failing, and
/// Last.fm's test coming back fine.
extension DemoFixtures {
    static var servicesRoutes: [Route] {
        [
            Route(method: "GET", pattern: ["services"]) { _ in .ok(services) },
            Route(method: "POST", pattern: ["services", ":id", "test"]) { request in
                guard var service = services.first(where: { $0.id == request.segments[1] }) else {
                    return .failure(404, "no-such-service", "There's no such service.")
                }
                service.state = service.id == "ticketmaster" ? .failing : .connected
                service.reason = service.id == "ticketmaster" ? "Ticketmaster refused the key" : "Working"
                service.checkedAt = now
                return .ok(service)
            },
        ]
    }

    static let services: [ServiceStatus] = [
        ServiceStatus(id: "navidrome", name: "Navidrome", state: .connected, checkedAt: ago(minutes: 2)),
        ServiceStatus(id: "soulseek", name: "Soulseek", state: .connected, checkedAt: now),
        ServiceStatus(id: "musicbrainz", name: "MusicBrainz", state: .connected, checkedAt: ago(minutes: 2)),
        ServiceStatus(id: "deezer", name: "Deezer", state: .connected, checkedAt: ago(minutes: 2)),
        ServiceStatus(id: "lastfm", name: "Last.fm", state: .connected, checkedAt: ago(minutes: 2)),
        ServiceStatus(id: "listenbrainz", name: "ListenBrainz", state: .connected, checkedAt: ago(minutes: 2)),
        ServiceStatus(id: "ntfy", name: "ntfy", state: .connected, checkedAt: ago(minutes: 40)),
        ServiceStatus(id: "apns", name: "iPhone push", state: .connected, checkedAt: ago(minutes: 2)),
        ServiceStatus(
            id: "ticketmaster", name: "Ticketmaster", state: .failing, reason: "Ticketmaster refused the key",
            checkedAt: ago(minutes: 12)
        ),
        ServiceStatus(id: "external", name: "yt-dlp", state: .connected, checkedAt: ago(minutes: 2)),
    ]
}
