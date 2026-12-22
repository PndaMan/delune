import Foundation

// The library check, file naming, Bandcamp and review files: what the web already does, for the
// iPhone (spec round 3).

// MARK: - Library check

struct LibraryCheckReport: Codable, Sendable, Equatable, BackgroundCheck {
    var albums: Int
    var tracks: Int
    @Lossy var findings: [CheckFinding]
    @Lossy var trash: [TrashBatch]
    var trashDays: Int
    var ignored: Int
    var checking: Bool?
    var checkedAt: Int64?
    var error: String?
    var progress: CheckProgress?

    /// What a fix here can change; mixed quality has its own screen and is only flagged.
    var fixable: [CheckFinding] { findings.filter { $0.kind != "mixed-quality" } }
}

struct CheckFinding: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var key: String
    /// `split-album`, `mixed-album` or `duplicate-tracks`.
    var kind: String
    var folders: [String]
    var duplicates: [[String]]
    var files: Int
    var album: String?
    var albumArtist: String?
    var retag: Int
    var strays: [String]
}

struct CheckFixed: Codable, Sendable, Equatable {
    var moved: Int
    var trashed: Int
    var retagged: Int
    var batch: String
}

struct TrashBatch: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var createdAt: Int64
    var label: String?
    var changes: [TrashChange]
}

struct TrashChange: Codable, Sendable, Equatable, Hashable {
    var kind: String
    var path: String
    var to: String?
}

struct TrashRestored: Codable, Sendable, Equatable {
    var left: [String]
}

private struct FixFinding: Encodable, Sendable { var id: String }
private struct IgnoreFinding: Encodable, Sendable { var key: String }

extension CheckFinding {
    /// "Punisher by Phoebe Bridgers is in 2 folders", and the button that fixes it.
    var wording: (title: String, action: String) {
        let first = folders.first ?? ""
        let parts = first.split(separator: "/", maxSplits: 1).map(String.init)
        let artist = parts.first ?? ""
        // "USB (2025)" reads as "USB": the year is the folder's, not the album's.
        let folderAlbum = (parts.count > 1 ? parts[1] : "")
            .replacingOccurrences(of: #"\s*[(\[]\d{4}[)\]]$"#, with: "", options: .regularExpression)
        let name = album ?? folderAlbum
        switch kind {
        case "split-album":
            return ("\(name) by \(albumArtist ?? artist) is in \(folders.count) folders", "Merge")
        case "mixed-album":
            return ("\(name) shows up as more than one album", "Make it one album")
        default:
            let place = folderAlbum.isEmpty ? artist : folderAlbum
            return ("\(Format.plural(duplicates.count, "track")) twice in \(place)", "Keep the best")
        }
    }
}

extension TrashBatch {
    /// "2 moved, 1 in the trash", in the order they first appear.
    var counts: String {
        var order: [String] = []
        var count: [String: Int] = [:]
        for change in changes {
            if count[change.kind] == nil { order.append(change.kind) }
            count[change.kind, default: 0] += 1
        }
        let words = ["removed": "in the trash", "moved": "moved", "retagged": "retagged"]
        return order.map { "\(count[$0] ?? 0) \(words[$0] ?? $0)" }.joined(separator: ", ")
    }
}

// MARK: - File naming

struct NamingOptions: Codable, Sendable, Equatable {
    var trackPadding: Int
    /// `disc-prefix`, `continuous` or `per-disc`.
    var multiDisc: String
    var illegalReplacement: String
    /// `preserve`, `collapse` or `underscore`.
    var whitespace: String
    var maxComponentBytes: Int

    static let standard = NamingOptions(
        trackPadding: 2, multiDisc: "disc-prefix", illegalReplacement: "_", whitespace: "preserve", maxComponentBytes: 200)
}

struct NamingSettings: Codable, Sendable, Equatable {
    var template: String
    var options: NamingOptions
}

/// The layout an existing library follows, as a template.
struct DetectedLayout: Codable, Sendable, Equatable {
    var template: String
    var options: NamingOptions
    var matching: Int
    var sampled: Int
}

struct NamingToken: Codable, Sendable, Equatable, Hashable {
    var name: String
    var description: String
}

struct NamingExample: Codable, Sendable, Equatable, Hashable {
    var label: String
    var path: String
}

private struct NamingPreviewAnswer: Codable, Sendable {
    var examples: [NamingExample]
}

enum NamingPresets {
    static let all: [(label: String, template: String)] = [
        ("Artist, year and album", "{album_artist}/{year} - {album}[ ({edition})]/{track} - {title}"),
        ("Album with quality", "{album_artist}/{album} ({year}) [[{quality}]]/{track} {title}"),
        ("Everything in one folder", "{album_artist} - {album} - {track} - {title}"),
    ]
}

// MARK: - Bandcamp

struct BandcampAccount: Codable, Sendable, Equatable {
    var linked: Bool
    var username: String?
    var name: String?
    var purchases: Int
    var syncedAt: Int64?
    var syncing: Bool
    var problem: String?
}

struct BandcampPurchase: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var title: String
    var artist: String
    var purchasedAt: Int64?
    var art: String?
    var url: String?
    var downloadable: Bool
    var job: String?
}

