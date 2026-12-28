import Foundation

// Endpoints and types for the library area: requests, review checks, the account, notifications
// settings, pairing other devices, and the admin settings groups (web: lib/api.ts, alerts.ts,
// automation.ts, sharing.ts). Snake_case on the wire, `unknown` enum cases, like Models.swift.

// MARK: - Requests

struct RequestDecision: Encodable, Sendable {
    var approve: Bool
    var reason: String?

    private enum CodingKeys: String, CodingKey { case approve, reason }

    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(approve, forKey: .approve)
        if let reason { try c.encode(reason, forKey: .reason) } else { try c.encodeNil(forKey: .reason) }
    }
}

extension MusicRequest {
    /// Where it has got to (web: REQUEST_STATUS).
    var statusLabel: String {
        switch status {
        case .pending: "Waiting for approval"
        case .declined: "Declined"
        case .searching: "Approved, looking for a copy"
        case .downloading: "Downloading"
        case .review: "Waiting in review"
        case .available: "In the library"
        case .failed: "Download failed"
        case .unknown: "Asked for"
        }
    }
}

// MARK: - Review

/// The parts of a review report the shared `ReviewReport` leaves out.
struct ReviewFaults: Decodable, Sendable, Equatable {
    var faults: [String]?
}

/// A review report with its album faults (`GET /downloads/{id}/review`).
struct ReviewCheck: Sendable, Equatable {
    var report: ReviewReport
    var faults: [String]

    /// Faults stop the import until someone accepts them.
    var faulty: Bool { !faults.isEmpty && report.blockedReason != nil }
    /// Tracks with something to look at.
    var problemTracks: Int { report.tracks.filter { $0.problem != nil }.count }
}

// MARK: - Account

enum ThemeChoice: String, Codable, Sendable, CaseIterable, Identifiable {
    case system, night
    case blueHour = "blue-hour"
    case midnight, forest
    var id: String { rawValue }

    var label: String {
        switch self {
        case .system: "System"
        case .night: "Night"
        case .blueHour: "Blue hour"
        case .midnight: "Midnight"
        case .forest: "Forest"
        }
    }

    /// The ground and surface colours, for the swatch.
    var swatch: (UInt32, UInt32) {
        switch self {
        case .system: (0x0F1226, 0xE9EBF4)
        case .night: (0x0F1226, 0x161A33)
        case .blueHour: (0xE9EBF4, 0xF5F6FA)
        case .midnight: (0x000000, 0x0B0C16)
        case .forest: (0x0B1712, 0x11211A)
        }
    }
}

enum AccentChoice: String, Codable, Sendable, CaseIterable, Identifiable {
    case moon, aurora, dusk, ember, tide, fern
    var id: String { rawValue }
    var label: String { rawValue.capitalized }
}

struct AppearanceChoice: Codable, Sendable, Equatable {
    var theme: ThemeChoice
    var accent: AccentChoice

    /// A new account's look (the server's default): follow the phone, moon accent.
    static let standard = AppearanceChoice(theme: .system, accent: .moon)

    init(theme: ThemeChoice, accent: AccentChoice) {
        self.theme = theme
        self.accent = accent
    }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        theme = (try? c.decode(ThemeChoice.self, forKey: .theme)) ?? .system
        accent = (try? c.decode(AccentChoice.self, forKey: .accent)) ?? .moon
    }
}

/// A device signed in to this account (`GET /session/devices`).
struct SessionDevice: Codable, Sendable, Identifiable, Equatable {
    var id: String
    var device: String
    var createdAt: Int64
    var lastSeen: Int64
    var current: Bool
}

/// A one-time code that signs another phone in (`POST /session/pair-codes`).
struct PairCode: Codable, Sendable, Equatable {
    var code: String
    var server: String
    var expiresAt: Int64
    var link: String
}

private struct PairCodeRequest: Encodable, Sendable {
    var server: String?

    private enum CodingKeys: String, CodingKey { case server }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        if let server { try c.encode(server, forKey: .server) } else { try c.encodeNil(forKey: .server) }
    }
}

