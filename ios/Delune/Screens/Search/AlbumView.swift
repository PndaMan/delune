import SwiftUI

/// An album from Deezer's catalogue: what exists, not a file anyone shares yet. "Get best copy"
/// has delune find, download and check the best complete copy; "Find on Soulseek" searches to
/// pick one by hand (spec C1). An album the library has shows its whole tracklist, the songs it lacks
/// in their places, and one button that gets them. The one album page wherever it's opened from (Apple Music): from an
/// Explore pick it also says what it's like and offers Not for me under ⋯.
struct AlbumView: View {
    let album: AlbumHit
    /// The Explore pick it was opened from, if any.
    var pick: Pick? = nil

    @Environment(AppModel.self) private var app
    @State private var info: AlbumInfo?
    /// The library's album: its songs, and the ones it lacks. Nothing on an older server.
    @State private var songs = AlbumSongsModel()
    /// Counts up when something may have changed, to look again and follow it.
    @State private var watching = 0
    @State private var loading = true
    /// Why the album couldn't be looked up: offline, the server broke, or an older server.
    @State private var loadError: APIError?
    @State private var wished = false
    /// Find on Soulseek: the results push over this page.
    @State private var finding: String?
    /// The missing song it's for, if it is.
    @State private var findingGap: SongGap?
    @Environment(\.openURL) private var openURL

    private var title: String { held?.library.album ?? info?.title ?? album.title }
    private var artist: String { held?.library.artist ?? info?.artist ?? album.artist }
    /// What the library holds, once the server said.
    private var held: AlbumSongs? { songs.owned }
    private var year: Int? { info?.year ?? held?.library.year ?? album.year }
    private var query: String { "\(artist) \(title)".trimmingCharacters(in: .whitespaces) }
    /// The library has it: the server said so, or a hunt for it finished since the page loaded.
    private var owned: Bool { held != nil || info?.inLibrary?.inLibrary == true || app.hunts.finished(artist: artist, album: title) }

