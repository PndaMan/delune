import Foundation
import Testing

@testable import Delune

// MARK: - Library area: request bodies and fixtures

@Suite struct LibraryBodyTests {
    private func json(_ value: some Encodable) throws -> [String: Any] {
        let data = try APIClient.encoder.encode(value)
        return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    }

    @Test func declineWithoutReasonSendsNull() throws {
        let body = try json(RequestDecision(approve: false, reason: nil))
        #expect(body["approve"] as? Bool == false)
        #expect(body["reason"] is NSNull)
        #expect(try json(RequestDecision(approve: false, reason: "dupe"))["reason"] as? String == "dupe")
    }

    @Test func emptyAlertChannelsClearOnTheServer() throws {
        let body = try json(AlertSettingsUpdate(ntfy: "", discord: nil, muted: ["hunt-found"]))
        #expect(body["ntfy"] is NSNull)
        #expect(body["discord"] is NSNull)
        #expect(body["muted"] as? [String] == ["hunt-found"])
    }

    @Test func sharingSettingsKeepTheirSnakeCaseKeys() throws {
        let settings: [String: JSONValue] = ["speed_limit_kib": .int(512), "refuse_leechers": .bool(true), "slots": .null]
        let data = try JSONEncoder().encode(settings)
        let object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(object["speed_limit_kib"] as? Int == 512)
        #expect(object["refuse_leechers"] as? Bool == true)
        #expect(object["slots"] is NSNull)
        #expect(try JSONDecoder().decode([String: JSONValue].self, from: data) == settings)
    }

    @Test func faultyNeedsABlockAndFaults() {
        let report = ReviewReport(
            albumArtist: "A", album: "B", year: nil, tracks: [], cover: nil, warnings: [], conflicts: [],
            libraryDir: nil, blockedReason: "Tracks are missing")
        #expect(ReviewCheck(report: report, faults: ["missing-tracks"]).faulty)
        #expect(!ReviewCheck(report: report, faults: []).faulty)
        var clean = report
        clean.blockedReason = nil
        #expect(!ReviewCheck(report: clean, faults: ["missing-tracks"]).faulty)
    }

    @Test func firstNames() {
        #expect("maya".firstName == "Maya")
        #expect("".firstName == "")
    }
}

@Suite struct LibraryFixtureTests {
    let api = DemoAPI(latency: .zero)

    @Test func settingsFixturesDecode() async throws {
        let diagnostics = try await api.diagnostics()
        #expect(!diagnostics.checks.isEmpty)
        let people = try await api.people()
        #expect(people.people.contains { $0.username == "maya" })
        let sharing = try await api.sharing()
        #expect(sharing.number("slots") != nil)
        #expect(try await !api.sources().isEmpty)
        #expect(try await api.serverSetup().libraryDir != nil)
        #expect(try await api.portMapping()?.state == "mapped")
        #expect(try await !api.devices().isEmpty)
        #expect(try await api.pairCode(server: nil).code.isEmpty == false)
        _ = try await api.automation()
        _ = try await api.importOptions()
        #expect(try await api.libraryOptions() == LibraryOptions(autoFix: false), "off unless an admin turns it on")
        #expect(try await api.setLibraryOptions(LibraryOptions(autoFix: true)).autoFix)
        _ = try await api.alertSettings()
    }

    @Test func requestsCanBeDecided() async throws {
        let pending = try #require(try await api.requests().first { $0.status == .pending })
        _ = try await api.decideRequest(pending.id, approve: true, reason: nil)
    }
}

// MARK: - Deletes

/// Every delete leaves at once, comes back with an alert if the server says no, and counts a 404
/// as done. (Serialized: they share `Removals.shared`.)
@MainActor
@Suite(.serialized) struct RemovalTests {
    @Test func aRefusedDeletePutsTheRowBackAndSaysWhy() async {
        var rows = ["a", "b"]
        let before = rows
        let gone = await Removals.shared.run(
            "Couldn't delete", id: "a",
            take: { rows.removeAll { $0 == "a" } },
            putBack: { rows = before }
        ) {
            #expect(rows == ["b"], "gone before the server answers")
            #expect(!Removals.shared.keeps("a"), "a refresh now leaves it out")
            throw APIError.server(status: 500, code: "boom", message: "The disk is read-only.")
        }
        #expect(!gone)
        #expect(rows == before)
        #expect(Removals.shared.keeps("a"))
        // An error toast, not an alert (simplicity audit S26).
        #expect(Toasts.shared.current?.tone == .error)
        #expect(Toasts.shared.current?.message == "Couldn't delete. The disk is read-only.")
        Toasts.shared.dismiss()
    }

    @Test func alreadyGoneCountsAsDone() async {
        var rows = ["a"]
        let gone = await Removals.shared.run(
            "Couldn't delete", id: "a",
            take: { rows.removeAll() },
            putBack: { rows = ["a"] }
        ) {
            throw APIError.server(status: 404, code: "no-such-download", message: "That download doesn't exist.")
        }
        #expect(gone)
        #expect(rows.isEmpty)
        #expect(Toasts.shared.current?.message.hasPrefix("Couldn't delete") != true)
    }

    @Test func demoDeletesStick() async throws {
        let api = DemoAPI(latency: .zero)
        let id = "job-sable"
        try await api.removeDownload(id)
        #expect(try await api.downloads().contains { $0.id == id } == false)
    }
}