// MARK: - Notification settings

/// Kinds of notification, in the order the settings list them.
enum NotificationKind: String, Codable, Sendable, CaseIterable, Identifiable {
    case reviewReady = "review-ready"
    case downloadFailed = "download-failed"
    case imported
    case newRelease = "new-release"
    case requestApproved = "request-approved"
    case requestDeclined = "request-declined"
    case requestNew = "request-new"
    case serverProblem = "server-problem"
    case pickACopy = "pick-a-copy"
    case playlistDone = "playlist-done"
    case freeFlac = "free-flac"
    case concert
    /// An album was logged in your diary for you, to rate.
    case diaryAdded = "diary-added"
    /// A better copy of a library album turned up, ready to upgrade to.
    case upgradeFound = "upgrade-found"

    var id: String { rawValue }

    /// The settings row, or nil for kinds the web doesn't list.
    var settingLabel: String? {
        switch self {
        case .reviewReady: "Ready for review"
        case .downloadFailed: "Failed downloads"
        case .imported: "Added to the library"
        case .newRelease: "New releases"
        case .requestApproved: "Requests approved"
        case .requestDeclined: "Requests declined"
        case .requestNew: "New requests"
        case .serverProblem: "Problems with delune"
        case .concert: "Concerts near you"
        case .diaryAdded: "Diary"
        case .upgradeFound: "Better copies found"
        case .pickACopy, .playlistDone, .freeFlac: nil
        }
    }
}

struct AlertSettings: Decodable, Sendable, Equatable {
    var ntfy: String?
    var discord: String?
    /// Kept as strings so kinds this app doesn't know survive a save. Missing reads as none muted.
    @Lossy var muted: [String]
}

struct AlertSettingsUpdate: Encodable, Sendable {
    var ntfy: String?
    var discord: String?
    var muted: [String]

    private enum CodingKeys: String, CodingKey { case ntfy, discord, muted }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        if let ntfy, !ntfy.isEmpty { try c.encode(ntfy, forKey: .ntfy) } else { try c.encodeNil(forKey: .ntfy) }
        if let discord, !discord.isEmpty { try c.encode(discord, forKey: .discord) } else { try c.encodeNil(forKey: .discord) }
        try c.encode(muted, forKey: .muted)
    }
}

struct AlertTestResult: Decodable, Sendable, Equatable, Identifiable {
    var channel: String
    var ok: Bool
    var message: String
    var id: String { channel }
}

// MARK: - Admin: health, people, automation, imports, sources, setup

