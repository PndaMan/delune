import Foundation
#if canImport(Security)
    import Security
#endif

// People, roles, limits, invites and the server's addresses (api.rs: Role, Quota, Person, People,
// MemberDefaults, Invite, PasswordReset, NewPassword, ServerSettings, Preferences). The rules for who
// may change whom mirror the server (people_rules.rs, web/src/lib/roles.ts): they only decide what
// the app shows. The server is the real gate.

// MARK: - Roles and limits

/// A named set of permissions. Any other combination reads as Custom.
enum Role: String, Codable, Sendable, CaseIterable, Identifiable {
    case admin, manager, member, listener, custom
    var id: String { rawValue }

    init(from decoder: any Decoder) throws {
        self = Role(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .custom
    }

    var label: String {
        switch self {
        case .admin: "Admin"
        case .manager: "Manager"
        case .member: "Member"
        case .listener: "Listener"
        case .custom: "Custom"
        }
    }

    /// The roles anyone but Navidrome hands out.
    static let presets: [Role] = [.manager, .member, .listener]

    /// What a preset switches on; nil for Custom.
    var permissions: Permissions? {
        switch self {
        case .admin: .all
        case .manager:
            Permissions(search: true, download: true, request: true, skipApproval: true, approve: true, delete: true,
                        people: true, settings: false, soulseek: true)
        case .member: Permissions(search: true, download: true, request: true)
        case .listener: Permissions(request: true)
        case .custom: nil
        }
    }

    /// The role these permissions read as.
    static func of(admin: Bool, _ permissions: Permissions) -> Role {
        if admin { return .admin }
        return presets.first { $0.permissions.map { PermissionKey.same($0, permissions) } ?? false } ?? .custom
    }
}

/// The nine switches, in the order People shows them.
enum PermissionKey: String, CaseIterable, Identifiable, Sendable {
    case search, download, request, skipApproval, approve, delete, people, settings, soulseek
    var id: String { rawValue }

    var label: String {
        switch self {
        case .search: "Search"
        case .download: "Download"
        case .request: "Ask for albums"
        case .skipApproval: "Import without review"
        case .approve: "Approve for others"
        case .delete: "Delete from the library"
        case .people: "Manage people"
        case .settings: "Server settings"
        case .soulseek: "Soulseek"
        }
    }

    var keyPath: WritableKeyPath<Permissions, Bool> {
        switch self {
        case .search: \.search
        case .download: \.download
        case .request: \.request
        case .skipApproval: \.skipApproval
        case .approve: \.approve
        case .delete: \.delete
        case .people: \.people
        case .settings: \.settings
        case .soulseek: \.soulseek
        }
    }

    static func same(_ a: Permissions, _ b: Permissions) -> Bool {
        allCases.allSatisfy { a[keyPath: $0.keyPath] == b[keyPath: $0.keyPath] }
    }
}

/// How much one person may download. nil: no limit.
struct Quota: Codable, Sendable, Equatable {
    /// New albums started in any 24 hours.
    var albumsPerDay: Int?
    /// Albums downloading or being looked for at once.
    var atOnce: Int?

    static let none = Quota()

    enum Kind: Sendable { case perDay, atOnce }

    /// Where a limit starts when someone turns "No limit" off (web: lib/quota.ts).
    static func start(_ kind: Kind) -> Int { kind == .perDay ? 5 : 2 }
    static let most = 999

    /// One step up or down; never below 1. "No limit" is its own button.
    static func step(_ value: Int?, _ kind: Kind, by delta: Int) -> Int {
        guard let value else { return start(kind) }
        return min(most, max(1, value + delta))
    }

    /// "5 a day", "2 at once" or "No limit".
    static func label(_ value: Int?, _ kind: Kind) -> String {
        guard let value else { return "No limit" }
        return kind == .perDay ? "\(value) a day" : "\(value) at once"
    }

