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

    /// Every image file the snapshot points at.
    var imageKeys: Set<String> {
        Set(downloads.compactMap(\.image) + recent.compactMap(\.image) + [pick?.image].compactMap { $0 })
    }

    static let signedOut = WidgetSnapshot(updatedAt: .distantPast, signedIn: false)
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
        ]
    )
}