enum CheckState: String, Decodable, Sendable {
    case problem, warning, ok, info, unknown
    init(from decoder: any Decoder) throws {
        self = CheckState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

struct DiagnosticCheck: Decodable, Sendable, Equatable, Identifiable {
    var id: String
    var area: String
    var title: String
    var state: CheckState
    var summary: String
    var fix: String?
    var link: String?
}

struct Diagnostics: Decodable, Sendable, Equatable {
    var checkedAt: Int64
    var version: String
    var commit: String?
    var checks: [DiagnosticCheck]
}

private struct ApprovalUpdate: Encodable, Sendable { var requireApproval: Bool }
private struct PermissionsUpdate: Encodable, Sendable { var permissions: Permissions }

enum PreferredQuality: String, Codable, Sendable, CaseIterable, Identifiable {
    case highest, cd
    var id: String { rawValue }
    var label: String { self == .highest ? "Highest" : "CD quality" }
}

struct AutomationSettings: Codable, Sendable, Equatable {
    var qualityUpgrades: Bool
    var upgradeTo: MinQuality
    var autoDownload: Bool
    var preferredQuality: PreferredQuality
}

enum LyricsMode: String, Codable, Sendable, CaseIterable, Identifiable {
    case sidecar, embed, both, off
    var id: String { rawValue }
    var label: String {
        switch self {
        case .sidecar: "Beside the track"
        case .embed: "In the file"
        case .both: "Both"
        case .off: "Off"
        }
    }
}

struct ImportOptions: Codable, Sendable, Equatable {
    var lyrics: LyricsMode
    var embedCover: Bool
}

/// Whether split albums and blank tags fix themselves. Off unless an admin turns it on.
struct LibraryOptions: Codable, Sendable, Equatable {
    var autoFix: Bool
}

struct SourceInfo: Decodable, Sendable, Equatable, Identifiable {
    var provider: String
    var name: String
    var role: String
    var enabled: Bool
    var order: Int?
    var id: String { provider }
}

/// `GET /setup`, with the fields Settings shows.
struct ServerSetup: Decodable, Sendable, Equatable {
    var libraryDir: String?
    var soulseekUsername: String?
    var soulseekPort: Int?
    var navidromeUrl: String?
    var navidromeUsername: String?
    var configPath: String?
    /// Parts set by a flag or environment variable: shown, not edited.
    var locked: SetupLocked?
    /// Whether the server can restart itself to apply a change.
    var canRestart: Bool?
}

struct SetupLocked: Decodable, Sendable, Equatable {
    var library: Bool?
    var soulseek: Bool?
    var navidrome: Bool?
}

/// `PUT /setup`: one connection at a time. A blank password keeps the saved one for the same account.
struct SetupRequest: Encodable, Sendable, Equatable {
    var libraryDir: String?
    var soulseek: SoulseekAccount?
    var navidrome: NavidromeAccount?
}

struct SoulseekAccount: Encodable, Sendable, Equatable {
    var username: String
    var password: String
    var port: Int?
}

struct NavidromeAccount: Encodable, Sendable, Equatable {
    var url: String
    var username: String
    var password: String
}

/// What the server's checks found, for each part sent; all empty when only the port changed
/// (applied live, no restart).
struct SetupCheck: Decodable, Sendable, Equatable {
    struct Result: Decodable, Sendable, Equatable {
        var ok: Bool
        var message: String
    }

    var library: Result?
    var soulseek: Result?
    var navidrome: Result?

    /// The server restarts to apply what was saved.
    var restarts: Bool { library != nil || soulseek != nil || navidrome != nil }
    /// The first check that failed, in the server's words.
    var refusal: String? { [library, soulseek, navidrome].compactMap { $0 }.first { !$0.ok }?.message }
}

/// Port forwarding on the router, from `GET /soulseek`.
struct PortMappingInfo: Decodable, Sendable, Equatable {
    var state: String
    var externalIp: String?
    var message: String?
}

private struct SoulseekPortMapping: Decodable, Sendable { var portMapping: PortMappingInfo? }

// MARK: - Sharing and transfer limits

/// A JSON value, so settings documents with fields this app doesn't know go back to the server whole.
enum JSONValue: Codable, Sendable, Equatable {
    case null
    case bool(Bool)
    case int(Int64)
    case double(Double)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    init(from decoder: any Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let i = try? c.decode(Int64.self) { self = .int(i) }
        else if let d = try? c.decode(Double.self) { self = .double(d) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSONValue].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }

    func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let b): try c.encode(b)
        case .int(let i): try c.encode(i)
        case .double(let d): try c.encode(d)
        case .string(let s): try c.encode(s)
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }

    var int: Int? {
        switch self {
        case .int(let i): Int(i)
        case .double(let d): Int(d)
        default: nil
        }
    }

    var bool: Bool? { if case .bool(let b) = self { b } else { nil } }
    var string: String? { if case .string(let s) = self { s } else { nil } }
}

/// `GET /sharing`: sharing and transfer settings, plus how the share is doing. Read and written
/// with plain JSON coders, so `settings` keeps the server's snake_case keys (`speed_limit_kib`) and
/// fields this app doesn't know go back untouched.
struct SharingDocument: Sendable, Equatable {
    var settings: [String: JSONValue]
    var libraryDir: String?
    var scanning: Bool
    var files: Int
    var folders: Int
    var lastScan: Int64?
    var error: String?
    /// The port other Soulseek users reach this server on now.
    var listenPort: Int?
    /// Set where delune is started, so it can't change here.
    var portLocked = false

