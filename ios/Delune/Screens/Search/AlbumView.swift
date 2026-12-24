import SwiftUI

/// An album from Deezer's catalogue: what exists, not a file anyone shares yet. "Get best copy"
/// has delune find, download and check the best complete copy; "Find on Soulseek" searches to
/// pick one by hand (spec C1). The one album page wherever it's opened from (Apple Music): from an
/// Explore pick it also says what it's like and offers Not for me under ⋯.
struct AlbumView: View {
    let album: AlbumHit
    /// The Explore pick it was opened from, if any.
    var pick: Pick? = nil

    @Environment(AppModel.self) private var app
    @State private var info: AlbumInfo?
    @State private var loading = true
    /// Why the album couldn't be looked up: offline, the server broke, or an older server.
    @State private var loadError: APIError?
    @State private var wished = false
    /// Find on Soulseek: the results push over this page.
    @State private var finding: String?
    @Environment(\.openURL) private var openURL

    private var title: String { info?.title ?? album.title }
    private var artist: String { info?.artist ?? album.artist }
    private var query: String { "\(artist) \(title)".trimmingCharacters(in: .whitespaces) }
    /// The library has it: the server said so, or a hunt for it finished since the page loaded.
    private var owned: Bool { info?.inLibrary?.inLibrary == true || app.hunts.finished(artist: artist, album: title) }

