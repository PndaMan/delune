import SwiftUI

/// One diary album: the cover big, the album, the artist, when you logged it, then your stars.
/// With no album rating but some rated songs, the stars show faded at your song average with a
/// Keep button that sets it (never set by itself). Every song has its own stars. All of it is
/// your Navidrome rating, so every Navidrome app sees the same.
struct DiaryAlbumView: View {
    let albumID: String

    @Environment(AppModel.self) private var app
    @State private var album: DiaryAlbum?
    @State private var failure: APIError?
    @State private var editingNote = false
    @State private var logging = false
    @State private var demoOpened = false

    private var model: DiaryModel { DiaryModel.shared }
    private var entry: DiaryEntry? { album?.entry ?? model.entry(album: albumID) }

    var body: some View {
        ScrollView {
            if let album {
                VStack(spacing: 0) {
                    header(album)
                    songs(album)
                }
                .padding(.bottom, Spacing.section)
            } else if let failure {
                ErrorState(failure) { Task { await load() } }
                    .padding(.top, Spacing.section)
            } else {
                LoadingState().frame(maxWidth: .infinity).padding(.top, Spacing.section)
            }
        }
        .scrollIndicators(.hidden)
        .background { AlbumGlow(cover: album?.cover, artist: album?.artist, album: album?.album) }
        .nightSky()
        .detailPage(album?.album ?? "")
        .toolbar {
            if let entry {
                ToolbarItem(placement: .topBarTrailing) {
                    MoreMenu {
                        Button { editingNote = true } label: {
                            Label(entry.note?.isEmpty == false ? "Edit note" : "Add note", systemImage: "text.quote")
                        }
                    }
                }
            }
        }
        .task {
            await load()
            if !demoOpened, DemoMode.screen == .diaryNote, entry != nil {
                demoOpened = true
                editingNote = true
            }
        }
        // Pushed: the diary is in Profile's sheet, and nothing stacks a sheet on that.
        .navigationDestination(isPresented: $editingNote) {
            if let entry {
                DiaryNotePage(entry: entry) { saved in album?.entry = saved }
            }
        }
    }

    private func load() async {
        failure = nil
        do {
            let fresh = try await app.api { [albumID] in try await $0.diaryAlbum(albumID) }
            withAnimation(.smooth) { album = fresh }
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            if album == nil { failure = failed }
        }
    }

    // MARK: Header

