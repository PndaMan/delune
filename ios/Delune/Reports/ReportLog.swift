import Foundation
#if canImport(os)
import os
#endif
import Synchronization

// What a problem report is made of. This folder imports nothing from the rest of the app, so another
// app can take it as it is: give it the words its API paths use (`ReportLog.words`) and a way to send
// (`Reports.start`). docs/book/src/use/problem-reports.md says what a report holds.

/// One thing that happened. Times, codes and path patterns: never a title, a name, an address, what was
/// typed or what a message said.
struct ReportEvent: Codable, Sendable, Equatable {
    enum Kind: String, Codable, Sendable { case screen, request, error, phase }

    /// Unix milliseconds.
    var atMs: Int64
    var kind: Kind
    /// The screen, the path's pattern, the file and line that showed an error, or the app's phase.
    var name: String
    var method: String?
    var status: Int?
    /// How long a request took, or has been waiting.
    var ms: Int?
    var code: String?
    /// How many times in a row, when more than once.
    var count: Int?
}

/// The last couple of hundred events, in memory, and each one in the phone's own log (Console, sysdiagnose).
final class ReportLog: Sendable {
    static let shared = ReportLog()
    static let kept = 200

    private struct State {
        var events: [ReportEvent] = []
        /// Requests with no answer yet, by ticket.
        var waiting: [Int: ReportEvent] = [:]
        var nextTicket = 0
        var screen: String?
        var words: Set<String> = []
        var listener: Listener?
    }

    /// Hears every event as it happens.
    typealias Listener = @Sendable (ReportEvent) -> Void

    private let state = Mutex(State())
    #if canImport(os)
    private let logger = Logger(subsystem: Bundle.main.bundleIdentifier ?? "app", category: "report")
    #endif

    /// The fixed words in the server's paths. Any other part of a path (an id, a name, a word missing here)
    /// is logged as `*`.
    func setWords(_ words: Set<String>) { state.withLock { $0.words = words } }

    /// Set once, at launch.
    func setListener(_ listener: @escaping Listener) { state.withLock { $0.listener = listener } }

    /// The screen that opened last.
    var screen: String? { state.withLock { $0.screen } }

    /// Everything kept, oldest first, with the requests still waiting at the end.
    func events(now: Date = Date()) -> [ReportEvent] {
        state.withLock { state in
            let waiting = state.waiting.values.sorted { $0.atMs < $1.atMs }.map { event in
                var event = event
                event.ms = Int(max(0, Self.millis(now) - event.atMs))
                return event
            }
            return Array((state.events + waiting).suffix(Self.kept))
        }
    }

    // MARK: What happened

    /// A screen came up. The same one again (back from a sheet) isn't news.
    func opened(screen name: String) {
        let isNew = state.withLock { state in
            guard state.screen != name else { return false }
            state.screen = name
            return true
        }
        if isNew { add(ReportEvent(atMs: Self.millis(), kind: .screen, name: name)) }
    }

    func phase(_ name: String) { add(ReportEvent(atMs: Self.millis(), kind: .phase, name: name)) }

    /// An error someone saw, named by where in the code it was shown, as `DownloadsView.swift:120`: the
    /// message itself may hold a title.
    func showed(error code: String?, file: StaticString, line: UInt) {
        let place = "\(file)".split(separator: "/").last.map(String.init) ?? "\(file)"
        add(ReportEvent(atMs: Self.millis(), kind: .error, name: "\(place):\(line)", code: code))
    }

