import Foundation

// What the widgets show, written by the app into the App Group container whenever it refreshes and
// read by the widget extension. The widgets never talk to the server and never see a token: covers
// travel as small JPEGs next to the snapshot (`SnapshotStore`), named by `image`.
//
// Adding a widget: add its data here (optional, so older snapshots still decode), fill it in
// `WidgetPublisher` (app), and give the widget a `SnapshotProvider` (extension).

/// Everything the widgets know, as of `updatedAt`.
struct WidgetSnapshot: Codable, Sendable, Equatable {
    /// Bumped when a change can't decode from older snapshots; readers ignore other versions.
    static let currentVersion = 1

    var version = WidgetSnapshot.currentVersion
    var updatedAt: Date
    /// The phone is paired and signed in. Signed out, widgets say so instead of showing old data.
    var signedIn: Bool
    /// The account's accent, so widgets match the app.
    var accent: WidgetTone?
    /// Downloads on their way, newest first.
    var downloads: [WidgetDownload] = []
    /// Downloads waiting in Ready to check.
    var readyToCheck: Int = 0
    /// Explore's pick of the day.
    var pick: WidgetAlbum?
    /// Albums most recently added to the library, newest first.
    var recent: [WidgetAlbum] = []
    /// The newest release from an artist someone follows that the library doesn't have yet.
    var followedNew: WidgetAlbum? = nil
    /// Releases from followed artists out in the last week, newest first.
    var outThisWeek: [WidgetAlbum] = []
    /// Library albums a better copy could replace. nil for people who can't see upgrades.
    var upgrades: Int? = nil

    /// Every image file the snapshot points at.
    var imageKeys: Set<String> {
        let albums = recent + outThisWeek + [pick, followedNew].compactMap { $0 }
        return Set(downloads.compactMap(\.image) + albums.compactMap(\.image) + albums.compactMap(\.artistImage))
    }

    static let signedOut = WidgetSnapshot(updatedAt: .distantPast, signedIn: false)
}

extension WidgetSnapshot {
    /// Fields added later may be missing from a snapshot an older app wrote: they decode as their
    /// defaults, so updating doesn't blank the widgets until the app runs.
    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        version = try container.decodeIfPresent(Int.self, forKey: .version) ?? 0
        updatedAt = try container.decode(Date.self, forKey: .updatedAt)
        signedIn = try container.decode(Bool.self, forKey: .signedIn)
        accent = try container.decodeIfPresent(WidgetTone.self, forKey: .accent)
        downloads = try container.decodeIfPresent([WidgetDownload].self, forKey: .downloads) ?? []
        readyToCheck = try container.decodeIfPresent(Int.self, forKey: .readyToCheck) ?? 0
        pick = try container.decodeIfPresent(WidgetAlbum.self, forKey: .pick)
        recent = try container.decodeIfPresent([WidgetAlbum].self, forKey: .recent) ?? []
        followedNew = try container.decodeIfPresent(WidgetAlbum.self, forKey: .followedNew)
        outThisWeek = try container.decodeIfPresent([WidgetAlbum].self, forKey: .outThisWeek) ?? []
        upgrades = try container.decodeIfPresent(Int.self, forKey: .upgrades)
    }
}

/// A colour in light and dark, as 0xRRGGBB.
struct WidgetTone: Codable, Sendable, Equatable {
    var light: UInt32
    var dark: UInt32
}

/// An album as a widget shows it: a cover and two lines.
struct WidgetAlbum: Codable, Sendable, Equatable, Identifiable {
    var id: String
    var title: String
    var artist: String?
    var year: Int?
    /// The cover's file in the store, if there is one.
    var image: String?
    /// Where tapping it goes.
    var link: URL?
    /// The day it came out (or comes out), for new releases.
    var released: Date? = nil
    /// The artist's photo's file in the store, for new releases.
    var artistImage: String? = nil
}

/// One download on its way.
struct WidgetDownload: Codable, Sendable, Equatable, Identifiable {
    enum Status: String, Codable, Sendable {
        case queued, downloading
    }

    var id: String
    var title: String
    var artist: String?
    var status: Status
    /// 0...1, by bytes.
    var progress: Double
    var filesDone: Int
    var filesTotal: Int
    var image: String?
}

extension WidgetSnapshot {
    /// How long a download's progress may stand on the Home Screen without the app to update it.
    static let downloadsLast: TimeInterval = 15 * 60

    /// When the downloads in it stop being worth showing: the app hasn't been back to update them.
    var downloadsGoStale: Date { updatedAt.addingTimeInterval(Self.downloadsLast) }

    /// The snapshot as of `date`: downloads whose progress is too old to trust are left out, so the
    /// widget never shows "42%" for hours. What's ready to check stays.
    func asOf(_ date: Date) -> WidgetSnapshot {
        guard !downloads.isEmpty, date >= downloadsGoStale else { return self }
        var fresh = self
        fresh.downloads = []
        return fresh
    }

    /// How long a release counts as out this week.
    static let weekLong: TimeInterval = 7 * 24 * 60 * 60

    /// This week's releases as of `date`: older ones drop out without the app having to run.
    func outThisWeek(asOf date: Date) -> [WidgetAlbum] {
        outThisWeek.filter { album in
            guard let released = album.released else { return true }
            return date.timeIntervalSince(released) < Self.weekLong
        }
    }

    /// The download the widgets lead with: the furthest along of those downloading, else the newest.
    var leadDownload: WidgetDownload? {
        downloads.filter { $0.status == .downloading }.max { $0.progress < $1.progress } ?? downloads.first
    }

    /// Placeholder and gallery data: real-looking albums, no images.
    static let preview = WidgetSnapshot(
        updatedAt: Date(timeIntervalSince1970: 1_766_000_000),
        signedIn: true,
        accent: nil,
        downloads: [
            WidgetDownload(id: "a", title: "Untrue", artist: "Burial", status: .downloading, progress: 0.66,
                           filesDone: 6, filesTotal: 9, image: nil),
            WidgetDownload(id: "b", title: "Rounds", artist: "Four Tet", status: .queued, progress: 0,
                           filesDone: 0, filesTotal: 10, image: nil),
        ],
        readyToCheck: 2,
        pick: WidgetAlbum(id: "p", title: "Spirit of Eden", artist: "Talk Talk", year: 1988),
        recent: [
            WidgetAlbum(id: "1", title: "OK Computer", artist: "Radiohead", year: 1997),
            WidgetAlbum(id: "2", title: "Punisher", artist: "Phoebe Bridgers", year: 2020),
            WidgetAlbum(id: "3", title: "Jubilee", artist: "Japanese Breakfast", year: 2021),
            WidgetAlbum(id: "4", title: "Kid A", artist: "Radiohead", year: 2000),
        ],
        followedNew: WidgetAlbum(id: "n", title: "Antidawn", artist: "Burial", year: 2022,
                                 released: Date(timeIntervalSince1970: 1_766_000_000)),
        outThisWeek: [
            WidgetAlbum(id: "w1", title: "Antidawn", artist: "Burial", year: 2022),
            WidgetAlbum(id: "w2", title: "Wall of Eyes", artist: "The Smile", year: 2024),
            WidgetAlbum(id: "w3", title: "Lost Souls", artist: "Doves", year: 2000),
            WidgetAlbum(id: "w4", title: "Moon Safari", artist: "Air", year: 1998),
        ],
        upgrades: 38
    )
}