    private func header(_ album: DiaryAlbum) -> some View {
        VStack(spacing: 0) {
            // The album itself, as everywhere else an album shows.
            NavigationLink(value: SearchRoute.album(AlbumHit(title: album.album, artist: album.artist ?? "",
                                                             year: album.year, cover: album.cover))) {
                VStack(spacing: 0) {
                    CoverArt.album(album.cover, artist: album.artist, album: album.album, size: 230, cornerRadius: Radius.xl)
                        .shadow(color: .black.opacity(0.5), radius: 26, y: 18)
                        .padding(.top, Spacing.xs)
                    Text(album.album)
                        .font(.plex(.title, weight: .bold))
                        .tracking(-0.4)
                        .foregroundStyle(.ink)
                        .multilineTextAlignment(.center)
                        .lineLimit(3)
                        .padding(.top, Spacing.l)
                }
            }
            .buttonStyle(.plain)
            if let artist = album.artist {
                Text(artist)
                    .font(.plex(.headline, weight: .regular))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .padding(.top, Spacing.xxs)
            }
            if let entry {
                Text("Logged \(entry.loggedDate.formatted(.dateTime.day().month(.abbreviated)))")
                    .font(.plex(.footnote, weight: .medium))
                    .foregroundStyle(.inkTertiary)
                    .padding(.top, Spacing.xxs)
            }

            AlbumStars(album: album, size: 30) { rating in rate(rating) }
                .padding(.top, Spacing.m)

            if !model.canRate {
                SignInAgainLine(text: "Can't reach your ratings")
                    .padding(.top, Spacing.s)
            }

            if let note = entry?.note, !note.isEmpty {
                // Tap the note to change it; a new one starts from the ⋯ menu.
                Button { editingNote = true } label: {
                    Text("\u{201C}\(note)\u{201D}")
                        .font(.plex(.body, weight: .italic))
                        .foregroundStyle(.inkSecondary)
                        .multilineTextAlignment(.center)
                }
                .buttonStyle(.plain)
                .accessibilityHint("Edit note")
                .padding(.top, Spacing.m)
            }

            if entry == nil {
                Button {
                    Task { await log(album) }
                } label: {
                    Label("Log", systemImage: "book")
                }
                .font(.plex(.detail, weight: .semibold))
                .buttonStyle(.glass)
                .disabled(logging)
                .padding(.top, Spacing.m)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
    }

    // MARK: Songs

    private func songs(_ album: DiaryAlbum) -> some View {
        VStack(spacing: 0) {
            Rectangle().fill(.hairline).frame(height: 1).padding(.leading, Spacing.page)
            ForEach(Array(album.songs.enumerated()), id: \.element.id) { index, song in
                HStack(spacing: Spacing.s) {
                    Text("\(song.track ?? index + 1)")
                        .font(.plex(.body))
                        .monospacedDigit()
                        .foregroundStyle(.inkTertiary)
                        .frame(width: 22, alignment: .trailing)
                    Text(song.title)
                        .font(.plex(.body))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Spacer(minLength: Spacing.xs)
                    Stars(value: song.rating ?? 0, size: 14, onRate: songRater(song))
                        .accessibilityLabel(song.title)
                        .accessibilityValue(song.rating.map { $0 == 1 ? "1 star" : "\($0) stars" } ?? "Not rated")
                }
                .padding(.vertical, Spacing.xxs)
                .frame(minHeight: 48)
                .padding(.horizontal, Spacing.page)
                .overlay(alignment: .bottom) {
                    Rectangle().fill(.hairline).frame(height: 1).padding(.leading, Spacing.page + 22 + Spacing.s)
                }
            }
        }
        .padding(.top, Spacing.xl)
    }

    // MARK: Actions

    private func songRater(_ song: DiarySong) -> ((Int) -> Void)? {
        guard model.canRate else { return nil }
        return { rating in rateSong(song, rating) }
    }

    private func rate(_ rating: Int) {
        guard let before = album else { return }
        album?.rating = rating
        album?.suggested = nil
        Task {
            if let fresh = await model.rateAlbum(before.id, rating: rating) {
                album = fresh
            } else {
                withAnimation(.smooth) { album = before }
            }
        }
    }

    private func rateSong(_ song: DiarySong, _ rating: Int) {
        guard let index = album?.songs.firstIndex(where: { $0.id == song.id }) else { return }
        let before = song.rating
        album?.songs[index].rating = rating
        Task {
            if await model.rateSong(song.id, rating: rating) {
                // The suggestion follows the song average while the album has no rating of its own.
                if album?.rating == nil { await load() }
            } else if let index = album?.songs.firstIndex(where: { $0.id == song.id }) {
                album?.songs[index].rating = before
            }
        }
    }

    private func log(_ album: DiaryAlbum) async {
        logging = true
        defer { logging = false }
        if let entry = await model.log(album.id) {
            withAnimation(.smooth) { self.album?.entry = entry }
        }
    }
}

/// Your album stars: tap one to rate. With only a suggestion, the stars show it faded and Keep
/// sets it in one tap. Read-only while delune can't reach your ratings.
struct AlbumStars: View {
    let album: DiaryAlbum
    var size: CGFloat = 30
    var rate: (Int) -> Void

    private var model: DiaryModel { DiaryModel.shared }

    var body: some View {
        let display = album.stars
        HStack(spacing: Spacing.s) {
            Stars(display, size: size, onRate: model.canRate ? rate : nil)
            if let keep = display.keep, model.canRate {
                Button("Keep") { rate(keep) }
                    .font(.plex(.body, weight: .semibold))
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                    .accessibilityLabel("Keep \(keep == 1 ? "1 star" : "\(keep) stars")")
            }
        }
        .animation(.smooth, value: display)
    }
}

/// A short note on a diary entry. Empty removes it.
struct DiaryNotePage: View {
    let entry: DiaryEntry
    var saved: (DiaryEntry) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var text: String
    @State private var working = false
    @FocusState private var focused: Bool

    static let limit = 280

    init(entry: DiaryEntry, saved: @escaping (DiaryEntry) -> Void) {
        self.entry = entry
        self.saved = saved
        _text = State(initialValue: entry.note ?? "")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            PageTitle("Note").padding(.horizontal, Spacing.page)
            TextField("", text: $text, axis: .vertical)
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .lineLimit(3...8)
                .focused($focused)
                .padding(.horizontal, Spacing.page)
                .onChange(of: text) { _, next in
                    if next.count > Self.limit { text = String(next.prefix(Self.limit)) }
                }
            StickyActionButton(title: "Save", isWorking: working) {
                Task { await save() }
            }
            .padding(.horizontal, Spacing.page)
            Spacer(minLength: 0)
        }
        .nightSky()
        .detailPage("Note")
        .onAppear { focused = true }
    }

    private func save() async {
        working = true
        defer { working = false }
        if let entry = await DiaryModel.shared.setNote(entry, note: text) {
            saved(entry)
            dismiss()
        }
    }
}
