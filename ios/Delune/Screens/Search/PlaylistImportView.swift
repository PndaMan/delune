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
    @State private var started: HuntBatch?
    @State private var problem: String?
    /// Someone who may ask but not download: how many requests went (Overseerr puts Request
    /// where Get would be).
    @State private var asked: Int?
    @State private var asking = false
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

    /// Asks for albums instead of getting them.
    private var asks: Bool { !app.canHunt && app.canRequest }
    /// Gets or asks: either way the albums can be ticked.
    private var acts: Bool { app.canHunt || asks }
    /// Saving needs search (the server checks the same).
    private var saves: Bool { app.me?.permissions.search ?? true }
    private var done: Bool { started != nil || asked != nil }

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
    }

    private var albumsPage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header
                switch phase {
                case .loading:
                    LoadingState()
                        .frame(maxWidth: .infinity)
                case .failed(let message):
                    ErrorState(message: message, retrying: { await load() })
                case .loaded(let playlist):
                    if playlist.albums.isEmpty {
                        EmptyState("No albums found", illumination: 0.1)
                    } else {
                        albums(playlist)
                    }
                    unmatched(playlist)
                }
            }
            .padding(.bottom, Spacing.end)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if acts, let playlist, !playlist.albums.isEmpty { getBar.bottomScrim() }
        }
    }

    /// "Saved to Playlists" for a moment (you're looking at it, so no Open); the Navidrome
    /// playlist's outcome under it.
    private func savedBar(_ saved: SavedPlaylist) -> some View {
        VStack(spacing: Spacing.xs) {
            if let problem {
                Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
            }
            if let made {
                Text(made.summary).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            }
            if let asked, asked > 0 {
                Button("Asked for \(Format.plural(asked, "album"))") { Router.shared.go(.requests) }
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .buttonStyle(.plain)
            }
            if showingSavedToast {
                Label("Saved to Playlists", systemImage: "checkmark")
                    .font(.plex(.bodyMedium))
                    .foregroundStyle(.ink)
                    .padding(.horizontal, Spacing.m)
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
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text(playlist?.title ?? link.title)
                .font(.plex(.title, weight: .bold))
                .tracking(-0.9)
                .foregroundStyle(.ink)
                .lineLimit(2)
            Text(facts)
                .font(.plex(.headline, weight: .regular))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.m)
        .padding(.bottom, Spacing.group)
    }

    /// "Spotify playlist, 15 songs".
    private var facts: String {
        let songs = playlist?.songs ?? link.tracks.count
        return "\(ProviderName.of(playlist?.provider ?? link.provider)) playlist, \(Format.plural(songs, "song"))"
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
        let selectable = !album.inLibrary && acts && !done
        return Button {
            guard selectable else { return }
            withAnimation(.snappy) {
                if skipped.contains(album.id) { skipped.remove(album.id) } else { skipped.insert(album.id) }
            }
        } label: {
            HStack(spacing: Spacing.inline) {
                CoverArt.album(album.cover, artist: album.artist, album: album.album, size: CoverSize.row,
                               state: app.coverState(artist: album.artist, album: album.album, inLibrary: album.inLibrary))
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    // Owned or left out: tertiary ink, still readable, rather than a faded row.
                    Text(album.album)
                        .font(.plex(.rowTitle, weight: .semibold))
                        .foregroundStyle(on ? Color.ink : .inkTertiary)
                        .lineLimit(1)
                    HStack(spacing: Spacing.xs) {
                        Text(album.artist).lineLimit(1)
                        if let year = album.year { Text(String(year)).foregroundStyle(.inkTertiary) }
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(on ? Color.inkSecondary : .inkTertiary)
                    Text(songsLine(album))
                        .font(.plex(.footnote))
                        .foregroundStyle(album.inLibrary ? Color.qualityLossless : on ? .inkSecondary : .inkTertiary)
                        .lineLimit(1)
                }
                Spacer(minLength: Spacing.xs)
                let huntID = StartKey.id(album.artist, album.album)
                if started != nil, on, Starts.shared.isStarting(huntID) {
                    StartingMark(size: 20)
                } else if started != nil, on, Starts.shared.reason(huntID) != nil {
                    Image(systemName: "exclamationmark.circle.fill")
                        .font(.glyph(.section))
                        .foregroundStyle(.danger)
                } else if selectable || (done && on) {
                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                        .font(.glyph(.section))
                        .foregroundStyle(on ? Color.brand : Color.inkTertiary)
                        .contentTransition(.symbolEffect(.replace))
                }
            }
            .padding(.vertical, Spacing.xs)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!selectable)
        .sensoryFeedback(.selection, trigger: on)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func songsLine(_ album: PlaylistAlbum) -> String {
        if album.inLibrary { return "In your library" }
        if let owned = album.ownedTracks, owned > 0, let total = album.trackCount {
            return "You have \(owned) of \(total)"
        }
        return album.songs.joined(separator: ", ")
    }

    /// Songs no album was found for: each a row that opens Search for it, to look by hand.
    @ViewBuilder
    private func unmatched(_ playlist: PlaylistAlbums) -> some View {
        if !playlist.unmatched.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                SectionHeader("Without an album")
                ForEach(Array(playlist.unmatched.enumerated()), id: \.offset) { _, song in
                    UnmatchedSongRow(title: song.title, artist: song.artist)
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
            // Saving the playlist: the moon while it goes, why not if it didn't.
            StartStatus(id: saveID, retry: asks ? save : getAll)
            GlassEffectContainer(spacing: Spacing.xs) {
                if let asked {
                    HStack(spacing: Spacing.s) {
                        Label(asked > 0 ? "Asked for \(Format.plural(asked, "album"))" : "Saved", systemImage: "checkmark")
                            .font(.plex(.bodyMedium))
                            .foregroundStyle(.qualityLossless)
                        Spacer()
                        if asked > 0 {
                            Button("See requests") { Router.shared.go(.requests) }
                                .font(.plex(.bodyMedium))
                                // Already on glass: no second layer of it.
                                .buttonStyle(.borderless)
                                .foregroundStyle(.brand)
                                .padding(.trailing, Spacing.xs)
                        }
                    }
                    .padding(.leading, Spacing.m)
                    .padding(.trailing, Spacing.xs)
                    .padding(.vertical, Spacing.xs)
                    .glassEffect(.regular, in: .capsule)
                } else if asks {
                    StickyActionButton(
                        title: wanted.isEmpty ? "Save playlist" : "Ask for \(Format.plural(wanted.count, "album"))",
                        systemImage: wanted.isEmpty ? "music.note.list" : "hand.raised",
                        isEnabled: !saving && !asking && (saves || !wanted.isEmpty), isWorking: asking, action: askAll)
                } else if let started {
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
                            systemImage: wanted.isEmpty ? "music.note.list" : "arrow.down.to.line",
                            isEnabled: !saving, action: getAll)
                        Menu {
                            Picker("Lowest quality", selection: $quality) {
                                ForEach(MinQuality.allCases.filter { $0 != .any }) { Text($0.label).tag($0) }
                            }
                        } label: {
                            HStack(spacing: Spacing.xxs) {
                                Text(quality.shortLabel)
                                Image(systemName: "chevron.up.chevron.down").font(.glyph(.caption, weight: .semibold))
                            }
                            .font(.plex(.body, weight: .medium))
                            .foregroundStyle(.ink)
                            .padding(.vertical, Spacing.xs)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                        .fixedSize()
                        .disabled(saving)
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
        asked = nil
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

    /// Make it a Navidrome playlist in the background (the auto setting); it carries on after
    /// this screen closes. Otherwise the saved playlist offers Add to Navidrome itself.
    private func makePlaylist(_ kept: SavedPlaylist) {
        let playlists = app.playlists
        Task {
            do {
                let playlist = try await playlists.addToNavidrome(kept)
                withAnimation(.smooth) { made = playlist }
                Haptics.success()
            } catch {
                problem = APIError.message(error)
            }
        }
    }

    /// The id the save runs under in `Starts` (PlaylistsModel.save).
    private var saveID: String { StartKey.id(url) }
    private var saving: Bool { Starts.shared.isStarting(saveID) }

    /// Gets the ticked albums, then saves the playlist with every album (ticked or not, so its
    /// missing list is whole) and turns into it. The albums show as looking at once; nothing waits
    /// on the button.
    private func getAll() {
        guard let playlist, !saving else { return }
        problem = nil
        let requests = wanted.map { $0.huntRequest(playlist: playlist.title, quality: quality) }
        let owned = playlist.albums.filter(\.inLibrary).count
        let url = url
        Task {
            if !requests.isEmpty, started == nil {
                // Returns before the first batch is sent; one that doesn't go keeps its reason.
                if var batch = try? await app.hunts.startMany(requests) {
                    batch.inLibrary = (batch.inLibrary ?? 0) + owned
                    withAnimation(.smooth) { started = batch }
                }
            }
            // A refusal shows under the bar (`StartStatus`), with Try again.
            guard let kept = try? await app.playlists.save(url: url, albums: playlist.albums) else { return }
            withAnimation(.smooth) {
                saved = kept
                showingSavedToast = true
            }
            Haptics.success()
            if app.autoPlaylists { makePlaylist(kept) }
        }
    }

    /// One request per ticked album, all at once; then the playlist is kept when they may save.
    /// Refusals say why under the bar.
    private func askAll() {
        guard let playlist, !asking, !saving else { return }
        problem = nil
        asking = true
        let albums = wanted
        let app = app
        let url = url
        Task {
            var sent = 0
            var refusal: String?
            await withTaskGroup(of: String?.self) { group in
                for album in albums {
                    let request = NewRequest(title: album.album, artist: album.artist, query: "\(album.artist) \(album.album)",
                                             link: nil, download: nil, qualityLabel: nil, note: nil, cover: album.cover)
                    group.addTask {
                        do {
                            try await app.api { try await $0.createRequest(request) }
                            return nil
                        } catch {
                            return APIError.message(error)
                        }
                    }
                }
                for await failure in group {
                    if let failure { refusal = refusal ?? failure } else { sent += 1 }
                }
            }
            asking = false
            if let refusal { problem = albums.count - sent > 1 ? "\(albums.count - sent) didn't go: \(refusal)" : refusal }
            if sent > 0 {
                Haptics.success()
                await PushManager.shared.askAfterFirstDownload()
            }
            await RequestsModel.shared.refresh()
            withAnimation(.smooth) { asked = sent }
            if saves { await keep(url: url, albums: playlist.albums) }
        }
    }

    /// Saving again after it didn't go, for someone who asks: the requests went already.
    private func save() {
        guard let playlist, saves, !saving else { return }
        let url = url
        Task { await keep(url: url, albums: playlist.albums) }
    }

    private func keep(url: String, albums: [PlaylistAlbum]) async {
        guard let kept = try? await app.playlists.save(url: url, albums: albums) else { return }
        withAnimation(.smooth) {
            saved = kept
            showingSavedToast = true
        }
    }
}
