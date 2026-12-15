import SwiftUI

/// A pasted Spotify/Deezer/Apple Music playlist, as the albums its songs are on. delune gets the
/// best complete copy of each, the same way as "Get best copy" on one album (web: playlist-import.tsx).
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
    /// Asked after every "Get", unless they've chosen to always have it done.
    @State private var askingPlaylist = false
    @State private var made: NavidromePlaylist?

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
        List {
            VStack(alignment: .leading, spacing: 6) {
                Text(playlist?.title ?? link.title)
                    .font(.title.bold())
                if let summary {
                    Text(summary)
                        .font(.headline)
                        .foregroundStyle(.secondary)
                }
            }
            .listRowSeparator(.hidden)
            .padding(.vertical, 6)

            switch phase {
            case .loading:
                HStack(spacing: 12) {
                    ProgressView()
                    Text("Finding the album for each of \(Format.plural(link.tracks.count, "song"))")
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 24)
                .frame(maxWidth: .infinity)
                .listRowSeparator(.hidden)
            case .failed(let message):
                ContentUnavailableView {
                    Label("Couldn't read this playlist", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(message)
                } actions: {
                    Button("Try again") { Task { await load() } }
                }
                .listRowSeparator(.hidden)
            case .loaded(let playlist):
                if playlist.albums.isEmpty {
                    ContentUnavailableView("No albums found for these songs", systemImage: "music.note.list")
                        .listRowSeparator(.hidden)
                } else {
                    ForEach(playlist.albums) { album in
                        albumRow(album)
                    }
                }
                if !playlist.unmatched.isEmpty {
                    DisclosureGroup("Couldn't find \(Format.plural(playlist.unmatched.count, "song"))") {
                        ForEach(Array(playlist.unmatched.enumerated()), id: \.offset) { _, track in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(track.title).lineLimit(1)
                                if let artist = track.artist {
                                    Text(artist)
                                        .font(.subheadline)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                            }
                        }
                    }
                    .foregroundStyle(.secondary)
                    .listRowSeparator(.hidden)
                }
            }
        }
        .listStyle(.plain)
        .safeAreaInset(edge: .bottom) {
            if app.canHunt, let playlist, !playlist.albums.isEmpty { getBar }
        }
        .task(id: url) { await load() }
        .confirmationDialog("Make playlist?", isPresented: $askingPlaylist, titleVisibility: .visible) {
            Button("Yes") {
                makePlaylist()
                Router.shared.go(.tab(.downloads))
            }
            Button("No", role: .cancel) { Router.shared.go(.tab(.downloads)) }
        }
    }

    /// "12 albums, 3 in your library": facts the list itself doesn't sum up.
    private var summary: String? {
        guard let playlist else { return nil }
        let owned = playlist.albums.filter(\.inLibrary).count
        var text = Format.plural(playlist.albums.count, "album")
        if owned > 0 { text += ", \(owned) in your library" }
        return text
    }

    private func albumRow(_ album: PlaylistAlbum) -> some View {
        let on = !album.inLibrary && !skipped.contains(album.id)
        let selectable = !album.inLibrary && app.canHunt && started == nil
        return Button {
            guard selectable else { return }
            if skipped.contains(album.id) { skipped.remove(album.id) } else { skipped.insert(album.id) }
        } label: {
            HStack(spacing: 14) {
                Group {
                    if album.cover != nil {
                        RemoteImage(address: album.cover, maxPixels: 300, cornerRadius: 10)
                    } else {
                        FolderArtwork(artist: album.artist, album: album.album, cornerRadius: 10)
                    }
                }
                .frame(width: 64, height: 64)
                .saturation(album.inLibrary ? 0 : 1)
                VStack(alignment: .leading, spacing: 3) {
                    Text(album.album)
                        .font(.body.weight(.semibold))
                        .lineLimit(1)
                    Text(album.artist)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    if album.inLibrary {
                        Text("In your library")
                            .font(.footnote)
                            .foregroundStyle(.green)
                    } else if let owned = album.ownedTracks, owned > 0, let total = album.trackCount {
                        Text("\(owned)/\(total)").monospacedDigit()
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    } else if album.songs.count > 1 {
                        Text("\(Format.plural(album.songs.count, "song")) from the playlist")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 8)
                if selectable || (started != nil && on) {
                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                        .font(.title2)
                        .foregroundStyle(on ? Color.accentColor : Color.secondary)
                }
            }
            .padding(.vertical, 4)
            .contentShape(Rectangle())
            .opacity(album.inLibrary ? 0.55 : (on ? 1 : 0.6))
        }
        .buttonStyle(.plain)
        .disabled(!selectable)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private var getBar: some View {
        VStack(spacing: 6) {
            if let problem {
                Text(problem).font(.footnote).foregroundStyle(.red)
            }
            if let made {
                Text(made.summary).font(.footnote).foregroundStyle(.secondary)
            }
            if let started {
                Button {
                    Router.shared.go(.tab(.downloads))
                } label: {
                    Label(started.summary, systemImage: "checkmark")
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                }
                .buttonStyle(.bordered)
            } else {
                HStack(spacing: 10) {
                    Button(action: getAll) {
                        Group {
                            if working {
                                ProgressView()
                            } else {
                                Text(wanted.isEmpty ? "Nothing to get" : "Get \(Format.plural(wanted.count, "album"))")
                            }
                        }
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(working || wanted.isEmpty)

                    Menu {
                        Picker("Lowest quality", selection: $quality) {
                            ForEach(MinQuality.allCases.filter { $0 != .any }) { Text($0.shortLabel).tag($0) }
                        }
                    } label: {
                        HStack(spacing: 5) {
                            Text(quality == .any ? "Any quality" : quality.shortLabel)
                            Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold))
                        }
                        .font(.subheadline.weight(.medium))
                        .frame(height: 50)
                        .padding(.horizontal, 4)
                    }
                    .menuStyle(.button)
                    .buttonStyle(.bordered)
                    .fixedSize()
                    .disabled(working)
                    .accessibilityLabel("Lowest quality")
                    .accessibilityValue(quality.shortLabel)
                }
            }
        }
        .buttonBorderShape(.roundedRectangle(radius: 14))
        .padding(.horizontal, 20)
        .padding(.vertical, 10)
        .background(.bar)
    }

    private func load() async {
        phase = .loading
        made = nil
        skipped = []
        started = nil
        problem = nil
        let url = url
        do {
            let playlist = try await app.api { try await $0.playlistAlbums(url: url) }
            phase = .loaded(playlist)
        } catch {
            if Task.isCancelled { return }
            phase = .failed(APIError.from(error).localizedDescription)
        }
    }

    /// Make it a Navidrome playlist in the background; it carries on after this screen closes.
    private func makePlaylist() {
        let url = url
        let app = app
        Task {
            do {
                made = try await app.api { try await $0.makeNavidromePlaylist(url: url) }
                Haptics.success()
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }

    private func getAll() {
        guard let playlist else { return }
        working = true
        problem = nil
        let requests = wanted.map { $0.huntRequest(playlist: playlist.title, quality: quality) }
        let owned = playlist.albums.filter(\.inLibrary).count
        Task {
            defer { working = false }
            do {
                var batch = try await app.hunts.startMany(requests)
                batch.inLibrary = (batch.inLibrary ?? 0) + owned
                started = batch
                if app.autoPlaylists {
                    makePlaylist()
                    Router.shared.go(.tab(.downloads))
                } else {
                    askingPlaylist = true
                }
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}
