import SwiftUI

/// An artist: what the library holds by them, then their discography from Deezer (spec C4).
struct ArtistView: View {
    let name: String

    @Environment(AppModel.self) private var app
    @State private var info: ArtistInfo?
    /// Why the lookup failed: nil while it hasn't, `.server(404, ...)` when Deezer doesn't know them.
    @State private var failure: APIError?

    private let columns = [GridItem(.flexible(), spacing: Spacing.m, alignment: .top),
                           GridItem(.flexible(), spacing: Spacing.m, alignment: .top)]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header
                if let failure, case .server(404, _, _) = failure {
                    EmptyState("Nothing found for \u{201C}\(name)\u{201D}", illumination: 0.2,
                               actionTitle: "Search Soulseek anyway") { Router.shared.search(name) }
                } else if let failure {
                    ErrorState(failure) { Task { await load() } }
                } else if let info {
                    discography(info)
                } else {
                    LazyVGrid(columns: columns, spacing: Spacing.xl) {
                        ForEach(0..<4, id: \.self) { _ in
                            RoundedRectangle(cornerRadius: Radius.xl).fill(Color.washMuted.opacity(0.5))
                                .aspectRatio(1, contentMode: .fit)
                        }
                    }
                    .padding(.horizontal, Spacing.page)
                    .padding(.top, Spacing.section)
                }
            }
            .padding(.bottom, 64)
        }
        .background { AlbumGlow(cover: info?.picture) }
        .nightSky()
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
    }

    private func load() async {
        let name = name
        failure = nil
        do {
            let found = try await app.api { try await $0.artist(name) }
            withAnimation(.smooth) { info = found }
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            withAnimation(.smooth) { failure = failed }
        }
    }

    // MARK: Header

    private var header: some View {
        VStack(alignment: .center, spacing: 0) {
            CoverArt(info?.picture, size: 148, cornerRadius: 74)
                .shadow(color: .black.opacity(0.5), radius: 24, y: 12)
                .padding(.top, Spacing.m)
            Text(info?.name ?? name)
                .font(.plex(size: 40, weight: .bold, relativeTo: .largeTitle))
                .tracking(-1.2)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
                .lineLimit(2)
                .minimumScaleFactor(0.7)
                .padding(.top, Spacing.l)
            Text(facts)
                .font(.plex(.detail))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
                .multilineTextAlignment(.center)
                .padding(.top, Spacing.xs)
            GlassEffectContainer(spacing: Spacing.xs) {
                HStack(spacing: Spacing.xs) {
                    Button {
                        Haptics.light()
                        Router.shared.search(info?.name ?? name)
                    } label: {
                        Label("Search Soulseek", systemImage: "magnifyingglass")
                            .font(.plex(size: 14, weight: .semibold, relativeTo: .subheadline))
                    }
                    .buttonStyle(.glassProminent)
                    FollowButton(target: .artist(info?.name ?? name))
                }
            }
            .padding(.top, Spacing.l)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
    }

    /// "3 in your library, 14 released, 6,120,000 fans".
    private var facts: String {
        guard let info else { return failure != nil ? " " : "Looking them up" }
        var parts: [String] = []
        if !info.inLibrary.isEmpty { parts.append("\(info.inLibrary.count) in your library") }
        if !info.albums.isEmpty { parts.append("\(info.albums.count) released") }
        if let listeners = info.listeners { parts.append("\(SearchFormat.count(listeners)) fans") }
        return parts.joined(separator: ", ")
    }

    // MARK: Discography

    @ViewBuilder
    private func discography(_ info: ArtistInfo) -> some View {
        let albums = info.albums.filter { $0.kind.lowercased() == "album" }
        let singles = info.albums.filter { $0.kind.lowercased() != "album" }
        let owned = info.inLibrary.filter { held in
            !info.albums.contains { $0.inLibrary && SearchModel.key($0.title) == SearchModel.key(held.title) }
        }
        if !owned.isEmpty {
            section("Also in your library") {
                ForEach(owned, id: \.self) { held in
                    tile(title: held.title, year: held.year, cover: nil, inLibrary: true, artist: info.name)
                }
            }
        }
        if !albums.isEmpty {
            section("Albums") {
                ForEach(albums, id: \.self) { album in
                    tile(title: album.title, year: album.year, cover: album.cover, inLibrary: album.inLibrary, artist: info.name)
                }
            }
        }
        if !singles.isEmpty {
            section("Singles and EPs") {
                ForEach(singles, id: \.self) { album in
                    tile(title: album.title, year: album.year, cover: album.cover, inLibrary: album.inLibrary, artist: info.name,
                         kind: SearchFormat.kind(album.kind))
                }
            }
        }
    }

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            Text(title)
                .plexStyle(.section)
                .foregroundStyle(.ink)
                .accessibilityAddTraits(.isHeader)
            LazyVGrid(columns: columns, spacing: Spacing.xl) {
                content()
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.section)
    }

    private func tile(title: String, year: Int?, cover: String?, inLibrary: Bool, artist: String, kind: String? = nil) -> some View {
        let hit = AlbumHit(title: title, artist: artist, year: year, cover: cover)
        return NavigationLink(value: SearchRoute.album(hit)) {
            AlbumTile(cover: cover, title: title, artist: artist, zoomID: hit.zoomID, titleColor: inLibrary ? .qualityLossless : .ink) {
                HStack(spacing: 4) {
                    Text([year.map(String.init), kind].compactMap { $0 }.joined(separator: ", "))
                        .monospacedDigit()
                    if inLibrary {
                        Image(systemName: "checkmark.circle")
                        Text("In library")
                    }
                }
                .foregroundStyle(inLibrary ? Color.qualityLossless : Color.inkSecondary)
            }
        }
        .buttonStyle(.plain)
    }
}
