import Foundation
#if canImport(CryptoKit)
    import CryptoKit
#endif

/// The last answer a screen showed, kept on disk so the next launch shows it at once while a
/// fresh one loads. Each file belongs to one sign-in (a hash of the server and its token), so a
/// different person, server or sign-in never reads it, and saving for one sign-in deletes every
/// other's. Signing out deletes them all.
enum ScreenCache {
    /// Who the cache is for right now: nil in the demo or when signed out, which keeps nothing.
    static var current: String? {
        guard !DemoMode.isOn, let server = Store.server, let token = Store.token, !token.isEmpty else { return nil }
        return owner(server: server, token: token)
    }

    /// A name for one sign-in that says nothing about the token.
    static func owner(server: URL, token: String) -> String {
        let digest = SHA256.hash(data: Data("\(server.absoluteString)\n\(token)".utf8))
        return digest.prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    static func load<T: Decodable>(_ type: T.Type, _ name: String, owner: String? = current, in folder: URL = directory) -> T? {
        guard let owner, let data = try? Data(contentsOf: file(name, owner: owner, in: folder)) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    static func save<T: Encodable>(_ value: T, _ name: String, owner: String? = current, in folder: URL = directory) {
        guard let owner, let data = try? JSONEncoder().encode(value) else { return }
        let manager = FileManager.default
        try? manager.createDirectory(at: folder, withIntermediateDirectories: true)
        for other in (try? manager.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        where !other.lastPathComponent.hasPrefix(owner + "-") {
            try? manager.removeItem(at: other)
        }
        try? data.write(to: file(name, owner: owner, in: folder), options: [.atomic, .completeFileProtection])
    }

    /// Signed out: nothing of theirs stays on the phone.
    static func forget(in folder: URL = directory) {
        try? FileManager.default.removeItem(at: folder)
    }

    static let directory: URL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("screens", isDirectory: true)

    private static func file(_ name: String, owner: String, in folder: URL) -> URL {
        folder.appendingPathComponent("\(owner)-\(name).json")
    }
}
