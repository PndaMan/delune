import SwiftUI

/// Explore's last two rows: new releases from artists you follow, and what the library took in
/// lately. Each hides when empty.
struct ExploreShelves: View {
    @Environment(AppModel.self) private var app
    @State private var navigation = ExploreNavigation.shared
    @State private var radar: [RadarRelease] = []
    @State private var recent: [RecentAlbum] = []

    private var canSearch: Bool { app.permissions?.search ?? true }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            let releases = Array(radar.filter { !$0.inLibrary }.prefix(12))
            if canSearch, !releases.isEmpty {
                SectionHeader("New releases") { navigation.path.append(SearchRoute.radar) }
                    .padding(.horizontal, Spacing.page)
                Shelf {
                    ForEach(releases) { release in
                        RadarCard(release: release, width: 150)
                    }
                }
            }
            if !recent.isEmpty {
                SectionHeader("Recently imported").padding(.horizontal, Spacing.page)
                Shelf {
                    ForEach(recent) { album in
                        let hit = AlbumHit(title: album.title, artist: album.artist ?? "", year: album.year, cover: album.cover)
                        NavigationLink(value: SearchRoute.album(hit)) {
                            AlbumTile(cover: album.cover, title: album.title, artist: album.artist, zoomID: nil, width: 150,
                                      inLibrary: true) {
                                Text(album.artist ?? "")
                            }
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .task { await load() }
        // Imports change what's recent; follows change new releases.
        .onTopic(["downloads", "follows"]) { await load() }
    }

    private func load() async {
        let d: [RadarRelease]? = canSearch ? (try? await app.api { try await $0.radar() }) : nil
        let r = try? await app.api { try await $0.recentlyAdded() }
        withAnimation(.smooth) {
            radar = d ?? []
            recent = r ?? []
        }
    }
}
