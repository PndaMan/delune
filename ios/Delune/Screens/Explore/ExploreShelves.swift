import SwiftUI

/// Explore's last row: what the library took in lately, under the same name as on Search's home.
/// Hides when empty; a failed load keeps what showed and says so, with Try again.
struct ExploreShelves: View {
    @Environment(AppModel.self) private var app
    @State private var recent: [RecentAlbum] = []
    @State private var failure: APIError?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !recent.isEmpty || failure != nil {
                SectionHeader(RecentAlbum.shelfTitle).padding(.horizontal, Spacing.page)
            }
            if !recent.isEmpty {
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
            if let failure {
                ReasonLine(error: failure, retry: retry)
                    .padding(.horizontal, Spacing.page)
            }
        }
        .task { await load() }
        // Imports change what's recent.
        .onTopic(["downloads"]) { await load() }
    }

    /// Try again, only when asking again could help. (A computed closure: a ternary inside the
    /// view builder trips the type checker.)
    private var retry: (() -> Void)? {
        guard let failure, failure.isTransient else { return nil }
        return { Task { await load() } }
    }

    private func load() async {
        do {
            let fresh = try await app.api { try await $0.recentlyAdded() }
            withAnimation(.smooth) {
                recent = fresh
                failure = nil
            }
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            // Someone who may not see the library, or an older server: nothing to show.
            if case .server(let status, _, _) = failed, status == 403 || status == 404 { return }
            withAnimation(.smooth) { failure = failed }
        }
    }
}

extension RecentAlbum {
    /// One name for what the library took in lately, on Explore and Search alike.
    static let shelfTitle = "Recently added"
}