    subscript(kind: Kind) -> Int? {
        get { kind == .perDay ? albumsPerDay : atOnce }
        set { if kind == .perDay { albumsPerDay = newValue } else { atOnce = newValue } }
    }
}

// MARK: - People

/// One person in `GET /api/v1/users`.
struct Person: Codable, Sendable, Equatable, Identifiable {
    var username: String
    /// Their name in Navidrome, when it has one.
    var name: String? = nil
    var admin: Bool
    var permissions: Permissions
    var role: Role? = nil
    var quota: Quota? = nil
    /// New albums started in the last 24 hours.
    var albumsToday: Int? = nil
    /// Albums downloading or being looked for now.
    var active: Int? = nil
    /// Unix seconds; 0 before their first sign-in to delune.
    var lastLogin: Int64
    var avatar: Int?
    var sessions: Int
    var id: String { username }

    /// "Maya Okafor" → "Maya"; else the username, capitalised.
    var firstName: String {
        name?.split(whereSeparator: \.isWhitespace).first.map(String.init) ?? username.firstName
    }

    var currentRole: Role { role ?? Role.of(admin: admin, permissions) }

    /// The line under someone in People: their role, then what's going on with them.
    var line: String {
        if lastLogin == 0 { return "Not signed in yet" }
        let role = currentRole.label
        if let active, active > 0 { return "\(role), \(active) on the way" }
        if let today = albumsToday, today > 0 { return "\(role), \(today) today" }
        return role
    }
}

/// What someone new gets the first time delune hears of them.
struct MemberDefaults: Codable, Sendable, Equatable {
    var role: Role
    var permissions: Permissions
    var quota: Quota

    static let standard = MemberDefaults(
        role: .member, permissions: Role.member.permissions!, quota: Quota(albumsPerDay: 5, atOnce: nil))

    init(role: Role, permissions: Permissions, quota: Quota) {
        self.role = role
        self.permissions = permissions
        self.quota = quota
    }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        permissions = try c.decode(Permissions.self, forKey: .permissions)
        quota = try c.decodeIfPresent(Quota.self, forKey: .quota) ?? .none
        role = try c.decodeIfPresent(Role.self, forKey: .role) ?? Role.of(admin: false, permissions)
    }
}

struct People: Codable, Sendable, Equatable {
    var requireApproval: Bool
    var people: [Person]
    /// Older servers leave it out.
    var defaults: MemberDefaults? = nil
}

/// `PUT /api/v1/users/defaults`: a preset role wins over permissions.
struct MemberDefaultsUpdate: Encodable, Sendable {
    var role: Role?
    var permissions: Permissions?
    var quota: Quota
}

/// `POST /api/v1/users`. The password goes to Navidrome; nothing keeps it.
struct Invite: Encodable, Sendable {
    var username: String
    var name: String?
    var password: String
}

/// `POST /api/v1/users/{username}/password`.
struct PasswordReset: Encodable, Sendable {
    var password: String?
}

/// The new password, shown once.
struct NewPassword: Codable, Sendable, Equatable {
    var username: String
    var password: String
}

// MARK: - Who may change whom

enum PeopleRules {
    /// Whether `me` may change `person`'s switches, role, limits or sessions at all.
    static func mayEdit(_ me: Me, _ person: Person) -> Bool {
        guard me.permissions.people, person.username != me.username, !person.admin else { return false }
        return me.admin || !person.permissions.people
    }

    /// Whether `me` may flip one switch on someone they may edit.
    static func mayGrant(_ me: Me, _ key: PermissionKey) -> Bool {
        if me.admin { return true }
        if key == .people || key == .settings { return false }
        return me.permissions[keyPath: key.keyPath]
    }

    /// Whether `me` may move someone (or the member defaults) from `current` to a preset role.
    static func mayPick(_ me: Me, from current: Permissions, to role: Role) -> Bool {
        guard role != .admin, role != .custom, let next = role.permissions else { return false }
        if me.admin { return true }
        return PermissionKey.allCases.allSatisfy {
            current[keyPath: $0.keyPath] == next[keyPath: $0.keyPath] || mayGrant(me, $0)
        }
    }

