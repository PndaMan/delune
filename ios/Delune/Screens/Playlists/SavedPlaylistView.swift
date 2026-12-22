import SwiftUI

/// A saved playlist: its songs in the original's order, missing ones dimmed with a mark for
/// what's happening about their album. Right after pasting (`justSaved`) it shows in the Search
/// tab with what's missing first, each with its action.
struct SavedPlaylistView: View {
    let id: String
    var initial: SavedPlaylist? = nil
    /// In the Search tab, straight after Get: missing albums first, the menu in the header.
    var justSaved = false

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var actions = MissingActions()
    @State private var showingMissing = false
    @State private var confirmingRemove = false
    @State private var addingToNavidrome = false
    /// An album opened from a hunt's sheet, pushed in whichever stack this is in (Search's right
    /// after Get, Profile's otherwise).
    @State private var album: AlbumHit?
    @Environment(\.openURL) private var openURL

    private var playlist: SavedPlaylist? { app.playlists.playlists[id] ?? initial }
    /// Someone else's (an admin looking): nothing to get or remove.
    private var readOnly: Bool { playlist.map { $0.owner != app.me?.username } ?? true }
    /// Get, Get all and Pick need hunting; someone who may only ask sees where each album is.
    private var getsMissing: Bool { !readOnly && app.canHunt }

