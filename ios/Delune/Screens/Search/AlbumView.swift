import SwiftUI

/// An album from Deezer's catalogue: what exists, not a file anyone shares yet. "Get best copy"
/// has delune find, download and check the best complete copy; "Find on Soulseek" searches to
/// pick one by hand (spec C1).
struct AlbumView: View {
    let album: AlbumHit

    @Environment(AppModel.self) private var app
    @State private var info: AlbumInfo?
    @State private var loading = true
    @State private var wished = false

    private var title: String { info?.title ?? album.title }
    private var artist: String { info?.artist ?? album.artist }
    private var query: String { "\(artist) \(title)".trimmingCharacters(in: .whitespaces) }
    private var owned: Bool { info?.inLibrary?.inLibrary == true }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                if !artist.isEmpty, app.canHunt {
                    GlassEffectContainer(spacing: Spacing.xs) {
                        HStack(spacing: Spacing.xs) {
                            FollowButton(target: .artist(artist))
                            if !(info?.tracks.isEmpty ?? true) {
                                FollowButton(target: .album(artist: artist, title: title))
                            }
                        }
                    }
                    .padding(.horizontal, Spacing.page)
                    .padding(.top, Spacing.l)
                }
                if !artist.isEmpty, !owned {
                    BandcampOfferButton(artist: artist, album: title)
                        .padding(.horizontal, Spacing.page)
                        .padding(.top, Spacing.s)
                }
                tracks
            }
            .padding(.bottom, Spacing.xl)
        }
        .scrollIndicators(.hidden)
        .background { AlbumGlow(cover: info?.cover ?? album.cover) }
        .nightSky()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            if app.canHunt, !artist.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button {
                            wish()
                        } label: {
                            Label(wished ? "On your wishlist" : "Add to wishlist", systemImage: wished ? "checkmark" : "bookmark")
                        }
                        .disabled(wished)
                    } label: {
                        Image(systemName: "ellipsis")
                    }
                    .accessibilityLabel("More")
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { actions.bottomScrim() }
        .task {
            let (artist, title) = (album.artist, album.title)
            let found = try? await app.api { try await $0.album(artist: artist.isEmpty ? nil : artist, title: title) }
            withAnimation(.smooth) {
                info = found
                loading = false
            }
        }
    }

    // MARK: Hero

    private var hero: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.album(info?.cover ?? album.cover, artist: album.artist, album: album.title, cornerRadius: Radius.xxl,
                           state: app.coverState(artist: album.artist, album: album.title, inLibrary: owned))
                .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
                .padding(.horizontal, Spacing.xl)
                .padding(.top, Spacing.s)
            Text(title)
                .font(.plex(size: 30, weight: .bold, relativeTo: .largeTitle))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.75)
                .padding(.top, Spacing.xl)
            if !artist.isEmpty {
                NavigationLink(value: SearchRoute.artist(artist)) {
                    Text(artist)
                        .font(.plex(size: 18, weight: .regular, relativeTo: .title3))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.top, 2)
            }
            if let facts {
                Text(facts)
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .padding(.top, Spacing.xs)
            }
            if owned {
                Label(info?.inLibrary?.qualityLabel.map { "In your library as \($0)" } ?? "In your library",
                      systemImage: "checkmark.circle")
                    .font(.plex(.detail))
                    .foregroundStyle(.qualityLossless)
                    .padding(.top, Spacing.xs)
            }
        }
        .padding(.horizontal, Spacing.page)
    }

    /// "1997, 12 tracks, 53 min".
    private var facts: String? {
        var parts: [String] = []
        if let year = info?.year ?? album.year { parts.append(String(year)) }
        if let count = info?.tracks.count ?? album.trackCount, count > 0 { parts.append(Format.plural(count, "track")) }
        let seconds = info?.tracks.compactMap(\.durationSecs).reduce(0, +) ?? 0
        if seconds > 0 { parts.append(SearchFormat.length(seconds)) }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    // MARK: Tracks

    @ViewBuilder
    private var tracks: some View {
        VStack(spacing: 0) {
            if loading {
                ForEach(0..<6, id: \.self) { i in
                    RoundedRectangle(cornerRadius: Radius.sm)
                        .fill(Color.washMuted.opacity(0.6))
                        .frame(height: 16)
                        .frame(maxWidth: CGFloat(200 + (i * 37) % 120), alignment: .leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 12)
                }
            } else if let tracks = info?.tracks, !tracks.isEmpty {
                ForEach(tracks, id: \.self) { track in
                    NavigationLink(value: SearchRoute.song(song(track))) {
                        TrackLine(number: track.position, title: track.title, duration: track.durationSecs) {
                            if let other = track.artist, other != artist {
                                Text(other)
                                    .font(.plex(.footnote))
                                    .foregroundStyle(.inkSecondary)
                                    .lineLimit(1)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        Button {
                            Router.shared.search("\(track.artist ?? artist) \(track.title)")
                        } label: {
                            Label("Find this song", systemImage: "magnifyingglass")
                        }
                    }
                }
            } else {
                Text("No tracklist")
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
                    .padding(.vertical, Spacing.m)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.xl)
    }

    private func song(_ track: AlbumTrack) -> SongRef {
        SongRef(title: track.title, artist: track.artist ?? (artist.isEmpty ? nil : artist), album: title,
                year: info?.year ?? album.year, cover: info?.cover ?? album.cover, durationSecs: track.durationSecs)
    }

    // MARK: Actions

    private var actions: some View {
        VStack(spacing: Spacing.xs) {
            if app.canHunt, !owned, !artist.isEmpty {
                BestCopyButton(artist: artist, album: title, year: info?.year ?? album.year, cover: info?.cover ?? album.cover)
                findButton(prominent: false)
            } else {
                findButton(prominent: true)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
    }

    @ViewBuilder
    private func findButton(prominent: Bool) -> some View {
        if prominent {
            StickyActionButton(title: "Find on Soulseek", systemImage: "magnifyingglass") { find() }
        } else {
            Button(action: find) {
                Label("Find on Soulseek", systemImage: "magnifyingglass")
                    .font(.plex(size: 15, weight: .medium, relativeTo: .subheadline))
                    .foregroundStyle(.ink)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.glass)
        }
    }

    private func find() {
        Haptics.light()
        Router.shared.search(query)
    }

    private func wish() {
        let (query, cover) = (query, info?.cover ?? album.cover)
        Task {
            do {
                try await app.wishlist.add(query: query, cover: cover)
                wished = true
                Haptics.success()
            } catch {
                Haptics.error()
            }
        }
    }
}

/// The cover's colours washed across the top of the page.
struct AlbumGlow: View {
    let cover: String?
    /// With an album, a missing cover falls back to the server's lookup.
    var artist: String?
    var album: String?

    var body: some View {
        GeometryReader { proxy in
            art
                .frame(width: proxy.size.width * 1.4)
                .blur(radius: 80)
                .opacity(0.35)
                .offset(x: -proxy.size.width * 0.2, y: -proxy.size.width * 0.35)
                .mask(LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .init(x: 0.5, y: 0.55)))
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private var art: CoverArt {
        guard let album else { return CoverArt(cover, cornerRadius: 0) }
        return CoverArt.album(cover, artist: artist, album: album, cornerRadius: 0)
    }
}
