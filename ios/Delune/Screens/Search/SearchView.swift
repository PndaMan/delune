import SwiftUI

/// The Search tab: what you opened lately and the library, the type-ahead while typing, results while
/// (and after) Soulseek answers, and a pasted playlist as albums to get.
struct SearchView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var model = SearchModel()
    @State private var path: [SearchRoute] = []
    /// The field is active. Its close button ends that; it leaves the text, so the results stayed.
    @State private var searching = false
    @Namespace private var zoom

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $path) {
            content
                .nightSky()
                .deluneTopBar("Search")
                // In the search tab, iOS 26 puts this field in the tab bar.
                .searchable(text: $model.text, isPresented: $searching, prompt: "Artist, album or a link")
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onSubmit(of: .search) { submit(model.text) }
                .toolbar { toolbar }
                .navigationDestination(for: SearchRoute.self) { route in
                    destination(route)
                }
        }
        .environment(\.searchZoom, zoom)
        .environment(model)
        .onChange(of: model.openSong) { _, song in
            guard let song else { return }
            model.openSong = nil
            path.append(.song(song))
        }
        .onChange(of: router.pendingSearch, initial: true) { _, query in
            guard let query else { return }
            router.pendingSearch = nil
            path = []
            submit(query)
        }
        .onChange(of: router.pendingRadar, initial: true) { _, pending in
            guard pending else { return }
            router.pendingRadar = false
            path = [.radar]
        }
        // The field's close (x) button: back to Search as it opens, like clearing the text.
        .onChange(of: searching) { was, now in
            guard was, !now, path.isEmpty else { return }
            model.clear()
        }
        .onChange(of: router.pendingAlbum, initial: true) { _, album in
            guard let album else { return }
            router.pendingAlbum = nil
            path = [.album(album)]
        }
        .onChange(of: router.searchReset) {
            path = []
            model.clear()
        }
        .task { await openDemoScreen() }
    }

    private func submit(_ text: String) {
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        model.submit(text)
        Haptics.light()
    }

    @ViewBuilder
    private func destination(_ route: SearchRoute) -> some View {
        switch route {
        case .release(let candidate):
            ReleaseView(candidate: candidate, context: model.searchedFor ?? model.query)
                .navigationTransition(.zoom(sourceID: candidate.zoomID, in: zoom))
        case .album(let album):
            AlbumView(album: album)
                .navigationTransition(.zoom(sourceID: album.zoomID, in: zoom))
        case .artist(let name):
            ArtistView(name: name)
        case .radar:
            RadarView()
        case .stats:
            StatsView()
        case .song(let song):
            SongView(song: song)
        }
    }

    @ViewBuilder
    private var content: some View {
        if model.isTyping {
            SearchSuggestions { submit($0) }
        } else if model.status == .idle {
            SearchHome(open: { path.append($0) })
        } else if let link = model.resolved, link.isPlaylist {
            PlaylistImportView(link: link, url: model.query ?? model.text)
        } else {
            SearchResults { submit($0) }
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        if model.status != .idle, !model.isTyping, !model.candidates.isEmpty {
            ToolbarItem(placement: .topBarTrailing) {
                ResultFilterMenu()
            }
        }
    }

    // MARK: Screenshots

    /// `-demo-screen` cases that open something inside this tab.
    private func openDemoScreen() async {
        guard let screen = DemoMode.screen else { return }
        switch screen {
        case .searchTypeahead:
            try? await Task.sleep(for: .milliseconds(300))
            model.text = "radiohead"
        case .searchRunning:
            submit(DemoFixtures.demoSlowQuery)
        case .searchCleared:
            // Results, then the field's clear button: Search's home again.
            submit("radiohead ok computer")
            try? await Task.sleep(for: .seconds(2))
            model.text = ""
        case .playlistImport:
            submit(DemoFixtures.demoPlaylistLink)
        case .searchOwned:
            // Just the Soulseek copies, each marked as in the library.
            submit(DemoFixtures.demoOwnedQuery)
            try? await Task.sleep(for: .milliseconds(500))
            model.kind = .albums
        case .releaseSheet:
            submit("radiohead ok computer")
            for _ in 0..<40 where model.visible.isEmpty {
                try? await Task.sleep(for: .milliseconds(100))
            }
            if let first = model.visible.first { path = [.release(first)] }
        case .releaseRepeat:
            // A CD-quality copy of an album the library has in CD quality: the confirm shows.
            submit(DemoFixtures.demoOwnedQuery)
            let wanted = { (c: Candidate) in c.tier == .lossless && c.audioFiles == DemoCatalogue.kidA.tracks.count }
            for _ in 0..<40 where !model.visible.contains(where: wanted) {
                try? await Task.sleep(for: .milliseconds(100))
            }
            if let copy = model.visible.first(where: wanted) { path = [.release(copy)] }
        case .album:
            try? await Task.sleep(for: .milliseconds(300))
            let album = DemoCatalogue.okComputer
            path = [.album(AlbumHit(title: album.title, artist: album.artist, year: album.year, cover: album.cover,
                                    trackCount: album.tracks.count))]
        case .artist:
            try? await Task.sleep(for: .milliseconds(300))
            path = [.artist("Radiohead")]
        case .radar, .radarEmpty:
            try? await Task.sleep(for: .milliseconds(300))
            path = [.radar]
        case .stats, .statsForbidden:
            try? await Task.sleep(for: .milliseconds(300))
            path = [.stats]
        case .song:
            try? await Task.sleep(for: .milliseconds(300))
            let album = DemoCatalogue.okComputer
            path = [.song(SongRef(title: album.tracks[4], artist: album.artist, album: album.title, year: album.year, cover: album.cover,
                                  durationSecs: Double(album.lengths[4])))]
        case .hiddenPeople:
            submit("radiohead ok computer")
            for _ in 0..<40 where model.visible.count < 3 {
                try? await Task.sleep(for: .milliseconds(100))
            }
            for candidate in model.visible.prefix(2) { model.setHidden(candidate.username, true) }
        case .linkBandcamp:
            submit(DemoFixtures.demoBandcampLink)
        case .linkSoundcloud:
            submit(DemoFixtures.demoSoundcloudLink)
        case .artistFailed:
            try? await Task.sleep(for: .milliseconds(300))
            path = [.artist("Radiohead")]
        default:
            break
        }
    }
}