    /// A pick that can be said no to: new releases aren't suggestions.
    private var dismissible: Pick? {
        guard let pick, !pick.id.hasPrefix("release:"), !owned else { return nil }
        return pick
    }
    private var notForMe: Bool { pick.map { ExploreModel.shared.dismissed.contains($0.id) } ?? false }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                // Apple Music's order: the one action under the facts, above the tracks.
                actions
                if !artist.isEmpty, !owned {
                    BandcampOfferButton(artist: artist, album: title)
                        .padding(.horizontal, Spacing.page)
                        .padding(.top, Spacing.s)
                }
                tracks
            }
            .padding(.bottom, Spacing.end)
            .opacity(notForMe ? 0.25 : 1)
            .scaleEffect(notForMe ? 0.98 : 1, anchor: .top)
            .animation(.smooth(duration: 0.35), value: notForMe)
        }
        .scrollIndicators(.hidden)
        .background { AlbumGlow(cover: info?.cover ?? album.cover) }
        .nightSky()
        .detailPage(title)
        .notForMe(pick)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                MoreMenu {
                    if app.canHunt, !artist.isEmpty {
                        Button {
                            wish()
                        } label: {
                            Label(wished ? "On your wishlist" : "Add to wishlist", systemImage: wished ? "bookmark.fill" : "bookmark")
                        }
                        .disabled(wished)
                        FollowMenuItems(artist: artist, album: (info?.tracks.isEmpty ?? true) ? nil : title)
                    }
                    if huntsHere, !fetchLeads {
                        FetchWithMenuItem(artist: artist, album: title, year: info?.year ?? album.year,
                                          cover: info?.cover ?? album.cover)
                    }
                    if app.canSearch, huntsHere || asksHere || playLink != nil {
                        Divider()
                        Button(action: find) {
                            Label("Find on Soulseek", systemImage: "magnifyingglass")
                        }
                    }
                    if let dismissible, !notForMe {
                        Divider()
                        Button {
                            Task { await ExploreModel.shared.dismiss(dismissible) }
                        } label: {
                            Label("Not for me", systemImage: "hand.thumbsdown")
                        }
                    }
                }
            }
        }
        .findDestination($finding)
        .task { await FollowsModel.shared.refreshIfStale() }
        .task { await load() }
    }

    private func load() async {
        let (artist, title) = (album.artist, album.title)
        do {
            let found = try await app.api { try await $0.album(artist: artist.isEmpty ? nil : artist, title: title) }
            withAnimation(.smooth) {
                info = found
                loadError = nil
                loading = false
            }
            RecentlyOpened.shared.record(.album(found.title, artist: found.artist ?? artist, cover: found.cover ?? album.cover))
        } catch {
            let failure = APIError.from(error)
            if failure.isCancelled { return }
            withAnimation(.smooth) {
                loadError = failure
                loading = false
            }
            RecentlyOpened.shared.record(.album(title, artist: artist, cover: album.cover))
        }
    }

    /// Fetch with leads in the action area (Soulseek has nothing); otherwise it waits under ⋯.
    private var fetchLeads: Bool {
        GetAbilities.fetchLeads(app.hunts.hunt(artist: artist, album: title), soulseekEmpty: false)
    }

    // MARK: Hero

    private var hero: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.album(info?.cover ?? album.cover, artist: album.artist, album: album.title, cornerRadius: Radius.xxl,
                           state: app.coverState(artist: album.artist, album: album.title, inLibrary: owned))
                .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
                .padding(.top, Spacing.s)
            Text(title)
                .font(.plex(.title, weight: .bold))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.75)
                .padding(.top, Spacing.xl)
            if !artist.isEmpty {
                NavigationLink(value: SearchRoute.artist(artist)) {
                    Text(artist)
                        .font(.plex(.headline, weight: .regular))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.top, Spacing.hair)
            }
            if facts != nil || owned {
                factsLine
                    .font(.plex(.body))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .padding(.top, Spacing.xs)
            }
            if owned {
                // Your stars and the diary, for an album you can play.
                LibraryDiaryRow(artist: artist, album: title)
                    .padding(.top, Spacing.s)
            } else if let pick, !pick.because.isEmpty {
                // Why Explore picked it: "Similar to: OK Computer, Kid A", with their covers.
                SimilarTo(titles: pick.because, seeds: ExploreModel.shared.seeds(for: pick))
                    .padding(.top, Spacing.s)
            }
        }
        .padding(.horizontal, Spacing.page)
    }

    /// "1997, 53 min", then the library's copy in green: "1997, 53 min, FLAC 16/44.1 ✓".
    private var factsLine: Text {
        var line = Text(facts ?? "")
        if owned {
            let have = info?.inLibrary?.qualityLabel ?? "In library"
            line = Text("\(line)\(facts == nil ? "" : ", ")\(Text("\(have) \(Image(systemName: "checkmark.circle"))").foregroundStyle(Color.qualityLossless))")
        }
        return line
    }

    /// "1997, 53 min"; the tracklist counts the tracks.
    private var facts: String? {
        var parts: [String] = []
        if let year = info?.year ?? album.year { parts.append(String(year)) }
        let seconds = info?.tracks.compactMap(\.durationSecs).reduce(0, +) ?? 0
        if seconds > 0 { parts.append(SearchFormat.length(seconds)) }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    // MARK: Tracks

    @ViewBuilder
    private var tracks: some View {
        VStack(spacing: 0) {
            if loading {
                SkeletonRows(count: 8, art: .number, inset: false)
            } else if let loadError, info == nil {
                // Not an empty album: say what went wrong, with Try again when that could help.
                ErrorState(loadError, retry: retryLoad)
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
                    .buttonStyle(.row)
                    .contextMenu {
                        if app.canSearch {
                            Button {
                                finding = "\(track.artist ?? artist) \(track.title)"
                            } label: {
                                Label("Find this song", systemImage: "magnifyingglass")
                            }
                        }
                        // The song's own link, not the album's: a song searched as an album isn't found.
                        if let name = app.getting.fetchWith, let deezerId = track.deezerId {
                            Button {
                                let (title, by) = (track.title, track.artist ?? (artist.isEmpty ? nil : artist))
                                Task {
                                    if await SongFetch.start(app, deezerId: deezerId, title: title, artist: by) != nil {
                                        Toasts.shared.show("Fetching with \(name)",
                                                           action: ("See", { Router.shared.go(.tab(.downloads)) }))
                                    }
                                }
                            } label: {
                                Label("Fetch with \(name)", systemImage: "square.and.arrow.down")
                            }
                        }
                    }
                }
            } else {
                EmptyLine("No tracklist")
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.xl)
    }

    private func song(_ track: AlbumTrack) -> SongRef {
        SongRef(title: track.title, artist: track.artist ?? (artist.isEmpty ? nil : artist), album: title,
                year: info?.year ?? album.year, cover: info?.cover ?? album.cover, durationSecs: track.durationSecs,
                deezerId: track.deezerId)
    }

    // MARK: Actions

    /// Get best copy when delune can hunt for it, else Find on Soulseek (then it's under ⋯).
    private var huntsHere: Bool { app.canHunt && !owned && !artist.isEmpty }
    /// People who can ask but not download get Ask for it in its place, as in Explore.
    private var asksHere: Bool { !app.canHunt && app.canRequest && !owned && !artist.isEmpty }
    /// The library's copy in Navidrome, to play: Apple Music's Play, where Get best copy was.
    private var playLink: URL? { owned ? info?.inLibrary?.navidromeLink.flatMap(URL.init(string:)) : nil }

    /// In the library already: Play in Navidrome, or Find on Soulseek in plain glass without a link.
    private var actions: some View {
        Group {
            if huntsHere || asksHere {
                BestCopyButton(artist: artist, album: title, year: info?.year ?? album.year, cover: info?.cover ?? album.cover)
            } else if let playLink {
                Button {
                    openURL(playLink)
                } label: {
                    Label("Play in Navidrome", systemImage: "play.fill")
                        .font(.plex(.rowTitle, weight: .semibold))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
            } else if owned, app.canSearch {
                Button(action: find) {
                    Label("Find on Soulseek", systemImage: "magnifyingglass")
                        .font(.plex(.bodyMedium))
                        .foregroundStyle(.ink)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Spacing.xs)
                }
                .buttonStyle(.glass)
                .controlSize(.large)
            } else if app.canSearch, !owned {
                StickyActionButton(title: "Find on Soulseek", systemImage: "magnifyingglass") { find() }
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.group)
    }

    private func find() {
        finding = query
    }

    /// Try again, only when asking again could help.
    private var retryLoad: (() -> Void)? {
        guard let loadError, loadError.isTransient else { return nil }
        return { reload() }
    }

    private func reload() {
        loading = true
        loadError = nil
        Task { await load() }
    }

    /// A toast says it's on the wishlist, with See; a refusal says why (Apple Music's "Added to Library").
    private func wish() {
        let (query, cover) = (query, info?.cover ?? album.cover)
        Task {
            do {
                try await app.wishlist.add(query: query, cover: cover)
                wished = true
                Haptics.success()
                Toasts.shared.show("On your wishlist", action: ("See", { Router.shared.go(.wishlist) }))
            } catch {
                Toasts.shared.error(APIError.message(error))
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
