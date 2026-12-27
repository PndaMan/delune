import Foundation
import Synchronization
import Testing

@testable import Delune

@Suite struct ReportLogTests {
    private func log() -> ReportLog {
        let log = ReportLog()
        log.setWords(APIClient.pathWords)
        return log
    }

    @Test func aRequestKeepsItsPatternAndNothingPrivate() throws {
        let log = log()
        let client = APIClient(base: URL(string: "https://nd.example/delune")!, token: "s3cr3t")
        let search = client.request("GET", "/search", query: [URLQueryItem(name: "q", value: "paper lanterns")])
        let album = client.request("GET", "/soulseek/users/\("Paper/Lanterns".pathEscaped)/folder")
        for request in [search, album] {
            let url = try #require(request.url)
            log.ended(log.began("GET", url.path(percentEncoded: true)), status: 200)
        }
        log.ended(log.began("GET", "https://nd.example/rest/ping?t=s3cr3t"), code: "url-1001")
        #expect(log.events().map(\.name) == ["/search", "/soulseek/users/*/folder", "/*/*/*/*"])
        let sent = String(decoding: try APIClient.encoder.encode(log.events()), as: UTF8.self).lowercased()
        for word in ["paper", "lanterns", "s3cr3t", "nd.example"] { #expect(!sent.contains(word), "\(word)") }
    }

    @Test func theLogKeepsTheLastTwoHundred() {
        let log = log()
        for n in 0..<250 { log.opened(screen: n.isMultiple(of: 2) ? "downloads" : "search") }
        #expect(log.events().count == ReportLog.kept)
        #expect(log.events().last?.name == "search")
    }

    @Test func refreshingTheSameListsCountsInsteadOfFillingUp() {
        let log = log()
        for _ in 0..<50 {
            log.ended(log.began("GET", "/downloads"), status: 200)
            log.ended(log.began("GET", "/hunts"), status: 200)
        }
        #expect(log.events().map(\.count) == [50, 50])
        log.ended(log.began("GET", "/hunts"), status: 502)
        log.ended(log.began("GET", "/hunts"), status: 502)
        #expect(log.events().count == 4, "each failure is its own line")
    }

    @Test func aRequestStillWaitingIsThereWithHowLong() throws {
        let log = log()
        let ticket = log.began("GET", "/hunts")
        let waiting = try #require(log.events(now: Date(timeIntervalSinceNow: 9)).last)
        #expect(waiting.status == nil && waiting.code == nil)
        #expect((waiting.ms ?? 0) >= 8900)
        log.ended(ticket, status: 200)
        log.ended(ticket, status: 200)
        #expect(log.events().count == 1, "it ends once")
    }

    @Test func aListenerHearsEachEventAsItHappens() {
        let log = log()
        let heard = Mutex<[ReportEvent]>([])
        log.setListener { event in heard.withLock { $0.append(event) } }
        log.opened(screen: "library")
        for status in [200, 200, 500] { log.ended(log.began("GET", "/hunts"), status: status) }
        log.ended(log.began("GET", "/library/cover/al-1"), status: 200, quiet: true)
        #expect(heard.withLock { $0.map(\.status) } == [nil, 200, 200, 500], "each on its own, though the log counts them up")
    }

    @Test func picturesOnlyShowWhenTheyFail() {
        let log = log()
        log.ended(log.began("GET", "/library/cover/al-1"), status: 200, quiet: true)
        log.ended(log.began("GET", "/library/cover/al-1"), code: "cancelled", quiet: true)
        #expect(log.events().isEmpty)
        log.ended(log.began("GET", "/library/cover/al-1"), status: 404, quiet: true)
        #expect(log.events().first?.name == "/library/cover/*")
    }

    @Test func askingWhetherReportsAreKeptIsNoError() {
        let log = log()
        log.ended(log.began("GET", "/reports/check"), status: 403)
        #expect(log.events().isEmpty)
    }

    @Test func anErrorIsNamedByWhereItWasShown() {
        let log = log()
        log.showed(error: "offline", file: "Delune/DownloadsView.swift", line: 120)
        log.showed(error: "offline", file: "Delune/DownloadsView.swift", line: 120)
        #expect(log.events().map(\.name) == ["DownloadsView.swift:120"])
        #expect(log.events().first?.count == 2)
    }

    @Test func anUnreadableAnswerNamesTheFieldAndNoData() {
        struct Row: Decodable { var bySong: [String: [Int]] }
        let log = log()
        do {
            _ = try JSONDecoder().decode(Row.self, from: Data(#"{"bySong":{"Paper Lanterns":[1,"x"]}}"#.utf8))
        } catch {
            log.unreadable(Row.self, error)
        }
        #expect(log.events().first?.code == "Row.bySong._._")
    }

    @Test func aScreenIsItsRouteWithoutWhatItHolds() {
        #expect(ReportLog.caseName(SettingsRoute.person("sam")) == "person")
        #expect(ReportLog.caseName(SettingsRoute.libraryHub) == "libraryHub")
        #expect(ReportLog.caseName(SearchRoute.artist("Paper Lanterns")) == "artist")
        #expect(ReportLog.caseName(ExploreRoute.shelf("s1", "For Sam")) == "shelf")
    }
}

@MainActor
@Suite struct ReportSendingTests {
    /// A server that answers with `failure`, or takes the report.
    @MainActor final class Server {
        var failure: APIError?
        var got: [NewReport] = []
        var admin: Bool? = true
    }

    private func reports(_ server: Server, signedIn: Bool = true) -> Reports {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        return Reports(log: ReportLog(), folder: folder, host: Reports.Host(
            signedIn: { signedIn },
            byItself: { server.admin },
            send: { report in
                if let failure = server.failure { throw failure }
                server.got.append(report)
            },
            isTransient: { APIError.isTransient($0) }
        ))
    }

    private let crash = ReportCrash(kind: .crash, at: 5, build: "30", reason: "signal 11", image: nil, frames: ["Delune+1"])

    @Test func aScreenshotOfflineWaitsAndGoesOnce() async {
        let server = Server()
        server.failure = .offline
        let reports = reports(server)
        reports.lastCrash = crash
        reports.screenshotTaken()
        await reports.flush()
        #expect(reports.waiting.count == 1 && server.got.isEmpty)
        #expect(reports.lastCrash == nil, "it travels with the waiting report")
        server.failure = nil
        await reports.flush()
        await reports.flush()
        #expect(server.got.count == 1 && reports.waiting.isEmpty)
        #expect(server.got.first?.trigger == .screenshot && server.got.first?.crash == crash)
    }

    @Test func onlyWhoRunsTheServerSendsForAScreenshot() async throws {
        let server = Server()
        server.admin = false
        let member = reports(server)
        member.screenshotTaken()
        await member.flush()
        #expect(member.waiting.isEmpty && server.got.isEmpty)
        #expect(try await member.send(note: "Covers are gone") == .now, "the button is everyone's")

        // Just opened: it waits until the server has said who this is.
        for (admin, sent) in [(false, 0), (true, 1)] {
            let server = Server()
            server.admin = nil
            let reports = reports(server)
            reports.screenshotTaken()
            await reports.flush()
            #expect(reports.waiting.count == 1 && server.got.isEmpty)
            server.admin = admin
            await reports.flush()
            #expect(reports.waiting.isEmpty && server.got.count == sent)
        }
    }

    @Test func screenshotsAreLimitedAndNeedASignIn() {
        let server = Server()
        server.failure = .offline
        let away = reports(server, signedIn: false)
        away.screenshotTaken()
        #expect(away.waiting.isEmpty)

        var limit = ReportLimit()
        let start = Date(timeIntervalSince1970: 1000)
        // 0 s, then 5 s after it, then every 25 s, then long after.
        let taken = ([0, 5] + (1...20).map { Double($0) * 25 } + [2000]).map { limit.allows(at: start + $0) }
        #expect(taken.first == true && taken[1] == false, "a few in a row are one problem")
        #expect(taken.dropLast().count { $0 } == ReportLimit.most)
        #expect(taken.last == true)
    }

    @Test func theButtonSaysWhetherItWent() async throws {
        let server = Server()
        let reports = reports(server)
        #expect(try await reports.send(note: "  Covers are gone \n") == .now)
        #expect(server.got.first?.note == "Covers are gone")
        server.failure = .offline
        #expect(try await reports.send(note: "") == .later)
        #expect(reports.waiting.first?.note == nil && reports.waiting.count == 1)
        server.failure = .server(status: 403, code: "not-allowed", message: "No.")
        await #expect(throws: APIError.self) { try await reports.send(note: "") }
    }

    @Test func aReportAnOlderServerRefusesIsDropped() async {
        let server = Server()
        server.failure = .offline
        let reports = reports(server)
        reports.screenshotTaken()
        await reports.flush()
        server.failure = .server(status: 404, code: APIError.outdatedServer, message: "")
        await reports.flush()
        #expect(reports.waiting.isEmpty)
    }

    @Test func onlyTestFlightBuildsCountAsTestFlight() {
        #expect(Reports.isTestFlight(receipt: "sandboxReceipt", hasProfile: false))
        #expect(!Reports.isTestFlight(receipt: "receipt", hasProfile: false), "App Store")
        #expect(!Reports.isTestFlight(receipt: "sandboxReceipt", hasProfile: true), "sideloaded or ad hoc")
        #expect(!Reports.isTestFlight(receipt: nil, hasProfile: true))
    }

    @Test func aReportReadsAsTheServerExpects() throws {
        let log = ReportLog()
        log.opened(screen: "downloads")
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        let report = Reports(log: log, folder: folder).make(.button, note: "x")
        let json = String(decoding: try APIClient.encoder.encode(report), as: UTF8.self)
        #expect(json.contains(#""at_ms":"#) && json.contains(#""trigger":"button""#) && json.contains(#""screen":"downloads""#))
    }

    @Test func aServerWithoutReportsHidesTheButton() async {
        #expect(APIClient.failure(status: 404, data: Data()).needsNewerServer)
        #expect(await DemoAPI(latency: .zero).keepsReports() == true)
    }

    @Test func theCallStackIsTheThreadThatCrashed() {
        let json = #"""
        {"callStacks":[
          {"threadAttributed":false,"callStackRootFrames":[{"binaryName":"UIKitCore","offsetIntoBinaryTextSegment":1}]},
          {"threadAttributed":true,"callStackRootFrames":[{"binaryName":"libswiftCore.dylib","offsetIntoBinaryTextSegment":7,
            "subFrames":[{"binaryName":"Delune","binaryUUID":"AB-1","offsetIntoBinaryTextSegment":4711}]}]}]}
        """#
        let stack = CallStack(Data(json.utf8), app: "Delune")
        #expect(stack.frames == ["libswiftCore.dylib+7", "Delune+4711"])
        #expect(stack.image == "AB-1")
        #expect(CallStack(Data("nonsense".utf8)).frames.isEmpty)
    }
}