    fileprivate struct Status: Decodable, Sendable {
        var settings: [String: JSONValue]
        var libraryDir: String?
        var scanning: Bool?
        var files: Int?
        var folders: Int?
        var lastScan: Int64?
        var error: String?
        var listenPort: Int?
        var portLocked: Bool?

        enum CodingKeys: String, CodingKey {
            case settings, scanning, files, folders, error
            case libraryDir = "library_dir"
            case lastScan = "last_scan"
            case listenPort = "listen_port"
            case portLocked = "port_locked"
        }
    }

    fileprivate init(_ data: Data) throws {
        let status: Status
        do { status = try JSONDecoder().decode(Status.self, from: data) } catch { throw APIError.from(error) }
        settings = status.settings
        libraryDir = status.libraryDir
        scanning = status.scanning ?? false
        files = status.files ?? 0
        folders = status.folders ?? 0
        lastScan = status.lastScan
        error = status.error
        listenPort = status.listenPort
        portLocked = status.portLocked ?? false
    }

    init(settings: [String: JSONValue], libraryDir: String?, scanning: Bool, files: Int, folders: Int, lastScan: Int64?, error: String?) {
        self.settings = settings
        self.libraryDir = libraryDir
        self.scanning = scanning
        self.files = files
        self.folders = folders
        self.lastScan = lastScan
        self.error = error
    }

    /// A whole-number setting; nil is "no limit".
    func number(_ key: String) -> Int? { settings[key]?.int }
    func flag(_ key: String) -> Bool { settings[key]?.bool ?? false }
}

// MARK: - Endpoints

extension DeluneAPI {
    // Requests

    func decideRequest(_ id: String, approve: Bool, reason: String?) async throws -> MusicRequest {
        try await send("POST", "/requests/\(id.pathEscaped)/decision", body: RequestDecision(approve: approve, reason: reason))
    }

    /// Withdraw your own, or remove anyone's if you manage delune.
    func removeRequest(_ id: String) async throws {
        do { try await call("DELETE", "/requests/\(id.pathEscaped)") } catch APIError.server(status: 404, code: _, message: _) {}
    }

    // Review

    /// The report with its faults; nil while the server is still checking (202).
    func reviewCheck(_ id: String) async throws -> ReviewCheck? {
        let (status, data) = try await exchange("GET", "/downloads/\(id.pathEscaped)/review", query: [], body: nil, slow: false)
        if status == 202 { return nil }
        do {
            let report = try APIClient.decoder.decode(ReviewReport.self, from: data)
            let faults = (try? APIClient.decoder.decode(ReviewFaults.self, from: data))?.faults ?? []
            return ReviewCheck(report: report, faults: faults)
        } catch {
            throw APIError.from(error)
        }
    }

    /// These songs are the rest of the album the review says they may be the rest of; `after`: they
    /// go after it, numbered on from its last track.
    func joinRest(_ id: String, after: Bool = false) async throws -> ReviewCheck {
        let path = "/downloads/\(id.pathEscaped)/\(after ? "put-after" : "join")"
        let (_, data) = try await exchange("POST", path, query: [], body: nil, slow: false)
        do {
            let report = try APIClient.decoder.decode(ReviewReport.self, from: data)
            let faults = (try? APIClient.decoder.decode(ReviewFaults.self, from: data))?.faults ?? []
            return ReviewCheck(report: report, faults: faults)
        } catch {
            throw APIError.from(error)
        }
    }

    /// Accept an album's faults so it can be imported anyway.
    func acceptFaults(_ id: String) async throws -> ReviewCheck {
        let (_, data) = try await exchange("POST", "/downloads/\(id.pathEscaped)/accept-faults", query: [], body: nil, slow: false)
        do {
            let report = try APIClient.decoder.decode(ReviewReport.self, from: data)
            let faults = (try? APIClient.decoder.decode(ReviewFaults.self, from: data))?.faults ?? []
            return ReviewCheck(report: report, faults: faults)
        } catch {
            throw APIError.from(error)
        }
    }

    // Account

    func setAppearance(_ appearance: AppearanceChoice) async throws {
        try await call("PUT", "/session/appearance", body: appearance)
    }

