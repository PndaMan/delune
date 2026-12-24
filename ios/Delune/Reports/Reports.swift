import Foundation
#if canImport(UIKit)
import SwiftUI
import UIKit
#endif

/// What `POST /reports` takes.
struct NewReport: Codable, Sendable, Equatable {
    enum Trigger: String, Codable, Sendable { case screenshot, button }

    /// When it happened, in Unix seconds.
    var at: Int64
    var trigger: Trigger
    var app: ReportApp
    var screen: String?
    /// What the person wrote. The only words in a report.
    var note: String?
    var events: [ReportEvent]
    var crash: ReportCrash?
}

struct ReportApp: Codable, Sendable, Equatable {
    var version: String
    /// The build number, which TestFlight feedback names too.
    var build: String
    var system: String
    var device: String

    @MainActor static let current = ReportApp(
        version: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "",
        build: Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "",
        system: system,
        device: model
    )

    @MainActor private static var system: String {
        #if canImport(UIKit)
        "iOS \(UIDevice.current.systemVersion)"
        #else
        ProcessInfo.processInfo.operatingSystemVersionString
        #endif
    }

    /// `iPhone17,1`.
    private static var model: String {
        var info = utsname()
        uname(&info)
        return withUnsafeBytes(of: &info.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
    }
}

/// How often a screenshot sends a report: a few in a row are one problem.
struct ReportLimit: Sendable {
    static let gap: TimeInterval = 20
    static let window: TimeInterval = 10 * 60
    static let most = 6
    private var sent: [Date] = []

    mutating func allows(at now: Date) -> Bool {
        sent.removeAll { now.timeIntervalSince($0) >= Self.window }
        if let last = sent.last, now.timeIntervalSince(last) < Self.gap { return false }
        guard sent.count < Self.most else { return false }
        sent.append(now)
        return true
    }
}

/// Makes reports and gets them to the person's own server: by itself when a tester takes a screenshot
/// (that's how TestFlight feedback starts, and TestFlight can't carry a log), or from a button.
@MainActor
final class Reports {
    static let shared = Reports()

    /// What the app gives this folder.
    struct Host: Sendable {
        /// Signed in to a server, so a report has somewhere to go.
        var signedIn: @MainActor () -> Bool
        /// Whether a screenshot may send one: only for whoever runs the server, who reads them. nil when
        /// that isn't known yet.
        var byItself: @MainActor () -> Bool?
        var send: @MainActor (NewReport) async throws -> Void
        /// Worth sending again later: offline, or the server is busy.
        var isTransient: @MainActor (any Error) -> Bool
    }

    private let log: ReportLog
    private let folder: URL
    private var host: Host?
    private var limit = ReportLimit()
    private var flushing = false
    #if canImport(MetricKit)
    private var watcher: CrashWatcher?
    #endif

    private static let mostWaiting = 5
    private static let oldest: TimeInterval = 7 * 24 * 60 * 60

    nonisolated static var kept: URL {
        #if canImport(UIKit)
        .applicationSupportDirectory.appending(path: "Reports")
        #else
        .temporaryDirectory.appending(path: "Reports")
        #endif
    }

    init(log: ReportLog = .shared, folder: URL = Reports.kept, host: Host? = nil) {
        self.log = log
        self.folder = folder
        self.host = host
    }

    /// `automatic`: send a report for each screenshot.
    func start(automatic: Bool = Reports.isTestBuild, _ host: Host) {
        self.host = host
        #if canImport(UIKit) && canImport(MetricKit)
        watcher = CrashWatcher { [weak self] crash in
            Task { @MainActor in self?.lastCrash = crash }
        }
        guard automatic else { return }
        NotificationCenter.default.addObserver(
            forName: UIApplication.userDidTakeScreenshotNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.screenshotTaken() }
        }
        #endif
    }

    /// A TestFlight or debug build. App Store builds have another receipt; ad hoc and sideloaded ones carry
    /// the provisioning profile that TestFlight and the App Store strip.
    static let isTestBuild: Bool = {
        #if DEBUG
        true
        #else
        isTestFlight(
            receipt: Bundle.main.appStoreReceiptURL?.lastPathComponent,
            hasProfile: Bundle.main.path(forResource: "embedded", ofType: "mobileprovision") != nil)
        #endif
    }()

    nonisolated static func isTestFlight(receipt: String?, hasProfile: Bool) -> Bool {
        receipt == "sandboxReceipt" && !hasProfile
    }