    var body: some View {
        if justSaved {
            content
        } else {
            content
                .detailPage(playlist?.title ?? "")
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        if let playlist { menu(playlist) }
                    }
                }
        }
    }

    private var content: some View {
        List {
            if let playlist {
                header(playlist).titleRow()
                playButton(playlist).titleRow()
                if let problem = actions.problem {
                    Text(problem).font(.plex(.detail)).foregroundStyle(.danger).titleRow()
                }
                let sections = justSaved ? playlist.missingGroups() : []
                if !sections.isEmpty {
                    Section {
                        ForEach(sections) { section in
                            MissingRows(playlist: playlist, items: section.items, actions: actions, readOnly: !getsMissing)
                        }
                    } header: {
                        SectionHeader("Missing", inList: true)
                    }
                    Section {
                        songs(playlist)
                    } header: {
                        SectionHeader("Songs", inList: true)
                    }
                } else {
                    songs(playlist)
                }
            } else if let error = app.loadFailure(app.playlists.errors[id]) {
                ErrorState(message: error, retrying: { await app.playlists.refresh(id) }).titleRow()
            } else {
                LoadingState(inList: true).titleRow()
            }
            Color.clear.frame(height: 80).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .refreshable { await app.playlists.refresh(id) }
        .task {
            if let initial, app.playlists.playlists[id] == nil { app.playlists.store(initial) }
            await app.playlists.refresh(id)
        }
        .onAppear { app.playlists.appeared(id) }
        .onDisappear { app.playlists.disappeared(id) }
        .navigationDestination(isPresented: $showingMissing) { MissingView(id: id) }
        .navigationDestination(item: $album) { SearchDestination(route: .album($0)) }
        .glassSheet(item: $actions.openHunt, detents: [.medium, .large]) { hunt in
            HuntDetailView(huntID: hunt.id, fallback: hunt) { album = $0 }
        }
        // Only Navidrome's copy asks first: Undo can't bring that back. Removing it here has Undo.
        .confirmationDialog("Remove \(playlist?.title ?? "playlist") from Navidrome too?",
                            isPresented: $confirmingRemove, titleVisibility: .visible) {
            Button("Remove", role: .destructive) { remove(navidrome: true) }
        }
    }

    // MARK: Header

    @ViewBuilder
    private func header(_ playlist: SavedPlaylist) -> some View {
        if justSaved {
            HStack(alignment: .center, spacing: Spacing.m) {
                PlaylistMosaic(covers: playlist.covers, size: 72)
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(playlist.title)
                        .plexStyle(.section)
                        .foregroundStyle(.ink)
                        .lineLimit(2)
                    Text(playlist.facts)
                        .font(.plex(.detail))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                }
                Spacer(minLength: Spacing.xs)
                menu(playlist)
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
            }
            .padding(.top, Spacing.m)
        } else {
            VStack(spacing: Spacing.xs) {
                PlaylistMosaic(covers: playlist.covers, size: 200)
                    .shadow(color: .black.opacity(0.35), radius: 18, y: 10)
                    .padding(.bottom, Spacing.s)
                Text(playlist.title)
                    .plexStyle(.title)
                    .foregroundStyle(.ink)
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                // The facts line takes the songs' size in the secondary colour (as on Release).
                Text(playlist.facts)
                    .font(.plex(.body))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                if playlist.missing > 0 {
                    Button { showingMissing = true } label: {
                        HStack(spacing: Spacing.xxs) {
                            Text("\(playlist.missing) missing")
                            Image(systemName: "chevron.right").font(.glyph(.caption, weight: .semibold))
                        }
                        .font(.plex(.bodyMedium))
                        .monospacedDigit()
                        // Missing is a warning, as on the web; the accent is for Get.
                        .foregroundStyle(.warning)
                        .padding(.vertical, Spacing.xxs)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.top, Spacing.s)
            .padding(.bottom, Spacing.m)
        }
    }

    // MARK: Play

    /// Under the header, as Apple Music puts Play there: in Nautiline when it's installed, else in
    /// Navidrome. Not in Navidrome yet: Add to Navidrome, which then turns into Play.
    @ViewBuilder
    private func playButton(_ playlist: SavedPlaylist) -> some View {
        if let target = Self.playTarget(playlist, nautiline: Nautiline.installed) {
            Button { openURL(target) } label: {
                Label("Play", systemImage: "play.fill")
                    .font(.plex(.rowTitle, weight: .semibold))
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .controlSize(.large)
            .padding(.bottom, Spacing.s)
        } else if playlist.navidromeId == nil, !readOnly {
            Button { addToNavidrome(playlist) } label: {
                HStack(spacing: Spacing.xs) {
                    if addingToNavidrome { InlineSpinner(.small) } else { Image(systemName: "plus") }
                    Text("Add to Navidrome")
                }
                .font(.plex(.bodyMedium))
                .foregroundStyle(.ink)
                .frame(maxWidth: .infinity)
            }
            .buttonStyle(.glass)
            .controlSize(.large)
            .disabled(addingToNavidrome)
            .padding(.bottom, Spacing.s)
        }
    }

    /// Where Play goes: Nautiline when it's installed, else Navidrome's own page for it.
    static func playTarget(_ playlist: SavedPlaylist, nautiline: Bool) -> URL? {
        guard playlist.navidromeId != nil else { return nil }
        if nautiline { return Nautiline.appURL }
        return playlist.navidromeLink.flatMap(URL.init(string:))
    }

    private func addToNavidrome(_ playlist: SavedPlaylist) {
        addingToNavidrome = true
        let playlists = app.playlists
        Task {
            defer { addingToNavidrome = false }
            do {
                try await playlists.addToNavidrome(playlist)
                Haptics.success()
            } catch {
                Toasts.shared.error(APIError.message(error))
            }
        }
    }

    private func menu(_ playlist: SavedPlaylist) -> some View {
        MoreMenu {
            // Play opens Nautiline when it's there; Navidrome's page stays a step away.
            if Nautiline.installed, let link = playlist.navidromeLink, let url = URL(string: link) {
                Link(destination: url) {
                    Label("Open in Navidrome", systemImage: "safari")
                }
            }
            if playlist.navidromeId != nil, !Nautiline.installed {
                Link(destination: Nautiline.storeURL) {
                    Label("Get Nautiline", systemImage: "arrow.down.app")
                }
            }
            if playlist.missing > 0 {
                Button { showingMissing = true } label: {
                    Label("Missing (\(playlist.missing))", systemImage: "circle.dashed")
                }
                ShareLink(item: playlist.missingList) {
                    Label("Share missing list", systemImage: "square.and.arrow.up")
                }
            }
            if !readOnly {
                Divider()
                Button(role: .destructive) { remove(navidrome: false) } label: {
                    Label("Remove", systemImage: "trash")
                }
                if playlist.navidromeId != nil {
                    Button(role: .destructive) { confirmingRemove = true } label: {
                        Label("Remove from Navidrome too", systemImage: "trash")
                    }
                }
            }
        }
    }

    // MARK: Songs

    private func songs(_ playlist: SavedPlaylist) -> some View {
        ForEach(Array(playlist.songs.enumerated()), id: \.offset) { _, song in
            SavedSongRow(song: song, album: playlist.album(of: song)).flatListRow()
        }
    }

    // MARK: Removing

    private func remove(navidrome: Bool) {
        let id = id
        let playlists = app.playlists
        if justSaved {
            Router.shared.goHome()
        } else {
            dismiss()
        }
        if navidrome {
            Task { await playlists.remove(id, navidrome: true) }
        } else {
            playlists.removeWithUndo(id)
        }
    }
}

/// One song: its album's cover, title, artist, and its length, or a mark when the library
/// doesn't have it.
struct SavedSongRow: View {
    let song: SavedSong
    let album: SavedAlbum?

    private var state: MissingState? {
        guard !song.inLibrary else { return nil }
        guard let album else { return .notFound }
        return album.state ?? .notStarted
    }

    var body: some View {
        HStack(spacing: Spacing.s) {
            Group {
                if let album {
                    CoverArt.album(album.cover, artist: album.artist, album: album.album, size: CoverSize.small)
                } else {
                    CoverArt(nil, size: CoverSize.small)
                }
            }
            .opacity(state == nil ? 1 : 0.5)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                // 15 like every other tracklist, the web's too.
                // Not in the library: tertiary ink, still readable, rather than a faded row.
                Text(song.title)
                    .font(.plex(.bodyMedium))
                    .foregroundStyle(state == nil ? Color.ink : .inkTertiary)
                    .lineLimit(1)
                if let artist = song.artist ?? album?.artist {
                    Text(artist)
                        .font(.plex(.detail))
                        .foregroundStyle(state == nil ? Color.inkSecondary : .inkTertiary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            if let state {
                Image(systemName: state.symbol)
                    .font(.glyph(.headline))
                    .foregroundStyle(state.tint)
                    .accessibilityLabel("Missing")
            } else if let seconds = song.durationSecs {
                Text(Format.trackTime(Double(seconds)))
                    .font(.plex(.footnote))
                    .monospacedDigit()
                    .foregroundStyle(.inkTertiary)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}

#Preview {
    NavigationStack { SavedPlaylistView(id: DemoFixtures.savedPlaylistID) }
        .environment(AppModel.shared)
        .environment(Router.shared)
}