    func devices() async throws -> [SessionDevice] { try await get("/session/devices") }

    func signOutDevice(_ id: String) async throws -> [SessionDevice] {
        try await send("DELETE", "/session/devices/\(id.pathEscaped)")
    }

    func signOutOtherDevices() async throws -> [SessionDevice] {
        try await send("POST", "/session/devices/sign-out-others")
    }

    /// A fresh one-time code; nil `server` lets the server pick the address it's reached at.
    func pairCode(server: String?) async throws -> PairCode {
        try await send("POST", "/session/pair-codes", body: PairCodeRequest(server: server))
    }

    // Notification settings

    func alertSettings() async throws -> AlertSettings { try await get("/notifications/settings") }

    func saveAlertSettings(_ update: AlertSettingsUpdate) async throws -> AlertSettings {
        try await send("PUT", "/notifications/settings", body: update)
    }

    func testAlerts() async throws -> [AlertTestResult] { try await send("POST", "/notifications/test") }

    // Admin

    func diagnostics() async throws -> Diagnostics { try await get("/diagnostics") }

    func people() async throws -> People { try await get("/users") }

    func setRequireApproval(_ on: Bool) async throws -> People {
        try await send("PUT", "/users/approval", body: ApprovalUpdate(requireApproval: on))
    }

    func setPermissions(_ username: String, _ permissions: Permissions) async throws -> People {
        try await send("PUT", "/users/\(username.pathEscaped)/permissions", body: PermissionsUpdate(permissions: permissions))
    }

    func signOutPerson(_ username: String) async throws -> People {
        try await send("DELETE", "/users/\(username.pathEscaped)/sessions")
    }

    func automation() async throws -> AutomationSettings { try await get("/automation") }

    func setAutomation(_ settings: AutomationSettings) async throws -> AutomationSettings {
        try await send("PUT", "/automation", body: settings)
    }

    func importOptions() async throws -> ImportOptions { try await get("/import-options") }

    func setImportOptions(_ options: ImportOptions) async throws -> ImportOptions {
        try await send("PUT", "/import-options", body: options)
    }

    func libraryOptions() async throws -> LibraryOptions { try await get("/library/options") }

    func setLibraryOptions(_ options: LibraryOptions) async throws -> LibraryOptions {
        try await send("PUT", "/library/options", body: options)
    }

    func sources() async throws -> [SourceInfo] { try await get("/sources") }

    func serverSetup() async throws -> ServerSetup { try await get("/setup") }

    /// Checks, saves and (unless only the port changed) restarts. A Soulseek sign-in check can take
    /// 20 s, so this is a slow call. A failed check throws with its reason (422).
    func saveSetup(_ request: SetupRequest) async throws -> SetupCheck {
        let body = try APIClient.encoder.encode(request)
        let (_, data) = try await exchange("PUT", "/setup", query: [], body: body, slow: true)
        if data.isEmpty { return SetupCheck() }
        do { return try APIClient.decoder.decode(SetupCheck.self, from: data) } catch { throw APIError.from(error) }
    }

    func portMapping() async throws -> PortMappingInfo? {
        try await get("/soulseek", as: SoulseekPortMapping.self).portMapping
    }

    func sharing() async throws -> SharingDocument {
        let (_, data) = try await exchange("GET", "/sharing", query: [], body: nil, slow: false)
        return try SharingDocument(data)
    }

    func saveSharing(_ settings: [String: JSONValue]) async throws -> SharingDocument {
        let body = try JSONEncoder().encode(settings)
        let (_, data) = try await exchange("PUT", "/sharing", query: [], body: body, slow: false)
        return try SharingDocument(data)
    }

    func rescanShares() async throws { try await call("POST", "/sharing/rescan") }

    /// Listen for other Soulseek users on another port, now.
    func setSharingPort(_ port: Int) async throws -> SharingDocument {
        let body = try JSONEncoder().encode(["port": port])
        let (_, data) = try await exchange("PUT", "/sharing/port", query: [], body: body, slow: false)
        return try SharingDocument(data)
    }
}