    /// "Reset password": the people `mayEdit` allows, and only when Navidrome holds passwords.
    static func mayResetPassword(_ me: Me, _ person: Person) -> Bool {
        me.mode == .navidrome && mayEdit(me, person)
    }

    /// Making Navidrome accounts: its admins only.
    static func mayInvite(_ me: Me) -> Bool {
        me.mode == .navidrome && me.admin && me.permissions.people
    }

    /// Who is an admin changes in Navidrome, by its admins, never for themselves.
    static func mayChangeAdmin(_ me: Me, _ person: Person) -> Bool {
        me.admin && me.mode == .navidrome && person.username != me.username
    }

    enum ServerAccess { case edit, read }

    /// Settings → Server's addresses: change them, only look, or nothing.
    static func serverAccess(_ me: Me) -> ServerAccess? {
        if me.permissions.settings { return .edit }
        if me.permissions.people { return .read }
        return nil
    }
}

// MARK: - Passwords

/// Three-word passwords from the server's EFF word list (`passwords.rs`, web: lib/passwords.ts).
enum Passwords {
    /// Navidrome's and delune's shortest password.
    static let minimum = 8

    /// The bundled list, read once.
    static let words: [String] = {
        guard let url = Bundle.main.url(forResource: "words", withExtension: "txt"),
              let text = try? String(contentsOf: url, encoding: .utf8) else { return [] }
        return parse(text)
    }()

    static func parse(_ text: String) -> [String] {
        text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// Three words joined by hyphens, picked with the system's secure random source. nil only when
    /// the list is missing or randomness fails.
    static func threeWords(from words: [String] = words) -> String? {
        guard !words.isEmpty else { return nil }
        var picked: [String] = []
        for _ in 0..<3 {
            guard let i = secureIndex(below: words.count) else { return nil }
            picked.append(words[i])
        }
        return picked.joined(separator: "-")
    }

    /// A uniform number below `n`, rejecting values that would bias the result.
    static func secureIndex(below n: Int) -> Int? {
        precondition(n > 0)
        let bound = UInt32(n)
        let zone = UInt32.max - (UInt32.max % bound)
        for _ in 0..<64 {
            var value: UInt32 = 0
            let status = withUnsafeMutableBytes(of: &value) { SecRandomCopyBytes(kSecRandomDefault, 4, $0.baseAddress!) }
            guard status == errSecSuccess else { return nil }
            if value < zone { return Int(value % bound) }
        }
        return nil
    }
}

// MARK: - The server's addresses

/// `GET /api/v1/settings/server`: where people reach things, and how long the trash keeps files.
struct ServerAddresses: Codable, Sendable, Equatable {
    var publicUrl: String?
    /// Set by `DELUNE_PUBLIC_URL`, which wins over the saved setting.
    var publicUrlLocked: Bool
    var navidromeUrl: String?
    var iosAppUrl: String?
    var trashDays: Int
}

/// `PUT /api/v1/settings/server`. Left out: unchanged. Empty clears an address.
struct ServerAddressesUpdate: Encodable, Sendable, Equatable {
    var publicUrl: String?
    var navidromeUrl: String?
    var iosAppUrl: String?
    var trashDays: Int?
}

/// What gets shared when someone is given a password: who, where to sign in, the password. The
/// same text as the web (web: lib/share-message.ts).
enum ShareMessage {
    /// After an invite: every address they might sign in at, then their login.
    static func invite(name: String, username: String, password: String, addresses: ServerAddresses?, fallback: String) -> String {
        let delune = nonEmpty(addresses?.publicUrl) ?? fallback
        return [
            "\(name), you're in.",
            "delune: \(delune)",
            nonEmpty(addresses?.navidromeUrl).map { "Navidrome: \($0)" },
            nonEmpty(addresses?.iosAppUrl).map { "iPhone app: \($0)" },
            connectLink(delune).map { "Open in the app: \($0)" },
            "Username: \(username)",
            "Password: \(password)",
        ]
        .compactMap { $0 }
        .joined(separator: "\n")
    }