    // MARK: Making one

    func make(_ trigger: NewReport.Trigger, note: String? = nil, now: Date = Date()) -> NewReport {
        let note = note?.trimmingCharacters(in: .whitespacesAndNewlines)
        return NewReport(
            at: Int64(now.timeIntervalSince1970), trigger: trigger, app: .current, screen: log.screen,
            note: note?.isEmpty == false ? note : nil, events: log.events(now: now), crash: lastCrash)
    }

    func screenshotTaken(now: Date = Date()) {
        guard let host, host.signedIn(), host.byItself() != false, limit.allows(at: now) else { return }
        wait(make(.screenshot, now: now))
        Task { await flush() }
    }

    enum Sent { case now, later }

    /// The button. `later`: it goes by itself once the server can be reached. Throws a refusal.
    func send(note: String) async throws -> Sent {
        guard let host else { return .later }
        let report = make(.button, note: note)
        do {
            try await host.send(report)
            sent(report)
            return .now
        } catch where host.isTransient(error) {
            wait(report)
            return .later
        }
    }

    // MARK: Waiting ones

    private var waitingFile: URL { folder.appending(path: "waiting.json") }
    private var crashFile: URL { folder.appending(path: "crash.json") }

    var waiting: [NewReport] {
        get { read([NewReport].self, waitingFile) ?? [] }
        set { write(newValue.isEmpty ? nil : newValue, waitingFile) }
    }

    /// The last crash or hang iOS told the app about, until a report has taken it along.
    var lastCrash: ReportCrash? {
        get { read(ReportCrash.self, crashFile) }
        set { write(newValue, crashFile) }
    }

    private func wait(_ report: NewReport) {
        waiting = Array((waiting + [report]).suffix(Self.mostWaiting))
        if report.crash != nil { lastCrash = nil }
    }

    private func sent(_ report: NewReport) {
        if let crash = report.crash, crash == lastCrash { lastCrash = nil }
    }

    /// Send what's waiting. Called when the server can be reached again.
    func flush(now: Date = Date()) async {
        guard let host, host.signedIn(), !flushing else { return }
        flushing = true
        defer { flushing = false }
        while let report = waiting.first {
            // Taken before the server said who this is.
            let mine = report.trigger == .button ? true : host.byItself()
            guard let mine else { return }
            if mine, now.timeIntervalSince1970 - TimeInterval(report.at) < Self.oldest {
                do {
                    try await host.send(report)
                } catch where host.isTransient(error) {
                    return
                } catch {
                    // Refused (an older server, say): the same report would be refused again.
                }
            }
            waiting.removeAll { $0 == report }
        }
    }

    /// Signed out or moved to another server: what's left was for the one before.
    func forgetWaiting() { waiting = [] }

    private func read<T: Decodable>(_ type: T.Type, _ file: URL) -> T? {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode(type, from: $0) }
    }

    private func write(_ value: (some Encodable)?, _ file: URL) {
        guard let value, let data = try? JSONEncoder().encode(value) else {
            try? FileManager.default.removeItem(at: file)
            return
        }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        #if canImport(UIKit)
        let options: Data.WritingOptions = [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
        #else
        let options: Data.WritingOptions = .atomic
        #endif
        try? data.write(to: file, options: options)
    }
}

#if canImport(UIKit)
extension View {
    /// Names this screen in problem reports. A fixed name, never what's on it.
    func reportScreen(_ name: String) -> some View {
        onAppear { ReportLog.shared.opened(screen: name) }
    }

    /// The same for a pushed page: `stack` and the route's case, without what it holds.
    func reportScreen(_ stack: String, _ route: some Hashable) -> some View {
        reportScreen("\(stack)/\(ReportLog.caseName(route))")
    }

    /// The same for a sheet. The screen under it is the one showing again once it closes.
    func reportSheet(_ name: String) -> some View { modifier(ReportedSheet(name: "sheet/\(name)")) }
}

private struct ReportedSheet: ViewModifier {
    let name: String
    @State private var under: String?

    func body(content: Content) -> some View {
        content
            .onAppear {
                if ReportLog.shared.screen != name { under = ReportLog.shared.screen }
                ReportLog.shared.opened(screen: name)
            }
            .onDisappear {
                if let under, ReportLog.shared.screen == name { ReportLog.shared.opened(screen: under) }
            }
    }
}
#endif
