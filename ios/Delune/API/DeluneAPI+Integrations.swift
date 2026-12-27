import Foundation

// Settings → Integrations: Deezer, Qobuz, Tidal and YouTube Music with the admin's own account,
// fetched through the downloader program the server runs (web: lib/integrations.ts). The login
// is write-only: it's never sent back, only `credentialSet` and the state the last check left.

/// The account the downloader's last check found.
struct IntegrationAccount: Codable, Sendable, Equatable {
    var account: String
    var plan: String? = nil
    /// Nil when the downloader didn't say.
    var lossless: Bool? = nil
}

/// The downloader's arguments per action, one per entry.
struct IntegrationArgs: Codable, Sendable, Equatable {
    var check: [String]
    var fetch: [String]
    var login: [String]? = nil
}

/// `GET /api/v1/integrations`, one service.
struct Integration: Codable, Sendable, Equatable, Identifiable {
    var provider: String
    var name: String
    var enabled: Bool
    /// "not-connected", "connected" or "needs-reconnect".
    var state: String
    var credentialSet: Bool
    var account: IntegrationAccount? = nil
    var checkedAt: Int64? = nil
    var lastError: String? = nil
    /// "line", "lines" (cookies.txt) or "sign-in" (Tidal).
    var credentialKind: String
    var program: String
    var args: IntegrationArgs
    var perDay: Int
    var usedToday: Int
    /// Its place after Soulseek, from 1.
    var position: Int
    /// Switched on and connected: hunts use it.
    var inUse: Bool

    var id: String { provider }
}

/// `PUT /api/v1/integrations/{provider}`: what to change; nil stays as it is. `credential` is
/// write-only and checked straight away; "" forgets it.
struct IntegrationUpdate: Encodable, Sendable, Equatable {
    var enabled: Bool? = nil
    var program: String? = nil
    var args: IntegrationArgs? = nil
    var perDay: Int? = nil
    var credential: String? = nil
}

/// "Sign in with Tidal": the page to open and the code to enter there.
struct IntegrationLogin: Codable, Sendable, Equatable {
    /// "idle", "waiting", "done" or "failed".
    var state: String
    var open: String? = nil
    var code: String? = nil
    var error: String? = nil
}

/// An integration as `/session` shows it to people who may fetch with it.
struct IntegrationDownloader: Codable, Sendable, Equatable, Hashable {
    var provider: String
    var name: String
}

private struct IntegrationOrderBody: Encodable, Sendable {
    var order: [String]
}

// MARK: - Endpoints

extension DeluneAPI {
    func integrations() async throws -> [Integration] {
        try await get("/integrations")
    }

    func saveIntegration(_ provider: String, _ update: IntegrationUpdate) async throws -> Integration {
        try await send("PUT", "/integrations/\(provider)", body: update)
    }

    func checkIntegration(_ provider: String) async throws -> Integration {
        try await send("POST", "/integrations/\(provider)/check")
    }

    func disconnectIntegration(_ provider: String) async throws -> Integration {
        try await send("DELETE", "/integrations/\(provider)/credential")
    }

    func orderIntegrations(_ order: [String]) async throws -> [Integration] {
        try await send("PUT", "/integrations/order", body: IntegrationOrderBody(order: order))
    }

    func startIntegrationLogin(_ provider: String) async throws -> IntegrationLogin {
        try await send("POST", "/integrations/\(provider)/login")
    }

    func integrationLogin(_ provider: String) async throws -> IntegrationLogin {
        try await get("/integrations/\(provider)/login")
    }

    /// "Fetch with Deezer" for a hunt waiting on Soulseek.
    func fetchHuntWith(_ huntID: String, provider: String) async throws -> Hunt {
        try await send("POST", "/hunts/\(huntID.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? huntID)/integrations/\(provider)")
    }
}

// MARK: - Words

/// What Settings → Integrations says about a service, the same as the web (`stateLine`, `HOW_TO`).
enum IntegrationText {
    static func state(_ i: Integration) -> String {
        if i.state == "needs-reconnect" { return "Needs reconnecting" }
        guard i.state == "connected", let account = i.account else {
            return i.credentialSet ? "Not checked yet" : "Not connected"
        }
        var parts = ["Connected as \(account.account)"]
        if let plan = account.plan, !plan.isEmpty { parts.append(plan) }
        switch account.lossless {
        case true?: parts.append("lossless")
        case false?: parts.append("lossless not on this plan")
        case nil: break
        }
        return parts.joined(separator: " · ")
    }

    static func howTo(_ provider: String) -> String? {
        switch provider {
        case "deezer":
            "Sign in at deezer.com in a browser, open the developer tools, then Storage (or Application) → Cookies → deezer.com, and copy the value of arl."
        case "qobuz":
            "Sign in at play.qobuz.com, open the developer tools, then Storage (or Application) → Local storage, open localuser, and paste its id and token as id:token."
        case "tidal":
            "Sign in with Tidal opens Tidal's page with a code to enter. You can also paste a login your downloader gave you."
        case "youtube-music":
            "Sign in at music.youtube.com, export its cookies with a cookies.txt browser extension, and paste the whole file."
        default: nil
        }
    }

    /// The order with `provider` moved `by` places (−1 up, 1 down), staying in bounds.
    static func moved(_ order: [String], _ provider: String, by: Int) -> [String] {
        var next = order
        guard let at = next.firstIndex(of: provider), next.indices.contains(at + by) else { return next }
        next.swapAt(at, at + by)
        return next
    }
}
