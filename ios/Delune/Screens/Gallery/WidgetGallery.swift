import SwiftUI
import WidgetKit

/// The widgets as the Home and Lock Screen draw them, on a wallpaper, from demo albums
/// (`-demo-screen widgets`). Same views as the extension, so CI's screenshot is the real thing.
struct WidgetGallery: View {
    private let entry = WidgetGallery.demoEntry

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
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
                lockScreen
                    .padding(.top, 16)
            }
            .padding(.horizontal, 19)
            .padding(.top, 24)
            .padding(.bottom, 60)
        }
        .scrollIndicators(.hidden)
        .background { wallpaper.ignoresSafeArea() }
        .environment(\.colorScheme, .dark)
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

    /// The Lock Screen row: Identify, the download ring and its rectangle, and the Control Center control.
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
                DownloadsWidgetView(entry: entry, family: .accessoryCircular)
                    .frame(width: 60, height: 60)
                    .frame(width: 72, height: 72)
                    .background(.white.opacity(0.14), in: Circle())
            }
            .foregroundStyle(.white)
            HStack(spacing: 12) {
                ZStack {
                    Circle().fill(Color.brand)
                    Image(systemName: "waveform")
                        .font(.system(size: 24, weight: .semibold))
                        .foregroundStyle(.onBrand)
                }
                .frame(width: 48, height: 48)
                Text("Identify")
                    .font(.plex(size: 16, weight: .semibold, relativeTo: .headline))
                    .foregroundStyle(.white)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .frame(width: 160, height: 72)
            .background(.white.opacity(0.12), in: Capsule())
            .overlay(Capsule().strokeBorder(Color.brand.opacity(0.6), lineWidth: 1))
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
        }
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
                     album(DemoCatalogue.kidA)])
        return SnapshotEntry(date: Date(), snapshot: snapshot, images: images)
    }()
}
