import SwiftUI

/// A song to show on its own page.
struct SongRef: Hashable, Sendable {
    var title: String
    var artist: String?
    var album: String?
    var year: Int?
    var cover: String?
    var durationSecs: Double?
    /// The song on Deezer, so it can be fetched on its own.
    var deezerId: Int64? = nil
}

/// One song: its cover, where it's from, and its words verse by verse (web: SongBody).
struct SongView: View {
    let song: SongRef

    @Environment(AppModel.self) private var app
    @State private var lines: [String] = []
    @State private var loading = true
    /// The words couldn't be looked up (offline, the server broke): not the same as none.
    @State private var loadError: APIError?
    @State private var copied = false
    /// Find on Soulseek: the results push over this page.
    @State private var finding: String?
    /// The song's own fetch with the downloader, once asked for.
    @State private var songJobID: String?
    @State private var fetchingSong = false

    private var songJob: DownloadJob? { songJobID.flatMap { app.downloads.job(id: $0) } }
    private var hasAlbum: Bool { !(song.artist ?? "").isEmpty && !(song.album ?? "").isEmpty }
    /// The downloader may fetch this one song: it's known on Deezer.
    private var songFetchWith: String? { song.deezerId == nil ? nil : app.getting.fetchWith }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                words
            }
            .padding(.bottom, Spacing.section)
        }
        .scrollIndicators(.hidden)
        .background { AlbumGlow(cover: song.cover, artist: song.artist, album: song.album ?? song.title) }
        .nightSky()
        .detailPage(song.title)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            if hasMenu {
                ToolbarItem(placement: .topBarTrailing) {
                    MoreMenu { menu }
                }
            }
        }
        .findDestination($finding)
        .task(id: song) { await load() }
        // Cancelled, or taken off the list: it can be fetched again.
        .onChange(of: songJob == nil || FetchStatus(songJob) == .stopped) { _, gone in
            if gone { songJobID = nil }
        }
    }

    private func load() async {
        let (artist, title, duration) = (song.artist, song.title, song.durationSecs)
        do {
            let found = try await app.api { try await $0.lyrics(artist: artist, title: title, durationSecs: duration) }
            withAnimation(.smooth) {
                lines = found.map(LyricsText.lines) ?? []
                loadError = nil
                loading = false
            }
        } catch {
            let failure = APIError.from(error)
            if failure.isCancelled { return }
            withAnimation(.smooth) {
                loadError = failure
                loading = false
            }
        }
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

    private func copy() {
        let text = ([song.title, song.artist ?? "", ""] + lines).joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        UIPasteboard.general.string = text
        Haptics.success()
        withAnimation(.smooth) { copied = true }
        Task {
            try? await Task.sleep(for: .seconds(2))
            withAnimation(.smooth) { copied = false }
        }
    }

    // MARK: Hero

    private var hero: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.album(song.cover, artist: song.artist, album: song.album ?? song.title, cornerRadius: Radius.xxl)
                .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
                .padding(.horizontal, Spacing.xl)
                .padding(.top, Spacing.s)
            Text(song.title)
                .font(.plex(.title, weight: .bold))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.75)
                .padding(.top, Spacing.xl)
            if let artist = song.artist, !artist.isEmpty {
                NavigationLink(value: SearchRoute.artist(artist)) {
                    Text(artist)
                        .font(.plex(.headline, weight: .regular))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.top, Spacing.hair)
            }
            if let facts {
                Text(facts)
                    .font(.plex(.body))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .padding(.top, Spacing.xs)
            }
            actions
                .padding(.top, Spacing.l)
        }
        .padding(.horizontal, Spacing.page)
    }

    /// "OK Computer, 4:23".
    private var facts: String? {
        let parts = [song.album, Format.trackTime(song.durationSecs)].compactMap { $0 }.filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    // MARK: Words

    @ViewBuilder
    private var words: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            if loading {
                VStack(alignment: .leading, spacing: Spacing.xs) {
                    ForEach(0..<7, id: \.self) { i in
                        RoundedRectangle(cornerRadius: Radius.sm)
                            .fill(Color.washMuted.opacity(0.6))
                            .frame(width: CGFloat(150 + (i * 37) % 140), height: 15)
                    }
                }
            } else if let loadError {
                ErrorState(loadError, retry: retryLoad)
            } else if lines.isEmpty {
                EmptyLine("No words for this one yet")
            } else {
                ForEach(Array(LyricsText.verses(lines).enumerated()), id: \.offset) { _, verse in
                    Text(verse.joined(separator: "\n"))
                        .font(.plex(.headline, weight: .medium))
                        .lineSpacing(6)
                        .foregroundStyle(.ink)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Text("Words from LRCLIB")
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkTertiary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .textSelection(.enabled)
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.section)
    }

    // MARK: Actions

    /// One button, then one status line (App Store): the album's Get best copy (or its status, or
    /// Ask for it), or this song's fetch when it has no album. The rest is under ⋯.
    private var actions: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            if hasAlbum, let artist = song.artist, let album = song.album {
                BestCopyButton(artist: artist, album: album, year: song.year, cover: song.cover,
                               fetchInline: false, showsReason: songJobID == nil)
            } else if let name = songFetchWith, songJobID == nil {
                Button(action: fetchSong) {
                    HStack(spacing: Spacing.xs) {
                        if fetchingSong { InlineSpinner(.small) } else { Image(systemName: "square.and.arrow.down") }
                        Text("Fetch with \(name)").lineLimit(1)
                    }
                    .font(.plex(.rowTitle, weight: .semibold))
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
                .disabled(fetchingSong)
            }
            songStatus
        }
        .animation(.smooth, value: songJob?.status)
    }

    /// Where this song's own fetch is: going, in Review, or why it missed.
    @ViewBuilder
    private var songStatus: some View {
        if songJobID != nil, let name = app.getting.fetchWith {
            switch FetchStatus(songJob) {
            case .inReview:
                Button { if let songJobID { Router.shared.openReview(songJobID) } } label: {
                    StatusLine(text: "In Review", systemImage: "tray", color: .statusGood, role: .body)
                }
                .buttonStyle(.plain)
            case .inLibrary:
                StatusLine(text: "In your library", systemImage: "checkmark.circle", color: .statusGood, role: .body)
            case .missed:
                ReasonLine(reason: PlainReason.line(songJob?.error, downloader: name) ?? "\(name) couldn't find it")
            case .stopped:
                EmptyView()
            case .going:
                StatusLine(text: "Fetching with \(name)", spinning: true, role: .body)
            }
        }
    }

    private var hasMenu: Bool {
        app.canSearch || !lines.isEmpty || app.getting.fetchWith != nil
    }

    /// ⋯: the fetches that aren't the button, Find on Soulseek, and the words.
    @ViewBuilder
    private var menu: some View {
        if hasAlbum, let name = songFetchWith, songJobID == nil {
            Button(action: fetchSong) {
                Label("Fetch this song with \(name)", systemImage: "square.and.arrow.down")
            }
        }
        if hasAlbum, let artist = song.artist, let album = song.album {
            FetchWithMenuItem(artist: artist, album: album, year: song.year, cover: song.cover, namesAlbum: true)
        }
        if app.canSearch {
            Button(action: find) { Label("Find on Soulseek", systemImage: "magnifyingglass") }
        }
        if !lines.isEmpty {
            Button(action: copy) { Label(copied ? "Copied" : "Copy words", systemImage: "doc.on.doc") }
        }
    }

    /// The downloader gets this song's own link (not its album's); the line under the button says
    /// where it is.
    private func fetchSong() {
        guard let deezerId = song.deezerId else { return }
        fetchingSong = true
        Task {
            defer { fetchingSong = false }
            if let job = await SongFetch.start(app, deezerId: deezerId, title: song.title, artist: song.artist) {
                withAnimation(.smooth) { songJobID = job.id }
            }
        }
    }

    private func find() {
        let artist = song.artist ?? ""
        let words = song.title.lowercased().contains(artist.lowercased()) || artist.isEmpty ? song.title : "\(artist) \(song.title)"
        finding = words
    }
}
