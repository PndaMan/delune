// Only in the Linux test build (Package.swift), never in the app: XcodeGen doesn't read this folder.
//
// The app's models touch a handful of phone things on their way. Each stand-in does the part a test
// can see (a withAnimation body runs, a path holds what was pushed) and leaves out the part only a
// phone has (moving pixels, a buzz, a push token). Nothing here may answer a question a test asks:
// a test about the real thing belongs on the Mac, behind `#if canImport(...)`.
#if os(Linux)
    import Foundation
    // Here for every file: on Linux URLSession and its friends live outside Foundation.
    @_exported import FoundationNetworking

    // MARK: SwiftUI

    struct Animation: Sendable {
        static let smooth = Animation()
        static func smooth(duration: Double) -> Animation { Animation() }
    }

    func withAnimation<Result>(_ animation: Animation? = nil, _ body: () throws -> Result) rethrows -> Result {
        try body()
    }

    enum ColorScheme: Sendable {
        case light, dark
    }

    /// The pages pushed so far, of any type, compared page by page like SwiftUI's.
    struct NavigationPath: Equatable {
        private var pages: [AnyHashable] = []

        init() {}
        init<S: Sequence>(_ pages: S) where S.Element: Hashable { for page in pages { append(page) } }

        var count: Int { pages.count }
        var isEmpty: Bool { pages.isEmpty }
        mutating func append<Page: Hashable>(_ page: Page) { pages.append(AnyHashable(page)) }
        mutating func removeLast(_ count: Int = 1) { pages.removeLast(count) }
    }

    enum AccessibilityNotification {
        struct Announcement {
            init(_ words: String) {}
            func post() {}
        }
    }

    // MARK: Networking

    extension URLSession {
        typealias AsyncBytes = AsyncStream<UInt8>

        /// The answer's bytes, once it has all arrived: Linux has no way to read them as they come.
        func bytes(for request: URLRequest) async throws -> (AsyncBytes, URLResponse) {
            let (data, response) = try await data(for: request)
            return (AsyncStream { continuation in
                for byte in data { continuation.yield(byte) }
                continuation.finish()
            }, response)
        }
    }

    extension URLCache {
        convenience init(memoryCapacity: Int, diskCapacity: Int) {
            self.init(memoryCapacity: memoryCapacity, diskCapacity: diskCapacity, diskPath: nil)
        }
    }

    // MARK: The phone

    @MainActor
    enum UIDevice {
        static let current = (name: "iPhone", systemName: "iOS")
    }

    @MainActor
    enum Haptics {
        enum Weight { case light, medium }

        static func success() {}
        static func warning() {}
        static func error() {}
        static func selection() {}
        static func impact(_ weight: Weight = .light) {}
        static func light() {}
    }

    /// Remembers for as long as the tests run; the real one is `API/Keychain.swift`.
    enum Keychain {
        private static let lock = NSLock()
        nonisolated(unsafe) private static var items: [String: String] = [:]

        static func string(_ account: String) -> String? { lock.withLock { items[account] } }

        @discardableResult
        static func set(_ value: String?, for account: String) -> Bool {
            lock.withLock { items[account] = value }
            return true
        }
    }

    let kSecRandomDefault: Int? = nil
    let errSecSuccess: Int32 = 0

    /// The system's random bytes, as on the phone.
    func SecRandomCopyBytes(_ source: Int?, _ count: Int, _ bytes: UnsafeMutableRawPointer) -> Int32 {
        var system = SystemRandomNumberGenerator()
        for i in 0..<count { bytes.storeBytes(of: system.next(), toByteOffset: i, as: UInt8.self) }
        return errSecSuccess
    }

    /// SHA-256 as CryptoKit's `SHA256.hash(data:)` gives it (FIPS 180-4).
    enum SHA256 {
        private static let k: [UInt32] = primes(64).map { fraction(cbrt(Double($0))) }

        private static func primes(_ count: Int) -> [Int] {
            Array((2...).lazy.filter { n in !(2..<n).contains { n % $0 == 0 } }.prefix(count))
        }

        private static func fraction(_ x: Double) -> UInt32 { UInt32((x - x.rounded(.down)) * 4_294_967_296) }

        static func hash(data: Data) -> [UInt8] {
            var h: [UInt32] = primes(8).map { fraction(Double($0).squareRoot()) }
            var message = [UInt8](data)
            message.append(0x80)
            while message.count % 64 != 56 { message.append(0) }
            message += withUnsafeBytes(of: UInt64(data.count * 8).bigEndian) { Array($0) }
            func turn(_ x: UInt32, _ by: UInt32) -> UInt32 { x >> by | x << (32 - by) }
            for block in stride(from: 0, to: message.count, by: 64) {
                var w = (0..<16).map { i in (0..<4).reduce(UInt32(0)) { $0 << 8 | UInt32(message[block + i * 4 + $1]) } }
                for i in 16..<64 {
                    let a = turn(w[i - 15], 7) ^ turn(w[i - 15], 18) ^ w[i - 15] >> 3
                    let b = turn(w[i - 2], 17) ^ turn(w[i - 2], 19) ^ w[i - 2] >> 10
                    w.append(w[i - 16] &+ a &+ w[i - 7] &+ b)
                }
                var v = h
                for i in 0..<64 {
                    let choose = (v[4] & v[5]) ^ (~v[4] & v[6])
                    let most = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2])
                    let one = v[7] &+ (turn(v[4], 6) ^ turn(v[4], 11) ^ turn(v[4], 25)) &+ choose &+ k[i] &+ w[i]
                    let two = (turn(v[0], 2) ^ turn(v[0], 13) ^ turn(v[0], 22)) &+ most
                    v = [one &+ two, v[0], v[1], v[2], v[3] &+ one, v[4], v[5], v[6]]
                }
                h = zip(h, v).map { $0 &+ $1 }
            }
            return h.flatMap { word in withUnsafeBytes(of: word.bigEndian) { Array($0) } }
        }
    }

    // MARK: Push and widgets, which have nobody to tell here

    @MainActor
    final class PushManager {
        static let shared = PushManager()
        func refreshServerStatus() async {}
        func askAfterFirstDownload() async {}
        func unregisterFromServer() async {}
        func scheduleFallbackIfNeeded() {}
    }

    enum BackgroundRefresh {
        static func markSeen(upTo at: Int64?) {}
    }

    @MainActor
    final class WidgetPublisher {
        static let shared = WidgetPublisher()
        func changed(_ topic: String) {}
        func publishNow() {}
        func clear() {}
    }
#endif