private struct LinkBandcamp: Encodable, Sendable { var cookie: String }
private struct BandcampDownload: Encodable, Sendable { var format: String? }

enum BandcampFormat: String, CaseIterable, Identifiable, Sendable {
    case flac, alac
    case mp3320 = "mp3-320"
    case mp3v0 = "mp3-v0"
    var id: String { rawValue }
    var label: String {
        switch self {
        case .flac: "FLAC"
        case .alac: "ALAC"
        case .mp3320: "MP3 320"
        case .mp3v0: "MP3 V0"
        }
    }
}

// MARK: - Endpoints

extension DeluneAPI {
    // Library check: reads every folder, so it gets the slow allowance.
    func libraryCheckReport(again: Bool = false) async throws -> LibraryCheckReport {
        let path = again ? "/library/health/check" : "/library/health"
        let (_, data) = try await exchange(again ? "POST" : "GET", path, query: [], body: nil, slow: true)
        do { return try APIClient.decoder.decode(LibraryCheckReport.self, from: data) } catch { throw APIError.from(error) }
    }

    func fixFinding(_ id: String) async throws -> CheckFixed {
        try await send("POST", "/library/health/fix", body: FixFinding(id: id))
    }

    func ignoreFinding(_ key: String) async throws { try await call("POST", "/library/health/ignore", body: IgnoreFinding(key: key)) }

    func unignoreFindings() async throws { try await call("DELETE", "/library/health/ignore") }

    func restoreTrash(_ id: String) async throws -> TrashRestored {
        try await send("POST", "/library/trash/\(id.pathEscaped)/restore")
    }

    // Naming
    func naming() async throws -> NamingSettings { try await get("/naming") }

    func saveNaming(_ settings: NamingSettings) async throws -> NamingSettings { try await send("PUT", "/naming", body: settings) }

    func detectNaming() async throws -> DetectedLayout { try await send("POST", "/naming/detect") }

    func namingTokens() async throws -> [NamingToken] { try await get("/naming/tokens") }

    /// Where the sample tracks would go; nil when the template doesn't parse (422).
    func namingPreview(_ settings: NamingSettings) async throws -> [NamingExample]? {
        do {
            let answer: NamingPreviewAnswer = try await send("POST", "/naming/preview", body: settings)
            return answer.examples
        } catch APIError.server(status: 422, code: _, message: _) {
            return nil
        }
    }

    // Bandcamp
    func bandcampAccount() async throws -> BandcampAccount { try await get("/bandcamp/account") }

    func linkBandcamp(cookie: String) async throws -> BandcampAccount {
        try await send("PUT", "/bandcamp/account", body: LinkBandcamp(cookie: cookie))
    }

    func unlinkBandcamp() async throws -> BandcampAccount { try await send("DELETE", "/bandcamp/account") }

    func syncBandcamp() async throws -> BandcampAccount { try await send("POST", "/bandcamp/purchases/sync") }

    func bandcampPurchases() async throws -> [BandcampPurchase] { try await get("/bandcamp/purchases") }

    func downloadPurchase(_ id: String, format: BandcampFormat) async throws -> DownloadJob {
        try await send("POST", "/bandcamp/purchases/\(id.pathEscaped)/download", body: BandcampDownload(format: format.rawValue))
    }

    // Uploads
    func clearFinishedUploads() async throws { try await call("POST", "/soulseek/uploads/clear") }

    // Review files
    /// A downloaded file, to stream before it's imported.
    func reviewFileURL(job: String, file: String) -> URL {
        url("/downloads/\(job.pathEscaped)/files/\(file.pathEscaped)")
    }

    /// A file's spectrogram, as a PNG.
    func spectrogram(job: String, file: String) async throws -> Data {
        try await imageData(url("/downloads/\(job.pathEscaped)/files/\(file.pathEscaped)/spectrogram"))
    }
}

extension ReviewCheck {
    /// Nothing to look at: no blocker, no faults, no track with a problem, nothing it clashes with.
    var isClean: Bool {
        report.blockedReason == nil && faults.isEmpty && problemTracks == 0 && report.conflicts.isEmpty
    }
}