    /// A pick that can be said no to: new releases aren't suggestions.
    private var dismissible: Pick? {
        guard let pick, !pick.id.hasPrefix("release:"), !owned else { return nil }
        return pick
    }
    private var notForMe: Bool { pick.map { ExploreModel.shared.dismissed.contains($0.id) } ?? false }

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                hero
                // Apple Music's order: the one action under the facts, above the tracks.
                actions
                if !artist.isEmpty, !owned {
                    BandcampOfferButton(artist: artist, album: title)
                        .padding(.horizontal, Spacing.page)
                        .padding(.top, Spacing.s)
                }
                tracks
                if owned {
                    // Your stars and the diary, for an album you can play.
                    LibraryDiaryRow(artist: artist, album: title)
                        .padding(.horizontal, Spacing.page)
                        .padding(.top, Spacing.xl)
                }
            }
            .frame(maxWidth: .infinity)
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
                        FetchWithMenuItem(artist: artist, album: title, year: year,
                                          cover: info?.cover ?? album.cover)
                    }
                    if app.canSearch, huntsHere || asksHere || playLink != nil || songs.offer != .none {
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
        .findDestination($finding, gap: findingGap)
        .task { await FollowsModel.shared.refreshIfStale() }
        .task { await load() }
        .task(id: watching) { await follow() }
        // Songs land, go to Review or miss whoever started them.
        .onTopic(["downloads", "hunts"]) {
            if owned, songs.nextLook == nil { watching += 1 }
        }
    }

    /// The library's songs now, then again while the tracklist is looked up or songs are on their way.
    private func follow() async {
        let (artist, title) = (album.artist.isEmpty ? nil : album.artist, album.title)
        while !Task.isCancelled {
            await songs.load { try await app.api { try await $0.albumSongs(artist: artist, album: title) } }
            guard let pause = songs.nextLook else { return }
            try? await Task.sleep(for: pause)
        }
    }

    private func getMissing() {
        Task {
            do {
                try await songs.get { target in try await app.api { try await $0.getMissingSongs(target) } }
                Haptics.success()
                watching += 1
            } catch {
                Haptics.error()
                let message = APIError.message(error)
                Toasts.shared.error(PlainReason.line(message) ?? message)
            }
        }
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
        VStack(spacing: 0) {
            CoverArt.album(info?.cover ?? album.cover, artist: album.artist, album: album.title, cornerRadius: Radius.xxl,
                           state: owned ? nil : app.coverState(artist: album.artist, album: album.title, inLibrary: false))
                .frame(width: 248)
                .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
            Text(title)
                .font(.plex(.title, weight: .bold))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.75)
                .multilineTextAlignment(.center)
                .padding(.top, Spacing.l)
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
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .multilineTextAlignment(.center)
                    .padding(.top, Spacing.xs)
            }
            if !owned, let pick, !pick.because.isEmpty {
                // Why Explore picked it: "Similar to: OK Computer, Kid A", with their covers.
                SimilarTo(titles: pick.because, seeds: ExploreModel.shared.seeds(for: pick))
                    .padding(.top, Spacing.s)
            }
        }
        .padding(.horizontal, Spacing.page)
    }

    /// "1997, 53 min", and the library's copy in its colour: "1997, 53 min, FLAC 16/44.1". While songs are
    /// missing, how many are there takes the length's place: "2007, FLAC 16/44.1, 7 of 10 songs".
    private var factsLine: Text {
        guard owned else { return Text(facts ?? "") }
        let quality = (held?.library.qualityLabel ?? info?.inLibrary?.qualityLabel).map {
            Text($0).foregroundStyle(held?.library.quality.map { QualityTier($0).color } ?? .qualityLossless)
        }
        var parts: [Text] = []
        if let held, !held.isWhole {
            if let year { parts.append(Text(String(year))) }
            if let quality { parts.append(quality) }
            parts.append(Text("\(held.have) of \(held.songs.count) songs").foregroundStyle(Color.warning))
        } else {
            if let facts { parts.append(Text(facts)) }
            parts.append(quality ?? Text("In library").foregroundStyle(Color.qualityLossless))
        }
        return parts.dropFirst().reduce(parts[0]) { Text("\($0), \($1)") }
    }

    /// "1997, 53 min"; the tracklist counts the tracks.
    private var facts: String? {
        var parts: [String] = []
        if let year { parts.append(String(year)) }
        let seconds = held?.seconds ?? info?.tracks.compactMap(\.durationSecs).reduce(0, +) ?? 0
        if seconds > 0 { parts.append(SearchFormat.length(seconds)) }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    // MARK: Tracks

    @ViewBuilder
    private var tracks: some View {
        VStack(spacing: 0) {
            if let held, !held.songs.isEmpty {
                // By place in the list: a song stays the same row while it comes.
                ForEach(Array(held.songs.enumerated()), id: \.offset) { _, song in
                    row(AlbumTrack(position: song.position, title: song.title, artist: song.artist,
                                   durationSecs: song.durationSecs, deezerId: song.deezerId), state: song.state, percent: song.percent)
                }
            } else if loading || (owned && !songs.answered) {
                SkeletonRows(count: 8, art: .number, inset: false)
            } else if let loadError, info == nil {
                // Not an empty album: say what went wrong, with Try again when that could help.
                ErrorState(loadError, retry: retryLoad)
            } else if let tracks = info?.tracks, !tracks.isEmpty {
                ForEach(tracks, id: \.self) { track in row(track) }
            } else {
                EmptyLine("No tracklist")
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.m)
    }

    /// A song, which opens its page; its other actions are a long press away. One the album lacks goes into
    /// it however it's got, and one on its way isn't offered again.
    private func row(_ track: AlbumTrack, state: SongState = .have, percent: Int? = nil) -> some View {
        let lacking = state != .have && state != .unknown
        let gap = TargetAlbum(held?.library).flatMap { lacking ? SongGap(album: $0, title: track.title) : nil }
        return NavigationLink(value: SearchRoute.song(song(track, gap: gap))) {
            AlbumSongRow(track: track, albumArtist: artist, state: state, percent: percent)
        }
        .buttonStyle(.row)
        .contextMenu {
            if app.canSearch, state.canBeFetched {
                Button {
                    findingGap = gap
                    finding = "\(track.artist ?? artist) \(track.title)"
                } label: {
                    Label("Find this song", systemImage: "magnifyingglass")
                }
            }
            // The song's own link, not the album's: a song searched as an album isn't found.
            if let name = app.getting.fetchWith, let deezerId = track.deezerId, state.canBeFetched {
                Button {
                    let (title, by) = (track.title, track.artist ?? (artist.isEmpty ? nil : artist))
                    Task {
                        if await SongFetch.start(app, deezerId: deezerId, title: title, artist: by, joins: gap?.album) != nil {
                            watching += 1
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

    private func song(_ track: AlbumTrack, gap: SongGap?) -> SongRef {
        SongRef(title: track.title, artist: track.artist ?? (artist.isEmpty ? nil : artist), album: title,
                year: year, cover: info?.cover ?? album.cover, durationSecs: track.durationSecs,
                deezerId: track.deezerId, gap: gap)
    }

    // MARK: Actions

    /// Get best copy when delune can hunt for it, else Find on Soulseek (then it's under ⋯).
    private var huntsHere: Bool { app.canHunt && !owned && !artist.isEmpty }
    /// People who can ask but not download get Ask for it in its place, as in Explore.
    private var asksHere: Bool { !app.canHunt && app.canRequest && !owned && !artist.isEmpty }
    /// The library's copy in Navidrome, to play: Apple Music's Play, where Get best copy was.
    private var playLink: URL? {
        owned ? (held?.library.navidromeLink ?? info?.inLibrary?.navidromeLink).flatMap(URL.init(string:)) : nil
    }

    /// In the library already: Play, and Get for the songs it lacks; or Find on Soulseek in plain glass
    /// with neither.
    private var actions: some View {
        Group {
            if huntsHere || asksHere {
                BestCopyButton(artist: artist, album: title, year: year, cover: info?.cover ?? album.cover)
            } else if playLink != nil || songs.offer != .none {
                AlbumActions(play: playLink.map { link in { openURL(link) } }, offer: songs.offer, get: getMissing)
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
        .padding(.top, Spacing.l)
    }

    private func find() {
        findingGap = nil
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
        watching += 1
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

/// Play, and Get beside it while songs are missing: Get leads, then turns into the count, then goes. Play
/// leads until something is known to be missing, so a whole album's never changes.
struct AlbumActions: View {
    /// Nil when Navidrome's address isn't known.
    var play: (() -> Void)?
    let offer: AlbumSongs.Offer
    let get: () -> Void

    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let layout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: Spacing.xs)) : AnyLayout(HStackLayout(spacing: Spacing.xs))
        GlassEffectContainer(spacing: Spacing.xs) {
            layout {
                if let play {
                    if offer == .none {
                        Button(action: play) { label("Play", "play.fill").foregroundStyle(Color.onBrand) }
                            .buttonStyle(.glassProminent)
                    } else {
                        Button(action: play) { label("Play", "play.fill").foregroundStyle(Color.ink) }
                            .buttonStyle(.glass)
                    }
                }
                switch offer {
                case .none:
                    EmptyView()
                case .get(let count):
                    Button(action: get) { label("Get \(count) missing", "arrow.down.to.line").foregroundStyle(Color.onBrand) }
                        .buttonStyle(.glassProminent)
                case .getting(let songs, let progress):
                    Button { Router.shared.go(.tab(.downloads)) } label: {
                        HStack(spacing: Spacing.xs) {
                            FillRing(progress: progress)
                            Text("\(songs.done) of \(songs.of)").monospacedDigit().lineLimit(1)
                        }
                        .font(.plex(.rowTitle, weight: .semibold))
                        .foregroundStyle(Color.ink)
                        .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glass)
                    .accessibilityLabel("Getting songs, \(songs.done) of \(songs.of)")
                }
            }
            .controlSize(.large)
        }
        .animation(.smooth, value: offer)
    }

    private func label(_ title: String, _ systemImage: String) -> some View {
        HStack(spacing: Spacing.xs) {
            Image(systemName: systemImage)
            Text(title).lineLimit(1).minimumScaleFactor(0.8)
        }
        .font(.plex(.rowTitle, weight: .semibold))
        .frame(maxWidth: .infinity)
    }
}

/// One song of an album: number, title, where it is when that's worth saying, length. One that isn't here
/// is dimmed.
struct AlbumSongRow: View {
    let track: AlbumTrack
    let albumArtist: String
    var state = SongState.have
    var percent: Int?

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("\(track.position)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(minWidth: 24, alignment: .trailing)
            Text(track.title)
                .font(.plex(.body))
                .foregroundStyle(state.isHere ? Color.ink : Color.inkTertiary)
                .lineLimit(1)
            if let other = track.artist, other != albumArtist {
                Text(other)
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            mark
            Text(Format.trackTime(track.durationSecs))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(state.isHere ? Color.inkSecondary : Color.inkTertiary)
                .lineLimit(1)
                .frame(minWidth: 36, alignment: .trailing)
        }
        .padding(.vertical, Spacing.s)
        .contentShape(Rectangle())
        .animation(.smooth, value: state)
    }

    @ViewBuilder private var mark: some View {
        switch state {
        case .have, .unknown:
            EmptyView()
        case .missing:
            Image(systemName: "arrow.down.to.line")
                .font(.glyph(.detail, weight: .semibold))
                .foregroundStyle(.warning)
                .accessibilityLabel("Missing")
        case .waiting:
            Image(systemName: "clock").font(.glyph(.detail)).foregroundStyle(.inkTertiary)
                .accessibilityLabel("Waiting")
        case .getting:
            if let percent {
                FillRing(progress: Double(percent) / 100)
            } else {
                InlineSpinner(.small, tint: .brand).frame(width: 18, height: 18)
            }
        case .here, .added:
            Image(systemName: "checkmark.circle.fill").font(.glyph(.detail)).foregroundStyle(.statusGood)
                .accessibilityLabel("Added")
        case .inReview:
            words("In Review", .statusGood)
        case .notFound:
            words("Not found", .warning)
        }
    }

    private func words(_ text: String, _ color: Color) -> some View {
        Text(text).font(.plex(.footnote)).foregroundStyle(color).lineLimit(1).fixedSize()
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
