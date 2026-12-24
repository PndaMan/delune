import Foundation

/// The App Group folder the app and the widgets share: `snapshot.json` and an `images` folder.
///
///     SnapshotStore.shared?.write(snapshot, images: ["cover-1a2b": jpeg])   // the app
///     SnapshotStore.shared?.read()                                          // a widget
///
/// Writes are atomic, so a widget never reads half a snapshot. Images no snapshot names are removed.
struct SnapshotStore: Sendable {
    let directory: URL

    init(directory: URL) {
        self.directory = directory
    }

    /// The App Group named by `DeluneAppGroup` in the target's Info.plist, or nil when the build has
    /// no App Group (an unsigned sideload can't always have one).
    static let shared: SnapshotStore? = {
        #if canImport(WidgetKit)
        guard let group = Bundle.main.object(forInfoDictionaryKey: "DeluneAppGroup") as? String, !group.isEmpty,
              let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
        else { return nil }
        return SnapshotStore(directory: container.appendingPathComponent("Widgets", isDirectory: true))
        #else
        return nil
        #endif
    }()

    private var snapshotURL: URL { directory.appendingPathComponent("snapshot.json") }
    private var imagesURL: URL { directory.appendingPathComponent("images", isDirectory: true) }

    static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .secondsSince1970
        encoder.outputFormatting = .sortedKeys
        return encoder
    }()

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .secondsSince1970
        return decoder
    }()

    // MARK: Reading

    /// The last snapshot written, or nil if there's none (or it's from another version).
    func read() -> WidgetSnapshot? {
        guard let data = try? Data(contentsOf: snapshotURL),
              let snapshot = try? Self.decoder.decode(WidgetSnapshot.self, from: data),
              snapshot.version == WidgetSnapshot.currentVersion
        else { return nil }
        return snapshot
    }

    func imageData(_ key: String) -> Data? {
        guard Self.isSafeKey(key) else { return nil }
        return try? Data(contentsOf: imagesURL.appendingPathComponent(key))
    }

    func hasImage(_ key: String) -> Bool {
        Self.isSafeKey(key) && FileManager.default.fileExists(atPath: imagesURL.appendingPathComponent(key).path)
    }

    /// Every image the snapshot names that's on disk, by key.
    func images(for snapshot: WidgetSnapshot) -> [String: Data] {
        var found: [String: Data] = [:]
        for key in snapshot.imageKeys {
            if let data = imageData(key) { found[key] = data }
        }
        return found
    }

    // MARK: Writing (the app)

    /// Saves `snapshot` and any new `images`, then removes images it no longer names.
    func write(_ snapshot: WidgetSnapshot, images: [String: Data] = [:]) throws {
        let files = FileManager.default
        try files.createDirectory(at: imagesURL, withIntermediateDirectories: true)
        for (key, data) in images where Self.isSafeKey(key) {
            try data.write(to: imagesURL.appendingPathComponent(key), options: .atomic)
        }
        try Self.encoder.encode(snapshot).write(to: snapshotURL, options: .atomic)
        let keep = snapshot.imageKeys
        for name in (try? files.contentsOfDirectory(atPath: imagesURL.path)) ?? [] where !keep.contains(name) {
            try? files.removeItem(at: imagesURL.appendingPathComponent(name))
        }
    }

    /// Everything gone, as after signing out.
    func clear() {
        try? FileManager.default.removeItem(at: directory)
    }

    // MARK: Keys

    /// A file name for an image address: stable, short, and safe on disk (FNV-1a, 64 bits).
    static func key(for address: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in address.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01B3
        }
        return "cover-" + String(hash, radix: 16)
    }

    /// Only names `key(for:)` makes: no slashes or dots that could leave the folder.
    static func isSafeKey(_ key: String) -> Bool {
        !key.isEmpty && key.count <= 64 && key.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" }
    }
}
