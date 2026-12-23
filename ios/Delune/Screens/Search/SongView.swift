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
            if !lines.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(action: copy) {
                        Image(systemName: copied ? "checkmark" : "doc.on.doc")
                    }
                    .accessibilityLabel(copied ? "Copied" : "Copy the words")
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { actions.bottomScrim() }
        .findDestination($finding)
        .task(id: song) { await load() }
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

    /// Get the album it's on, or look for the song itself: on Soulseek, or with the server's
    /// downloader, which gets the song's own link (not the album's).
    private var actions: some View {
        VStack(spacing: Spacing.xs) {
            // Get best copy, or Ask for it for people who may only ask.
            if let artist = song.artist, !artist.isEmpty, let album = song.album, !album.isEmpty {
                BestCopyButton(artist: artist, album: album, year: song.year, cover: song.cover)
            }
            HStack(alignment: .top, spacing: Spacing.xs) {
                if app.canSearch {
                    Button(action: find) {
                        Label("Find on Soulseek", systemImage: "magnifyingglass")
                            .font(.plex(.bodyMedium))
                            .foregroundStyle(.ink)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glass)
                }
                if let deezerId = song.deezerId {
                    FetchSongButton(deezerId: deezerId, title: song.title, artist: song.artist)
                }
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
    }

    private func find() {
        let artist = song.artist ?? ""
        let words = song.title.lowercased().contains(artist.lowercased()) || artist.isEmpty ? song.title : "\(artist) \(song.title)"
        finding = words
    }
}
