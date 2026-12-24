import SwiftUI
import WidgetKit

/// The widgets as the Home and Lock Screen draw them, on a wallpaper, from demo albums
/// (`-demo-screen widgets`, and `widgets-new` for the second page). Same views as the extension,
/// so CI's screenshot is the real thing.
struct WidgetGallery: View {
    enum Page {
        /// Downloads, the pick and recently added.
        case home
        /// New releases, then the Lock Screen.
        case releases
    }

    var page: Page = .home
    private let entry = WidgetGallery.demoEntry

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                switch page {
                case .home: homePage
                case .releases: releasesPage
                }
            }
            .padding(.horizontal, 19)
            .padding(.top, 24)
            .padding(.bottom, 60)
        }
        .scrollIndicators(.hidden)
        .background { wallpaper.ignoresSafeArea() }
        .environment(\.colorScheme, .dark)
    }

    @ViewBuilder
    private var homePage: some View {
        tile(.systemMedium) { DownloadsWidgetView(entry: entry, family: .systemMedium) }
        HStack(spacing: 18) {
            tile(.systemSmall, inset: false) {
                ZStack {
                    PickWidgetView.background(entry)
                    PickWidgetView(entry: entry).padding(16)
                }
            }
            tile(.systemSmall) { DownloadsWidgetView(entry: entry, family: .systemSmall) }
        }
        tile(.systemMedium) { RecentWidgetView(entry: entry, family: .systemMedium) }
        HStack(spacing: 18) {
            tile(.systemSmall) { RecentWidgetView(entry: entry, family: .systemSmall) }
            tile(.systemSmall) { DownloadsWidgetView(entry: emptyEntry, family: .systemSmall) }
        }
    }

    @ViewBuilder
    private var releasesPage: some View {
        HStack(spacing: 18) {
            tile(.systemSmall, inset: false) {
                ZStack {
                    FollowedNewWidgetView.background(entry)
                    FollowedNewWidgetView(entry: entry).padding(16)
                }
            }
            tile(.systemSmall) { DownloadsWidgetView(entry: readyEntry, family: .systemSmall) }
        }
        tile(.systemMedium) { OutThisWeekWidgetView(entry: entry) }
        lockScreen
            .padding(.top, 16)
    }

    /// A widget's rounded tile at its Home Screen size.
    private func tile<Content: View>(_ family: WidgetFamily, inset: Bool = true, @ViewBuilder _ content: () -> Content) -> some View {
        content()
            .padding(inset ? 16 : 0)
            .frame(width: family == .systemMedium ? 364 : 170, height: 170)
            .background { WidgetSky() }
            .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous).strokeBorder(.white.opacity(0.1), lineWidth: 1))
            .shadow(color: .black.opacity(0.35), radius: 15, y: 10)
    }

    /// The Lock Screen: Identify, the download rectangle and the upgrades count, then the download
    /// ring and the Control Center control.
    private var lockScreen: some View {
        VStack(spacing: 18) {
            HStack(spacing: 12) {
                IdentifyAccessoryView()
                    .frame(width: 72, height: 72)
                    .background(.white.opacity(0.14), in: Circle())
                DownloadsWidgetView(entry: entry, family: .accessoryRectangular)
                    .padding(.horizontal, 12)
                    .frame(width: 172, height: 72)
                    .background(.white.opacity(0.14), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                UpgradesAccessoryView(entry: entry)
                    .frame(width: 72, height: 72)
                    .background(.white.opacity(0.14), in: Circle())
            }
            .foregroundStyle(.white)
            HStack(spacing: 12) {
                DownloadsWidgetView(entry: entry, family: .accessoryCircular)
                    .frame(width: 60, height: 60)
                    .frame(width: 72, height: 72)
                    .background(.white.opacity(0.14), in: Circle())
                    .foregroundStyle(.white)
                controlCapsule
                Spacer(minLength: 0)
            }
        }
    }

    /// The Identify control as Control Center shows it.
    private var controlCapsule: some View {
        HStack(spacing: 12) {
            ZStack {
                Circle().fill(Color.brand)
                Image(systemName: "waveform")
                    .font(.glyph(.section, weight: .semibold))
                    .foregroundStyle(.onBrand)
            }
            .frame(width: 48, height: 48)
            Text("Identify")
                .font(.plex(.rowTitle, weight: .semibold))
                .foregroundStyle(.white)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .frame(width: 160, height: 72)
        .background(.white.opacity(0.12), in: Capsule())
        .overlay(Capsule().strokeBorder(Color.brand.opacity(0.6), lineWidth: 1))
        .accessibilityElement(children: .combine)
    }

    private var wallpaper: some View {
        ZStack {
            Color(hex: 0x10132A)
            RadialGradient(colors: [Color(hex: 0x54429C), .clear], center: UnitPoint(x: 0.3, y: 0.2), startRadius: 0, endRadius: 420)
            RadialGradient(colors: [Color(hex: 0x1F5560), .clear], center: UnitPoint(x: 0.8, y: 0.8), startRadius: 0, endRadius: 380)
        }
    }

    // MARK: Demo data

    private var emptyEntry: SnapshotEntry {
        var snapshot = entry.snapshot
        snapshot.downloads = []
        snapshot.readyToCheck = 0
        return SnapshotEntry(date: entry.date, snapshot: snapshot)
    }

    /// Nothing downloading, two waiting in Ready to check.
    private var readyEntry: SnapshotEntry {
        var snapshot = entry.snapshot
        snapshot.downloads = []
        return SnapshotEntry(date: entry.date, snapshot: snapshot, images: entry.images)
    }

    static let demoEntry: SnapshotEntry = {
        func album(_ demo: DemoAlbum) -> WidgetAlbum {
            WidgetAlbum(id: demo.title, title: demo.title, artist: demo.artist, year: demo.year, image: demo.title,
                        link: DeluneLink.album(artist: demo.artist, title: demo.title))
        }
        let shown = [DemoCatalogue.untrue, DemoCatalogue.rounds, DemoCatalogue.dragon, DemoCatalogue.okComputer,
                     DemoCatalogue.punisher, DemoCatalogue.jubilee, DemoCatalogue.kidA]
        var images: [String: Data] = [:]
        for demo in shown {
            images[demo.title] = DemoCovers.draw(seed: demo.artist + "\u{1F}" + demo.title, size: 360).jpegData(compressionQuality: 0.85)
        }
        // Followed artists' releases from the last few days (as in DemoFixtures.newReleases).
        let now = Date()
        func release(_ artist: String, _ title: String, daysAgo: Int) -> WidgetAlbum {
            let key = "release " + artist + "\u{1F}" + title
            images[key] = DemoCovers.draw(seed: artist + "\u{1F}" + title, size: 360).jpegData(compressionQuality: 0.85)
            let day = Calendar.current.date(byAdding: .day, value: -daysAgo, to: Calendar.current.startOfDay(for: now))
            return WidgetAlbum(id: key, title: title, artist: artist, year: 2026, image: key,
                               link: DeluneLink.album(artist: artist, title: title), released: day)
        }
        var followedNew = release("Burial", "Dreamfear", daysAgo: 0)
        followedNew.artistImage = "artist Burial"
        images["artist Burial"] = DemoCovers.draw(seed: "Burial", size: 160).jpegData(compressionQuality: 0.85)
        let week = [followedNew, release("Four Tet", "Three", daysAgo: 1),
                    release("Mitski", "The Land Is Inhospitable and So Are We", daysAgo: 3),
                    release("Caroline Polachek", "Desire, I Want to Turn Into You", daysAgo: 5)]
        let snapshot = WidgetSnapshot(
            updatedAt: Date(), signedIn: true, accent: WidgetTone(Palette.current.brand),
            downloads: [
                WidgetDownload(id: "untrue", title: "Untrue", artist: "Burial", status: .downloading, progress: 0.66,
                               filesDone: 9, filesTotal: 13, image: DemoCatalogue.untrue.title),
                WidgetDownload(id: "rounds", title: "Rounds", artist: "Four Tet", status: .queued, progress: 0,
                               filesDone: 0, filesTotal: 10, image: DemoCatalogue.rounds.title),
            ],
            readyToCheck: 2,
            pick: album(DemoCatalogue.dragon),
            recent: [album(DemoCatalogue.okComputer), album(DemoCatalogue.punisher), album(DemoCatalogue.jubilee),
                     album(DemoCatalogue.kidA)],
            followedNew: followedNew,
            outThisWeek: week,
            upgrades: 38)
        return SnapshotEntry(date: now, snapshot: snapshot, images: images)
    }()
}