    /// After a reset: Navidrome's address (or delune's), then the login.
    static func reset(name: String, username: String, password: String, addresses: ServerAddresses?, fallback: String) -> String {
        let where_ = nonEmpty(addresses?.navidromeUrl).map { "Navidrome: \($0)" }
            ?? "delune: \(nonEmpty(addresses?.publicUrl) ?? fallback)"
        return ["\(name), your password is new.", where_, "Username: \(username)", "Password: \(password)"]
            .joined(separator: "\n")
    }

    /// `delune://connect?server=<address>`: a tap in Messages opens the app with the address
    /// filled in. Encoded as the web's `encodeURIComponent` does, so both send the same text.
    static func connectLink(_ server: String) -> String? {
        let server = server.trimmingCharacters(in: .whitespaces)
        guard !server.isEmpty else { return nil }
        var allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
        allowed.insert(charactersIn: "-_.!~*'()")
        guard let encoded = server.addingPercentEncoding(withAllowedCharacters: allowed) else { return nil }
        return "delune://connect?server=\(encoded)"
    }

    private static func nonEmpty(_ value: String?) -> String? {
        guard let value = value?.trimmingCharacters(in: .whitespaces), !value.isEmpty else { return nil }
        return value
    }
}

/// "Nan Smith" → "nansmith": the username Invite suggests (lowercase letters and digits).
enum Usernames {
    static func suggest(from name: String) -> String {
        String(name.lowercased().unicodeScalars.filter { CharacterSet.lowercaseLetters.contains($0) && $0.isASCII
            || CharacterSet.decimalDigits.contains($0) && $0.isASCII }.map(Character.init))
    }
}

// MARK: - Sources

/// One source in someone's order, and whether it's on.
struct SourceChoice: Codable, Sendable, Equatable, Identifiable {
    /// The server's provider id: `soulseek`, `bandcamp`, `sound-cloud`, ...
    var source: String
    var enabled: Bool
    var id: String { source }

    var label: String {
        switch source {
        case "soulseek": "Soulseek"
        case "bandcamp": "Bandcamp"
        case "sound-cloud": "SoundCloud"
        case "qobuz": "Qobuz"
        case "tidal": "Tidal"
        case "deezer": "Deezer"
        case "youtube-music": "YouTube Music"
        case "spotify": "Spotify"
        default: source.firstName
        }
    }
}

// MARK: - Wishlist titles

extension WishlistItem {
    /// The album over its artist. The server sends only the query ("Big Thief Dragon New Mountain
    /// I Believe in You"), so the cover's address, which names both when they're known, splits it;
    /// else "Artist - Album" splits at the dash; else the query stays whole.
    var display: (title: String, artist: String?) {
        if let album, !album.isEmpty { return (album, artist?.isEmpty == false ? artist : nil) }
        if let cover, let parts = URLComponents(string: cover)?.percentEncodedQueryItems {
            // The server writes spaces as "+" (form encoding).
            func value(_ name: String) -> String? {
                parts.first { $0.name == name }?.value?.replacingOccurrences(of: "+", with: " ")
                    .removingPercentEncoding?.trimmingCharacters(in: .whitespaces)
            }
            let album = value("album")
            let artist = value("artist")
            if let album, !album.isEmpty { return (album, artist?.isEmpty == false ? artist : nil) }
        }
        for dash in [" - ", " – ", " — "] {
            if let range = query.range(of: dash) {
                let artist = query[..<range.lowerBound].trimmingCharacters(in: .whitespaces)
                let album = query[range.upperBound...].trimmingCharacters(in: .whitespaces)
                if !artist.isEmpty, !album.isEmpty { return (album, artist) }
            }
        }
        return (query, nil)
    }
}
