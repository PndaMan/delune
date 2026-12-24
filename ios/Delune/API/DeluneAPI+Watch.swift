import Foundation

// What delune watches for each person (api.rs, "Concert", "Upgrades"): new releases (in `Explore`),
// concerts near their city, and library albums a better copy could replace.

/// An upcoming concert by an artist you play, near the city you set.
struct Concert: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// Like `tm:G5vYZ9pQx`.
    var id: String
    var artist: String
    /// The local date, `2027-03-14`.
    var date: String
    /// The local start time, `20:00`.
    var time: String?
    var venue: String?
    var city: String?
    /// Always https, on the ticket seller's site.
    var tickets: String?

    private var day: Date? {
        let parser = DateFormatter()
        parser.calendar = Calendar(identifier: .gregorian)
        parser.locale = Locale(identifier: "en_US_POSIX")
        parser.dateFormat = "yyyy-MM-dd"
        return parser.date(from: date)
    }

    /// "Sat 29 Mar".
    var shortDate: String {
        day?.formatted(.dateTime.weekday(.abbreviated).day().month(.abbreviated)) ?? date
    }

    /// "Sat 29 Mar, 20:00".
    var when: String { time.map { "\(shortDate), \($0)" } ?? shortDate }

    var dayNumber: String { day?.formatted(.dateTime.day()) ?? "" }
    var month: String { day?.formatted(.dateTime.month(.abbreviated)) ?? "" }

    var ticketsURL: URL? {
        guard let tickets, let url = URL(string: tickets), url.scheme == "https" else { return nil }
        return url
    }
}

/// `GET /api/v1/concerts`
struct Concerts: Codable, Sendable, Equatable {
    /// The server can look concerts up (it has a Ticketmaster key).
    var available: Bool
    /// Yours; none means concert alerts are off.
    var city: String?
    var concerts: [Concert]
}

struct ConcertCity: Codable, Sendable, Equatable {
    var city: String?
}

/// A library album a better copy could replace.
struct UpgradeAlbum: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// The album's id in Navidrome.
    var id: String
    var artist: String
    var title: String
    var year: Int?
    var cover: String?
    /// What the library has, like `MP3 320` or `FLAC 16/44.1`.
    var quality: String
    var lossy: Bool
    var target: MinQuality
    /// A better copy found on Soulseek ahead of time, like `FLAC 24/96`. Upgrade then gets it.
    var better: String? = nil

    /// "FLAC" or "Hi-res FLAC".
    var targetLabel: String { target == .hiRes ? "Hi-res FLAC" : "FLAC" }

    /// The copy found ahead, when there is one: the row points at it and its button is Get.
    var found: String? {
        guard let better = better?.trimmingCharacters(in: .whitespaces), !better.isEmpty else { return nil }
        return better
    }

    /// Where the row's arrow points: the copy found ahead, or what Upgrade hunts for.
    var toLabel: String { found ?? targetLabel }

    /// Whether that is hi-res: `FLAC 24/96` is (deeper than 16 bits or faster than 48 kHz),
    /// `FLAC 16/44.1` isn't. With nothing found, the target says.
    var toIsHiRes: Bool {
        guard let found else { return target == .hiRes }
        return Self.isHiRes(found)
    }

    static func isHiRes(_ label: String) -> Bool {
        guard let token = label.split(separator: " ").first(where: { $0.contains("/") }) else { return false }
        let parts = token.split(separator: "/")
        guard parts.count == 2, let bits = Int(parts[0]), let rate = Double(parts[1]) else { return false }
        return bits > 16 || rate > 48
    }
}

/// `GET /api/v1/library/upgrades`
struct Upgrades: Codable, Sendable, Equatable {
    var albums: [UpgradeAlbum]
    /// When the last whole look through the library finished.
    var checkedAt: Int64?
    /// How far the first look has got, while the list covers part of the library.
    var progress: CheckProgress?
}

extension DeluneAPI {
    /// Your concerts; only `artist`'s when given. Older servers answer 404.
    func concerts(artist: String? = nil) async throws -> Concerts {
        try await get("/concerts", query: artist.map { [URLQueryItem(name: "artist", value: $0)] } ?? [])
    }

    /// Concert alerts on for `city`, or off with nil. 409 `concerts-off` without a Ticketmaster key.
    func setConcertCity(_ city: String?) async throws -> Concerts {
        try await send("PUT", "/concerts/city", body: ConcertCity(city: city))
    }

    /// For people who may approve.
    func upgrades() async throws -> Upgrades { try await get("/library/upgrades") }

    /// Hunt a FLAC copy of one album; it replaces the old one only once imported from review.
    func upgrade(_ id: String) async throws -> Hunt { try await send("POST", "/library/upgrades/\(id.pathEscaped)") }

    /// The next twenty.
    func upgradeAll() async throws -> HuntBatch { try await send("POST", "/library/upgrades/all") }
}
