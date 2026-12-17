import SwiftUI

/// A pasted Spotify/Deezer/Apple Music playlist, as the albums its songs are on. delune gets the
/// best complete copy of each, the same way as "Get best copy" on one album (spec A8). Get also
/// saves the playlist, and the screen turns into it: what's missing first, live.
struct PlaylistImportView: View {
    let link: ResolvedLink
    /// What was pasted: the server reads the playlist again from it.
    let url: String

    @Environment(AppModel.self) private var app
    @State private var phase: Phase = .loading
    @State private var skipped: Set<String> = []
    @State private var quality: MinQuality = .lossless
    @State private var working = false
    @State private var started: HuntBatch?
    @State private var problem: String?
    @State private var showUnmatched = false
    /// Asked after every "Get", unless they've chosen to always have it done.
    @State private var askingPlaylist = false
    @State private var made: NavidromePlaylist?
    /// Kept in Playlists after Get.
    @State private var saved: SavedPlaylist?
    @State private var showingSavedToast = false

    enum Phase: Equatable {
        case loading
        case failed(String)
        case loaded(PlaylistAlbums)
    }

    private var playlist: PlaylistAlbums? {
        if case .loaded(let playlist) = phase { return playlist }
        return nil
    }

    private var wanted: [PlaylistAlbum] {
        (playlist?.albums ?? []).filter { !$0.inLibrary && !skipped.contains($0.id) }
    }

    var body: some View {
        Group {
            if let saved {
                SavedPlaylistView(id: saved.id, initial: saved, justSaved: true)
                    .safeAreaInset(edge: .bottom, spacing: 0) { savedBar(saved) }
                    .task(id: saved.id) {
                        try? await Task.sleep(for: .seconds(5))
                        withAnimation(.smooth) { showingSavedToast = false }
                    }
            } else {
                albumsPage
            }
        }
        .task(id: url) { await load() }
        .confirmationDialog("Make playlist?", isPresented: $askingPlaylist, titleVisibility: .visible) {
            Button("Yes") { makePlaylist() }
            Button("No", role: .cancel) {}
        }
    }

