import MothKit

/// Moth (github.com/PndaMan/moth) records bugs on the phone of whoever builds delune. While it films the screen,
/// this gives it what the app was doing. It needs Moth on the same phone, signed by the same team: for anyone else
/// it looks for a key in the Keychain once, finds none, and does nothing more.
@MainActor enum MothLink {
    static func start() {
        // The report log writes its own line for each request, and MothKit already sees the requests.
        MothKit.start(name: "delune", skipping: ["report"])
        ReportLog.shared.setListener { event in
            switch event.kind {
            case .screen: MothKit.screen(event.name)
            case .phase: MothKit.log("app \(event.name)")
            case .error: MothKit.log([event.name, event.code].compactMap { $0 }.joined(separator: " "), level: .error)
            case .request: break
            }
        }
    }
}