    /// An answer the app couldn't read: which type, and where in it.
    func unreadable(_ type: Any.Type, _ error: any Error) {
        var path = [String(describing: type)]
        let context: DecodingError.Context? = switch error as? DecodingError {
        case .typeMismatch(_, let context), .valueNotFound(_, let context), .dataCorrupted(let context): context
        case .keyNotFound(let key, let context): Self.missing(key, in: context)
        default: nil
        }
        for key in context?.codingPath ?? [] {
            // Only the app's own `CodingKeys` name fields; in a dictionary the key is data.
            let named = String(describing: Swift.type(of: key)).hasSuffix("Keys")
            path.append(key.intValue != nil || !named ? "_" : key.stringValue)
        }
        // `Hunt.options._.size`.
        let place = path.joined(separator: ".").filter { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "." || $0 == "_") }
        add(ReportEvent(atMs: Self.millis(), kind: .error, name: "decoding", code: String(place.suffix(64))))
    }

    private static func missing(_ key: any CodingKey, in context: DecodingError.Context) -> DecodingError.Context {
        DecodingError.Context(codingPath: context.codingPath + [key], debugDescription: "")
    }

    // MARK: Requests

    /// A request is on its way; `ended` with what this returns once it's over, however it ends.
    func began(_ method: String, _ path: String) -> Int {
        state.withLock { state in
            state.nextTicket += 1
            state.waiting[state.nextTicket] = ReportEvent(
                atMs: Self.millis(), kind: .request, name: Self.pattern(path, words: state.words), method: method)
            return state.nextTicket
        }
    }

    /// `quiet`: only worth keeping if it failed (pictures come by the dozen).
    func ended(_ ticket: Int, status: Int? = nil, code: String? = nil, quiet: Bool = false) {
        guard var event = state.withLock({ $0.waiting.removeValue(forKey: ticket) }) else { return }
        event.ms = Int(max(0, Self.millis() - event.atMs))
        event.status = status
        event.code = code
        let failed = (code != nil && code != "cancelled") || (status ?? 0) >= 400
        // The app asking whether reports are kept here: a refusal is the answer.
        if event.name == "/reports/check", code == nil { return }
        if !quiet || failed { add(event) }
    }

    /// `/downloads/job-17/review` as `/downloads/*/review`.
    static func pattern(_ path: String, words: Set<String>) -> String {
        var path = path.prefix { $0 != "?" && $0 != "#" }
        if let api = path.range(of: "/api/v1") { path = path[api.upperBound...] }
        return "/" + path.split(separator: "/").map { words.contains(String($0)) ? String($0) : "*" }.joined(separator: "/")
    }

    // MARK: Keeping

    static func millis(_ date: Date = Date()) -> Int64 { Int64(date.timeIntervalSince1970 * 1000) }

    private func add(_ event: ReportEvent) {
        // Outside the lock, so the listener may take its time or log something itself.
        state.withLock { $0.listener }?(event)
        state.withLock { state in
            // Refreshing the same lists every few seconds would push out what matters, so a request that
            // went the same way lately only counts up. Screens and errors in between start afresh.
            if event.kind == .request, event.code == nil, (event.status ?? 0) < 400 {
                let recent = state.events.indices.suffix(8).reversed().prefix { state.events[$0].kind == .request }
                if let same = recent.first(where: {
                    let before = state.events[$0]
                    return before.name == event.name && before.method == event.method && before.status == event.status
                }) {
                    state.events[same].count = (state.events[same].count ?? 1) + 1
                    state.events[same].ms = max(state.events[same].ms ?? 0, event.ms ?? 0)
                    return
                }
            }
            // A failed screen scrolled in and out of view shows the same error again.
            if event.kind == .error, let last = state.events.last,
               last.kind == .error, last.name == event.name, last.code == event.code {
                state.events[state.events.count - 1].count = (last.count ?? 1) + 1
                return
            }
            state.events.append(event)
            if state.events.count > Self.kept { state.events.removeFirst(state.events.count - Self.kept) }
        }
        let line = [event.kind.rawValue, event.method, event.name, event.status.map(String.init), event.ms.map { "\($0) ms" }, event.code]
            .compactMap { $0 }.joined(separator: " ")
        // Public because there's nothing private in it.
        #if canImport(os)
        if event.kind == .error { logger.error("\(line, privacy: .public)") } else { logger.info("\(line, privacy: .public)") }
        #endif
    }

    /// The name of an enum's case without what it holds: `.song(ref)` is `song`.
    static func caseName(_ value: Any) -> String {
        let mirror = Mirror(reflecting: value)
        guard mirror.displayStyle == .enum else { return String(describing: type(of: value)) }
        return mirror.children.first?.label ?? String(describing: value)
    }
}
