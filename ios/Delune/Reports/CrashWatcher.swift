import Foundation
#if canImport(MetricKit)
import MetricKit
#endif

/// A crash or hang, small enough to travel with a report.
struct ReportCrash: Codable, Sendable, Equatable {
    enum Kind: String, Codable, Sendable { case crash, hang }

    var kind: Kind
    /// When iOS reported it, in Unix seconds.
    var at: Int64
    /// The build it happened in.
    var build: String
    var reason: String
    /// The app binary's UUID, to turn `frames` into function names with that build's symbols.
    var image: String?
    /// `binary+offset`, as iOS lists the thread.
    var frames: [String]
}

#if canImport(MetricKit)
/// Gets the crashes and hangs iOS saw. It hands them over once, usually at the next launch.
final class CrashWatcher: NSObject, MXMetricManagerSubscriber, Sendable {
    private let found: @Sendable (ReportCrash) -> Void

    init(_ found: @escaping @Sendable (ReportCrash) -> Void) {
        self.found = found
        super.init()
        MXMetricManager.shared.add(self)
    }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        // The last crash says more than a later hang.
        if let last = payloads.compactMap(Self.crash).max(by: { ($0.kind == .crash ? 1 : 0, $0.at) < ($1.kind == .crash ? 1 : 0, $1.at) }) {
            found(last)
        }
    }

    func didReceive(_ payloads: [MXMetricPayload]) {}

    private static func crash(_ payload: MXDiagnosticPayload) -> ReportCrash? {
        let at = Int64(payload.timeStampEnd.timeIntervalSince1970)
        if let crash = payload.crashDiagnostics?.last {
            let numbers = [("exception", crash.exceptionType), ("code", crash.exceptionCode), ("signal", crash.signal)]
                .compactMap { name, number in number.map { "\(name) \($0)" } }
            let reason = (numbers + [crash.terminationReason].compactMap { $0 }).joined(separator: ", ")
            let stack = CallStack(crash.callStackTree.jsonRepresentation())
            return ReportCrash(
                kind: .crash, at: at, build: crash.metaData.applicationBuildVersion, reason: String(reason.prefix(200)),
                image: stack.image, frames: stack.frames)
        }
        if let hang = payload.hangDiagnostics?.last {
            let stack = CallStack(hang.callStackTree.jsonRepresentation())
            let seconds = hang.hangDuration.converted(to: .seconds).value
            return ReportCrash(
                kind: .hang, at: at, build: hang.metaData.applicationBuildVersion,
                reason: String(format: "%.1f s", seconds), image: stack.image, frames: stack.frames)
        }
        return nil
    }
}
#endif

/// The one thread worth sending from MetricKit's call stack tree.
struct CallStack {
    static let most = 30
    private(set) var frames: [String] = []
    private(set) var image: String?

    private struct Tree: Decodable {
        struct Stack: Decodable {
            var threadAttributed: Bool?
            var callStackRootFrames: [Frame]?
        }
        struct Frame: Decodable {
            var binaryName: String?
            var binaryUUID: String?
            var offsetIntoBinaryTextSegment: Int?
            var subFrames: [Frame]?
        }
        var callStacks: [Stack]?
    }

    init(_ json: Data, app: String? = Bundle.main.executableURL?.lastPathComponent) {
        guard let stacks = (try? JSONDecoder().decode(Tree.self, from: json))?.callStacks else { return }
        var frame = (stacks.first { $0.threadAttributed == true } ?? stacks.first)?.callStackRootFrames?.first
        while let current = frame {
            if frames.count < Self.most {
                frames.append("\(current.binaryName ?? "?")+\(current.offsetIntoBinaryTextSegment ?? 0)")
            }
            if image == nil, current.binaryName == app { image = current.binaryUUID }
            frame = current.subFrames?.first
        }
    }
}