    private var albumsPage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header
                switch phase {
                case .loading:
                    VStack(spacing: Spacing.l) {
                        LoadingState()
                        Text("Finding the album for each of \(Format.plural(link.tracks.count, "song"))")
                            .font(.plex(.body))
                            .foregroundStyle(.inkSecondary)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                case .failed(let message):
                    ErrorState(message) { Task { await load() } }
                case .loaded(let playlist):
                    if playlist.albums.isEmpty {
                        EmptyState("No albums found", illumination: 0.1)
                    } else {
                        albums(playlist)
                    }
                    unmatched(playlist)
                }
            }
            .padding(.bottom, Spacing.xl)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if app.canHunt, let playlist, !playlist.albums.isEmpty { getBar.bottomScrim() }
        }
    }

    /// "Saved to Playlists" for a moment, with Open; the Navidrome playlist's outcome under it.
    private func savedBar(_ saved: SavedPlaylist) -> some View {
        VStack(spacing: Spacing.xs) {
            if let problem {
                Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
            }
            if let made {
                Text(made.summary).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            }
            if showingSavedToast {
                HStack(spacing: Spacing.s) {
                    Label("Saved to Playlists", systemImage: "checkmark")
                        .font(.plex(.bodyMedium))
                        .foregroundStyle(.ink)
                    Spacer()
                    Button("Open") { Router.shared.openPlaylist(saved.id) }
                        .font(.plex(.bodyMedium))
                        // Already on glass: no second layer of it.
                        .buttonStyle(.borderless)
                        .foregroundStyle(.brand)
                        .padding(.trailing, Spacing.xs)
                }
                .padding(.leading, Spacing.m)
                .padding(.trailing, Spacing.xs)
                .padding(.vertical, Spacing.s)
                .glassEffect(.regular, in: .capsule)
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.bottom, Spacing.xs)
    }

    // MARK: Header

    private var header: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            Text(playlist?.title ?? link.title)
                .font(.plex(size: 32, weight: .bold, relativeTo: .largeTitle))
                .tracking(-0.9)
                .foregroundStyle(.ink)
                .lineLimit(2)
            Text(facts)
                .font(.plex(size: 17, weight: .regular, relativeTo: .body))
                .monospacedDigit()
                .foregroundStyle(Color.ink.opacity(0.85))
            if let summary {
                Text(summary)
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.m)
        .padding(.bottom, Spacing.l)
    }

    /// "Spotify playlist, 15 songs".
    private var facts: String {
        let songs = playlist?.songs ?? link.tracks.count
        return "\(ProviderName.of(playlist?.provider ?? link.provider)) playlist, \(Format.plural(songs, "song"))"
    }

    /// "8 albums, 2 already in your library": facts the list itself doesn't sum up.
    private var summary: String? {
        guard let playlist, !playlist.albums.isEmpty else { return nil }
        let owned = playlist.albums.filter(\.inLibrary).count
        var text = Format.plural(playlist.albums.count, "album")
        if owned > 0 { text += ", \(owned) already in your library" }
        return text
    }

    // MARK: Albums

    private func albums(_ playlist: PlaylistAlbums) -> some View {
        VStack(spacing: 0) {
            ForEach(playlist.albums) { album in
                albumRow(album)
            }
        }
        .padding(.horizontal, Spacing.page)
    }

    private func albumRow(_ album: PlaylistAlbum) -> some View {
        let on = !album.inLibrary && !skipped.contains(album.id)
        let selectable = !album.inLibrary && app.canHunt && started == nil
        return Button {
            guard selectable else { return }
            withAnimation(.snappy) {
                if skipped.contains(album.id) { skipped.remove(album.id) } else { skipped.insert(album.id) }
            }
        } label: {
            HStack(spacing: Spacing.m) {
                CoverArt.album(album.cover, artist: album.artist, album: album.album, size: 64,
                               state: app.coverState(artist: album.artist, album: album.album, inLibrary: album.inLibrary))
                VStack(alignment: .leading, spacing: 2) {
                    Text(album.album)
                        .font(.plex(size: 16, weight: .semibold, relativeTo: .body))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    HStack(spacing: 6) {
                        Text(album.artist).lineLimit(1)
                        if let year = album.year { Text(String(year)).foregroundStyle(.inkTertiary) }
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    Text(songsLine(album))
                        .font(.plex(.footnote))
                        .foregroundStyle(album.inLibrary ? Color.qualityLossless : Color.inkSecondary.opacity(0.85))
                        .lineLimit(1)
                }
                Spacer(minLength: Spacing.xs)
                if selectable || (started != nil && on) {
                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 24))
                        .foregroundStyle(on ? Color.brand : Color.inkTertiary)
                        .contentTransition(.symbolEffect(.replace))
                }
            }
            .padding(.vertical, 10)
            .contentShape(Rectangle())
            .opacity(album.inLibrary ? 0.55 : (on ? 1 : 0.5))
        }
        .buttonStyle(.plain)
        .disabled(!selectable)
        .sensoryFeedback(.selection, trigger: on)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func songsLine(_ album: PlaylistAlbum) -> String {
        if album.inLibrary { return "In your library" }
        if let owned = album.ownedTracks, owned > 0, let total = album.trackCount {
            return "You have \(owned) of \(total). \(album.songs.joined(separator: ", "))"
        }
        return album.songs.joined(separator: ", ")
    }

    @ViewBuilder
    private func unmatched(_ playlist: PlaylistAlbums) -> some View {
        if !playlist.unmatched.isEmpty {
            VStack(alignment: .leading, spacing: Spacing.xs) {
                Button {
                    withAnimation(.smooth) { showUnmatched.toggle() }
                } label: {
                    HStack(spacing: 6) {
                        Text("\(Format.plural(playlist.unmatched.count, "song")) without an album")
                        Image(systemName: "chevron.down")
                            .font(.system(size: 12, weight: .semibold))
                            .rotationEffect(.degrees(showUnmatched ? 180 : 0))
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                }
                .buttonStyle(.plain)
                if showUnmatched {
                    Text(playlist.unmatched.map { [$0.title, $0.artist].compactMap { $0 }.joined(separator: ", ") }.joined(separator: "\n"))
                        .font(.plex(.detail))
                        .foregroundStyle(.inkTertiary)
                        .transition(.opacity)
                }
            }
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.l)
        }
    }

    // MARK: Getting them

    private var getBar: some View {
        VStack(spacing: Spacing.xs) {
            if let problem {
                Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
            }
            if let made {
                Text(made.summary).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            }
            GlassEffectContainer(spacing: Spacing.xs) {
                if let started {
                    HStack(spacing: Spacing.s) {
                        Label(started.summary, systemImage: "checkmark")
                            .font(.plex(.bodyMedium))
                            .foregroundStyle(.qualityLossless)
                        Spacer()
                        Button("See progress") { Router.shared.go(.tab(.downloads)) }
                            .font(.plex(.bodyMedium))
                            // Already on glass: no second layer of it.
                            .buttonStyle(.borderless)
                            .foregroundStyle(.brand)
                            .padding(.trailing, Spacing.xs)
                    }
                    .padding(.leading, Spacing.m)
                    .padding(.trailing, Spacing.xs)
                    .padding(.vertical, Spacing.xs)
                    .glassEffect(.regular, in: .capsule)
                } else {
                    HStack(spacing: Spacing.xs) {
                        // Nothing to get still saves the playlist.
                        StickyActionButton(
                            title: wanted.isEmpty ? "Save playlist" : "Get \(Format.plural(wanted.count, "album"))",
                            systemImage: wanted.isEmpty ? "music.note.list" : "arrow.down.to.line", isWorking: working, action: getAll)
                        Menu {
                            Picker("Lowest quality", selection: $quality) {
                                ForEach(MinQuality.allCases.filter { $0 != .any }) { Text($0.label).tag($0) }
                            }
                        } label: {
                            HStack(spacing: 5) {
                                Text(quality.shortLabel)
                                Image(systemName: "chevron.up.chevron.down").font(.system(size: 11, weight: .semibold))
                            }
                            .font(.plex(size: 15, weight: .medium, relativeTo: .subheadline))
                            .foregroundStyle(.ink)
                            .padding(.vertical, 6)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                        .fixedSize()
                        .disabled(working)
                        .accessibilityLabel("Lowest quality")
                        .accessibilityValue(quality.label)
                    }
                }
            }
            .animation(.smooth, value: started)
        }
        .padding(.horizontal, Spacing.page)
        .padding(.bottom, Spacing.xs)
    }

    private func load() async {
        phase = .loading
        made = nil
        saved = nil
        showingSavedToast = false
        skipped = []
        started = nil
        problem = nil
        let url = url
        do {
            let playlist = try await app.api { try await $0.playlistAlbums(url: url) }
            withAnimation(.smooth) { phase = .loaded(playlist) }
        } catch {
            if Task.isCancelled { return }
            phase = .failed(APIError.message(error))
        }
    }

    /// Make it a Navidrome playlist in the background; it carries on after this screen closes.
    private func makePlaylist() {
        let url = url
        let app = app
        Task {
            do {
                let playlist = try await app.api { try await $0.makeNavidromePlaylist(url: url) }
                withAnimation(.smooth) { made = playlist }
                Haptics.success()
            } catch {
                problem = APIError.message(error)
            }
        }
    }

    /// Gets the ticked albums, then saves the playlist with every album (ticked or not, so its
    /// missing list is whole) and turns into it.
    private func getAll() {
        guard let playlist else { return }
        working = true
        problem = nil
        let requests = wanted.map { $0.huntRequest(playlist: playlist.title, quality: quality) }
        let owned = playlist.albums.filter(\.inLibrary).count
        let url = url
        Task {
            defer { working = false }
            if !requests.isEmpty {
                do {
                    var batch = try await app.hunts.startMany(requests)
                    batch.inLibrary = (batch.inLibrary ?? 0) + owned
                    withAnimation(.smooth) { started = batch }
                } catch {
                    problem = APIError.message(error)
                    Haptics.error()
                    return
                }
            }
            do {
                let kept = try await app.playlists.save(url: url, albums: playlist.albums)
                withAnimation(.smooth) {
                    saved = kept
                    showingSavedToast = true
                }
                Haptics.success()
            } catch {
                // The albums are on their way all the same; only keeping the playlist failed.
                problem = APIError.message(error)
                Haptics.error()
            }
            if app.autoPlaylists { makePlaylist() } else { askingPlaylist = true }
        }
    }
}
