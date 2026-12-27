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
                .reportScreen("search")
                .nightSky()
                .deluneTopBar("Search")
                // In the search tab, iOS 26 puts this field in the tab bar.
                .searchable(text: $model.text, isPresented: $searching, prompt: "Artist, album or a link")
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onSubmit(of: .search) { submit(model.text) }
                .toolbar { toolbar }
                .searchDestinations()
        }
        .environment(\.searchZoom, zoom)
        .environment(model)
        .onChange(of: model.openSong) { _, song in
            guard let song else { return }
            model.openSong = nil
            path.append(.song(song))
        }
        .onChange(of: model.openCopy) { _, copy in
            guard let copy else { return }
            model.openCopy = nil
            path.append(.release(copy, context: model.searchedFor ?? model.query))
        }
        .onChange(of: router.pendingSearch, initial: true) { _, query in
            guard let query else { return }
            router.pendingSearch = nil
            path = []
            submit(query)
        }
        .onChange(of: router.pendingPath, initial: true) { _, pending in
            guard let pending else { return }
            router.pendingPath = nil
            path = pending
        }
        .onChange(of: router.pendingPush, initial: true) { _, pending in
            guard let pending else { return }
            router.pendingPush = nil
            path.append(pending)
        }
        // The field's close (x) button: back to Search as it opens, like clearing the text.
        .onChange(of: searching) { was, now in
            guard was, !now, path.isEmpty else { return }
            model.clear()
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
            try? await DemoMode.pause(.milliseconds(300))
            model.text = "radiohead"
        case .searchRunning:
            submit(DemoFixtures.demoSlowQuery)
        case .searchCleared:
            // Results, then the field's clear button: Search's home again.
            submit("radiohead ok computer")
            await DemoMode.wait { !model.visible.isEmpty }
            try? await DemoMode.pause(.seconds(1))
            model.text = ""
        case .playlistImport:
            submit(DemoFixtures.demoPlaylistLink)
        case .searchOwned:
            // Just the Soulseek copies, each marked as in the library.
            submit(DemoFixtures.demoOwnedQuery)
            try? await DemoMode.pause(.milliseconds(500))
            model.kind = .albums
        case .searchOwnedAll:
            // Everything for an album the library has: its cover, the strip and the copies marked.
            submit(DemoFixtures.demoOwnedQuery)
        case .releaseSheet:
            submit("radiohead ok computer")
            await DemoMode.wait { !model.visible.isEmpty }
            if let first = model.visible.first { path = [.release(first)] }
        case .releaseRepeat:
            // A CD-quality copy of an album the library has in CD quality: the confirm shows.
            submit(DemoFixtures.demoOwnedQuery)
            let wanted = { (c: Candidate) in c.tier == .lossless && c.audioFiles == DemoCatalogue.kidA.tracks.count }
            await DemoMode.wait { model.visible.contains(where: wanted) }
            if let copy = model.visible.first(where: wanted) { path = [.release(copy)] }
        case .album, .albumOwned, .albumAsk:
            try? await DemoMode.pause(.milliseconds(300))
            // Kid A is in the library (Play in Navidrome); a listener asks for OK Computer.
            let album = DemoMode.screen == .albumOwned ? DemoCatalogue.kidA : DemoCatalogue.okComputer
            path = [.album(AlbumHit(title: album.title, artist: album.artist, year: album.year, cover: album.cover,
                                    trackCount: album.tracks.count))]
        case .albumGaps, .albumGetting, .albumAdded, .albumStuck, .albumLooking, .albumGapsListener, .albumOlder, .albumFailed,
             .albumLong, .albumGapsLargest:
            try? await DemoMode.pause(.milliseconds(300))
            let album = DemoFixtures.gapsAlbum
            path = [.album(AlbumHit(title: album.title, artist: album.artist, year: album.year, cover: album.cover,
                                    trackCount: album.tracks.count))]
        case .albumHuntSheet:
            // Its hunt waits with nothing to pick: the status opens the sheet over the album.
            try? await DemoMode.pause(.milliseconds(300))
            let album = DemoCatalogue.musicHasTheRight
            path = [.album(AlbumHit(title: album.title, artist: album.artist, year: album.year, cover: album.cover,
                                    trackCount: album.tracks.count))]
            await DemoMode.wait { app.hunts.hunt(id: "hunt-boc") != nil }
            try? await DemoMode.pause(.seconds(1))
            HuntSheets.shared.open = app.hunts.hunt(id: "hunt-boc")
        case .statusOption:
            // A design option for the status sheets: the state's album page, its sheet over it.
            guard let shown = DemoMode.statusOption else { return }
            let hunt = StatusOptions.hunt(shown.state)
            try? await DemoMode.pause(.milliseconds(300))
            path = [.album(hunt.albumHit)]
            await app.downloads.refresh()
            try? await DemoMode.pause(.seconds(1))
            if shown.option == .now {
                HuntSheets.shared.present(hunt, behind: HuntBehind())
            } else {
                StatusOptionSheets.shared.open = hunt
            }
        case .albumDownloading:
            // Its hunt is downloading: the album page shows how far, with no sheet to open.
            try? await DemoMode.pause(.milliseconds(300))
            let album = DemoCatalogue.okComputer
            path = [.album(AlbumHit(title: album.title, artist: album.artist, year: album.year, cover: album.cover,
                                    trackCount: album.tracks.count))]
        case .artist:
            try? await DemoMode.pause(.milliseconds(300))
            path = [.artist("Radiohead")]
        case .artistFollowing:
            try? await Task.sleep(for: .milliseconds(300))
            path = [.artist("Four Tet")]
        case .radar, .radarEmpty:
            try? await DemoMode.pause(.milliseconds(300))
            path = [.radar]
        case .stats, .statsForbidden:
            try? await DemoMode.pause(.milliseconds(300))
            path = [.stats]
        case .song:
            try? await DemoMode.pause(.milliseconds(300))
            let album = DemoCatalogue.okComputer
            path = [.song(SongRef(title: album.tracks[4], artist: album.artist, album: album.title, year: album.year, cover: album.cover,
                                  durationSecs: Double(album.lengths[4]), deezerId: 3_135_554))]
        case .hiddenPeople:
            submit("radiohead ok computer")
            await DemoMode.wait { model.visible.count >= 3 }
            for candidate in model.visible.prefix(2) { model.setHidden(candidate.username, true) }
        case .linkBandcamp:
            submit(DemoFixtures.demoBandcampLink)
        case .linkSoundcloud:
            submit(DemoFixtures.demoSoundcloudLink)
        case .artistFailed:
            try? await DemoMode.pause(.milliseconds(300))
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
                        .font(.glyph(.headline, weight: .medium))
                        .foregroundStyle(.inkSecondary)
                        .frame(width: CoverSize.small)
                    Text(typed)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Spacer(minLength: Spacing.xs)
                    Image(systemName: "arrow.up.left")
                        .font(.glyph(.footnote, weight: .semibold))
                        .foregroundStyle(.inkTertiary)
                }
                .padding(.vertical, Spacing.s)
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