// MARK: - Type-ahead

/// While typing: the words themselves to search for, then the catalogue's artists and albums.
struct SearchSuggestions: View {
    let submit: (String) -> Void
    @Environment(SearchModel.self) private var model

    var body: some View {
        let typed = model.text.trimmingCharacters(in: .whitespacesAndNewlines)
        let isLink = SearchModel.looksLikeLink(typed)
        List {
            Button { submit(typed) } label: {
                HStack(spacing: Spacing.s) {
                    Image(systemName: isLink ? "link" : "magnifyingglass")
                        .font(.system(size: 17, weight: .medium))
                        .foregroundStyle(isLink ? Color.brand : Color.inkSecondary)
                        .frame(width: CoverSize.small)
                    Text(typed)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Spacer(minLength: Spacing.xs)
                    Image(systemName: "arrow.up.left")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(.inkTertiary)
                }
                .padding(.vertical, 12)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .flatListRow()

            ForEach(model.suggestedArtists, id: \.name) { artist in
                NavigationLink(value: SearchRoute.artist(artist.name)) {
                    FlatRow(artist.name) {
                        CoverArt(artist.picture, size: CoverSize.small, cornerRadius: CoverSize.small / 2)
                    }
                }
                .flatListRow()
            }

            ForEach(model.suggestedAlbums) { album in
                NavigationLink(value: SearchRoute.album(album)) {
                    FlatRow(album.title, detail: [album.artist, album.year.map(String.init)].compactMap { $0 }.joined(separator: ", ")) {
                        CoverArt.album(album.cover, artist: album.artist, album: album.title, size: CoverSize.small)
                            .searchZoomSource(album.zoomID)
                    }
                }
                .flatListRow()
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .scrollDismissesKeyboard(.immediately)
        .animation(.smooth, value: model.suggestions)
    }
}
