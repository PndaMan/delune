import Foundation

// Settings › Server › Services: every outside service delune uses, and a live Test for each
// (web: services-panel.tsx). Snake_case on the wire, `unknown` enum cases.

enum ServiceState: String, Codable, Sendable {
    case connected, notSetUp = "not-set-up", failing, unknown
    init(from decoder: any Decoder) throws {
        self = ServiceState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

/// `GET /services`, one row, and what `POST /services/{id}/test` answers.
struct ServiceStatus: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var name: String
    var state: ServiceState
    /// Why it's failing, or what a test found. Never an address or a key.
    var reason: String?
    var checkedAt: Int64?

    /// The line under the row: a test's result when there is one, else the reason and when,
    /// only while it's failing. Nil when it's fine.
    func line(tested: ServiceStatus?, now: Date = Date()) -> String? {
        if let tested { return tested.reason }
        guard state == .failing else { return nil }
        let reason = self.reason ?? "Not working"
        guard let at = checkedAt else { return reason }
        return "\(reason), \(When.short(at, now: now))"
    }
}

extension DeluneAPI {
    func services() async throws -> [ServiceStatus] { try await get("/services") }

    func testService(_ id: String) async throws -> ServiceStatus {
        let escaped = id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? id
        return try await send("POST", "/services/\(escaped)/test")
    }
}
