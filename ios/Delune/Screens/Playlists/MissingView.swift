import Observation
import SwiftUI

extension MissingState {
    /// The small mark by a missing song in the playlist.
    var symbol: String {
        switch self {
        case .notStarted, .freeFlac, .bandcamp: "arrow.down.circle"
        case .looking: "magnifyingglass"
        case .downloading: "arrow.down.circle.dotted"
        case .review: "tray"
        case .noFlac, .noFullCopy: "hand.point.up.left"
        case .notFound, .unknown: "questionmark.circle"
        }
    }

    var tint: Color {
        switch self {
        // Ready to get is green, as on the web; the accent is for Get.
        case .notStarted, .freeFlac, .bandcamp, .review: .statusGood
        case .noFlac, .noFullCopy: .statusWait
        case .looking, .downloading, .notFound, .unknown: .inkTertiary
        }
    }
}

/// Get, Get all, pick and Review from a saved playlist's missing albums. One per screen, which
/// also shows the hunt's sheet (`openHunt`).
@MainActor
@Observable
final class MissingActions {
    /// The hunt whose copies to pick from.
    var openHunt: Hunt?
    var problem: String?

    private var app: AppModel { AppModel.shared }

    /// Shows as looking at once; a refusal puts it back, with the reason under the title.
    func get(_ playlistID: String, album: Int) {
        problem = nil
        Task { try? await app.playlists.get(playlistID, albums: [album]) }
    }

    /// Everything "Get all" covers: not started and free FLAC, never Bandcamp or a lossy copy.
    func getAll(_ playlist: SavedPlaylist) {
        problem = nil
        let id = playlist.id
        Task { try? await app.playlists.get(id, albums: []) }
    }

    /// The hunt's own sheet, with its copies to pick from.
    func pick(huntID: String?) {
        guard let huntID else { return }
        problem = nil
        Task {
            if app.hunts.hunt(id: huntID) == nil { await app.hunts.refresh() }
            if let hunt = app.hunts.hunt(id: huntID) {
                openHunt = hunt
            } else {
                problem = "That album's search has ended."
            }
        }
    }

    func review(huntID: String?) {
        if let jobID = huntID.flatMap({ app.hunts.hunt(id: $0)?.downloadId }) {
            Router.shared.openReview(jobID)
        } else {
            Router.shared.go(.review)
        }
    }

    // MARK: Looking again

    /// The album's hunt, when this phone has it.
    func hunt(_ album: SavedAlbum) -> Hunt? { album.huntId.flatMap { app.hunts.hunt(id: $0) } }

    /// "Fetch with <downloader>" can go for it: the settings permission, a downloader that's ready,
    /// and a hunt waiting with nothing on its way (again after a miss: the server allows that by hand).
    func canFetch(_ album: SavedAlbum) -> Bool {
        app.getting.fetchWith != nil && hunt(album).map { GetAbilities.canFetch($0) } == true
    }

    /// Search Soulseek again: search and download, and a hunt with nothing under way.
    func canSearchAgain(_ album: SavedAlbum) -> Bool {
        Hunt.mayPickCopies(app.me) && hunt(album)?.canRetry == true
    }

    /// The server's downloader gets the album now, through its hunt: the row says where it is.
    func fetchWith(_ album: SavedAlbum) {
        guard canFetch(album), let hunt = hunt(album) else { return }
        problem = nil
        app.hunts.fetchWith(artist: hunt.artist, album: hunt.album, year: hunt.year, cover: hunt.cover)
    }

    func searchAgain(_ album: SavedAlbum) {
        guard canSearchAgain(album), let hunt = hunt(album) else { return }
        problem = nil
        Task { try? await app.hunts.retry(hunt) }
    }

    /// Search Soulseek by hand, to pick a copy yourself.
    func find(_ album: SavedAlbum) {
        Router.shared.search("\(album.artist) \(album.album)")
    }

    /// Every album here the downloader can still go for; each refusal (today's limit) stays on its row.
    func fetchAll(_ albums: [SavedAlbum]) {
        for album in albums { fetchWith(album) }
    }

    func searchAllAgain(_ albums: [SavedAlbum]) {
        for album in albums { searchAgain(album) }
    }
}

/// A missing album: what's happening about it, and the one thing to do, if any.
struct MissingAlbumRow: View {
    let playlistID: String
    let index: Int
    let album: SavedAlbum
    let actions: MissingActions
    var readOnly = false

    @Environment(AppModel.self) private var app

    private var state: MissingState { album.state ?? .notStarted }

    var body: some View {
        if state == .review {
            Button { actions.review(huntID: album.huntId) } label: {
                row(chevron: true)
            }
            .buttonStyle(.plain)
        } else {
            row(chevron: false)
        }
    }

    private func row(chevron: Bool) -> some View {
        HStack(spacing: Spacing.s) {
            CoverArt.album(
                album.cover, artist: album.artist, album: album.album, size: CoverSize.row,
                progress: state == .downloading ? Double(album.progress ?? 0) / 100 : nil)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(album.album)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                // The artist, then where the album has got to in its colour: two lines, as on the web.
                detailLine
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                // Why the last look missed, in plain words.
                if let reason {
                    ReasonLine(reason: reason)
                }
            }
            Spacer(minLength: Spacing.xs)
            if chevron {
                Image(systemName: "chevron.right")
                    .font(.glyph(.footnote, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
            } else if !readOnly {
                action
                if lookAgain {
                    RowMoreMenu(subject: album.album) { lookAgainItems }
                }
            }
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
        .contextMenu {
            if !readOnly, lookAgain { lookAgainItems }
        }
    }

    private var unavailable: Bool { state.group == .unavailable }

    /// The hunt's own reason in plain words, for an album nobody has a copy of yet. Only when it
    /// differs from the page's: a reason every row shares is said once, at the top.
    private var reason: String? {
        guard unavailable, let hunt = actions.hunt(album) else { return nil }
        let line = hunt.reason.flatMap { PlainReason.line($0, downloader: hunt.fallbackMissed) } ?? hunt.plainMissed
        guard let line else { return nil }
        let shared = [app.playlists.reason(playlistID), actions.problem].compactMap { $0 }.compactMap { PlainReason.line($0) ?? $0 }
        return shared.contains { $0.caseInsensitiveCompare(line) == .orderedSame } ? nil : line
    }

    /// Look again: with the downloader, on Soulseek, or by hand. Only what this person may do.
    private var lookAgain: Bool {
        unavailable && (actions.canFetch(album) || actions.canSearchAgain(album) || app.canSearch)
    }

    @ViewBuilder
    private var lookAgainItems: some View {
        if actions.canFetch(album), let name = app.getting.fetchWith {
            Button { actions.fetchWith(album) } label: {
                Label("Fetch with \(name)", systemImage: "square.and.arrow.down")
            }
        }
        if actions.canSearchAgain(album) {
            Button { actions.searchAgain(album) } label: {
                Label("Search again", systemImage: "arrow.clockwise")
            }
        }
        if app.canSearch {
            Button { actions.find(album) } label: {
                Label("Find on Soulseek", systemImage: "magnifyingglass")
            }
        }
    }

    private var detailLine: Text {
        guard let status else { return Text(album.artist) }
        let mark = status.symbol.map { Text("\(Image(systemName: $0)) ") } ?? Text("")
        return Text("\(album.artist), \(Text("\(mark)\(status.text)").foregroundStyle(status.color))")
    }

    private var status: (text: String, symbol: String?, color: Color)? {
        switch state {
        case .notStarted, .unknown: return nil
        case .freeFlac: return ("Free FLAC", "building.columns", Color.statusGood)
        case .bandcamp: return ("Free on Bandcamp", nil, Color.statusGood)
        case .looking: return ("Looking for FLAC", "magnifyingglass", Color.inkSecondary)
        case .downloading: return ("\(album.progress ?? 0)%", nil, Color.inkSecondary)
        case .review: return ("In Review", "tray", Color.statusGood)
        case .noFlac: return ("No FLAC", nil, Color.statusWait)
        case .noFullCopy: return ("No full copy", nil, Color.statusWait)
        case .notFound: return ("Not found", nil, Color.inkTertiary)
        }
    }

    @ViewBuilder
    private var action: some View {
        switch state {
        case .notStarted, .freeFlac:
            Button { actions.get(playlistID, album: index) } label: {
                Text("Get")
                    .font(.plex(.body, weight: .semibold))
            }
            // Get all is the screen's one filled button; a row's Get is glass.
            .buttonStyle(.glass)
            .tint(.brand)
            .controlSize(.small)
        case .bandcamp:
            if let url = album.freeUrl.flatMap({ URL(string: $0) }) {
                Link(destination: url) {
                    Label("Open", systemImage: "arrow.up.right")
                        .font(.plex(.body, weight: .semibold))
                }
                .buttonStyle(.glass)
                .controlSize(.small)
            }
        case .noFlac, .noFullCopy:
            Button(state == .noFlac ? "Get anyway" : "Pick") { actions.pick(huntID: album.huntId) }
                .font(.plex(.body, weight: .semibold))
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(album.huntId == nil)
        default:
            EmptyView()
        }
    }
}

/// A song no album was found for: it opens Search for it, to look by hand (Apple Music's
/// "Show in Search" for a song it can't play).
struct MissingSongRow: View {
    let song: SavedSong

    var body: some View {
        UnmatchedSongRow(title: song.title, artist: song.artist)
    }
}

/// A playlist's song with no album: its title and artist, opening Search for both.
struct UnmatchedSongRow: View {
    let title: String
    let artist: String?

    var body: some View {
        Button {
            Router.shared.search([artist, title].compactMap { $0 }.joined(separator: " "))
        } label: {
            HStack(spacing: Spacing.s) {
                CoverArt(nil, size: CoverSize.row)
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(title)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Text(artist.map { "\($0), not found" } ?? "Not found")
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: Spacing.xs)
                Image(systemName: "magnifyingglass")
                    .font(.glyph(.footnote, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
            }
            .padding(.vertical, Spacing.xs)
            .contentShape(Rectangle())
        }
        .buttonStyle(.row)
        .accessibilityHint("Searches for it")
    }
}

/// The rows for one section of what's missing, in a list.
struct MissingRows: View {
    let playlist: SavedPlaylist
    let items: [MissingItem]
    let actions: MissingActions
    var readOnly = false

    var body: some View {
        ForEach(items) { item in
            Group {
                switch item {
                case .album(let index, let album):
                    MissingAlbumRow(playlistID: playlist.id, index: index, album: album, actions: actions, readOnly: readOnly)
                case .song(_, let song):
                    MissingSongRow(song: song)
                }
            }
            .flatListRow()
        }
    }
}

/// A saved playlist's missing songs, by album, grouped by what can be done: Available (Get, or
/// open on Bandcamp), On the way, and Unavailable (pick a copy, look again, or find by hand). Apple
/// Music's playlist page: the title, one line of counts, then the two actions side by side (Get all,
/// and Search again for everything unavailable), then flat rows. Nothing downloads without a tap.
struct MissingView: View {
    let id: String

    @Environment(AppModel.self) private var app
    @State private var actions = MissingActions()
    /// An album opened from a hunt's sheet, pushed in this stack (Search's or Profile's).
    @State private var album: AlbumHit?

    private var playlist: SavedPlaylist? { app.playlists.playlists[id] }
    private var readOnly: Bool { playlist.map { $0.owner != app.me?.username } ?? true }
    /// Get, Get all and Pick need hunting; someone who may only ask sees where each album is.
    private var getsMissing: Bool { !readOnly && app.canHunt }

    var body: some View {
        List {
            PageTitle("Missing") {
                if let playlist, playlist.missing > 0 {
                    ShareLink(item: playlist.missingList) {
                        Image(systemName: "square.and.arrow.up")
                    }
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .accessibilityLabel("Share missing list")
                }
            }
            .titleRow()
            if let playlist, playlist.missing > 0 {
                Text(counts(playlist))
                    .font(.plex(.body))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .titleRow()
                if !readOnly { actionRow(playlist).titleRow() }
            }
            if let reason = app.playlists.reason(id) {
                ReasonLine(reason: reason).titleRow()
            } else if let problem = actions.problem {
                ReasonLine(reason: problem).titleRow()
            }
            if let playlist {
                let groups = playlist.missingGroups()
                if groups.isEmpty {
                    EmptyState("Nothing missing", illumination: 1).titleRow()
                }
                ForEach(groups) { section in
                    Section {
                        MissingRows(playlist: playlist, items: section.items, actions: actions, readOnly: !getsMissing)
                    } header: {
                        header(section.group)
                    }
                }
            } else if let error = app.loadFailure(app.playlists.errors[id]) {
                ErrorState(message: error, retrying: { await app.playlists.refresh(id) }).titleRow()
            } else {
                LoadingState(inList: true).titleRow()
            }
            Color.clear.frame(height: Spacing.end).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Missing")
        .refreshable { await refresh() }
        .task { await refresh() }
        .onAppear { app.playlists.appeared(id) }
        .onDisappear { app.playlists.disappeared(id) }
        .navigationDestination(item: $album) { SearchDestination(route: .album($0)) }
        // Pushes here inside Profile's sheet, the one hunt sheet elsewhere.
        .huntSheet($actions.openHunt) { album = $0 }
    }

    /// The playlist and the hunts its rows look again through, at once.
    private func refresh() async {
        let hunts = Task { await app.hunts.refresh() }
        await app.playlists.refresh(id)
        await hunts.value
    }

    /// "8 songs on 6 albums": the one fact the rows don't add up to at a glance.
    private func counts(_ playlist: SavedPlaylist) -> String {
        let albums = playlist.albums.filter { $0.missing > 0 }.count
        let songs = Format.plural(playlist.missing, "song")
        return albums > 0 ? "\(songs) on \(Format.plural(albums, "album"))" : songs
    }

    /// The unavailable albums, for Search again.
    private func unavailable(_ playlist: SavedPlaylist) -> [SavedAlbum] {
        playlist.albums.filter { $0.missing > 0 && ($0.state ?? .notStarted).group == .unavailable }
    }

    /// Get all and Search again side by side, as Apple Music puts Play and Shuffle; either can be
    /// missing, and the other then takes the whole width.
    @ViewBuilder
    private func actionRow(_ playlist: SavedPlaylist) -> some View {
        let getAll = getsMissing && !playlist.getAllAlbums.isEmpty
        let again = unavailable(playlist)
        let fetchable = again.filter { actions.canFetch($0) }
        let searchable = again.filter { actions.canSearchAgain($0) }
        if getAll || !fetchable.isEmpty || !searchable.isEmpty {
            HStack(spacing: Spacing.xs) {
                if getAll {
                    Button { actions.getAll(playlist) } label: {
                        Label("Get all", systemImage: "arrow.down.to.line")
                            .font(.plex(.rowTitle, weight: .semibold))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                    .controlSize(.large)
                }
                if !fetchable.isEmpty || !searchable.isEmpty {
                    Menu {
                        if !fetchable.isEmpty, let name = app.getting.fetchWith {
                            Button { actions.fetchAll(fetchable) } label: {
                                Label("With \(name)", systemImage: "square.and.arrow.down")
                            }
                        }
                        if !searchable.isEmpty {
                            Button { actions.searchAllAgain(searchable) } label: {
                                Label("On Soulseek", systemImage: "magnifyingglass")
                            }
                        }
                    } label: {
                        Label("Search again", systemImage: "arrow.clockwise")
                            .font(.plex(.rowTitle, weight: .semibold))
                            .foregroundStyle(.ink)
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glass)
                    .controlSize(.large)
                }
            }
            .padding(.top, Spacing.s)
        }
    }

    private func header(_ group: MissingGroup) -> some View {
        Text(group.title)
            .plexStyle(.section)
            .foregroundStyle(.ink)
            .textCase(nil)
            .accessibilityAddTraits(.isHeader)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, Spacing.xl)
            .padding(.bottom, Spacing.xxs)
            .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
    }
}

#Preview {
    NavigationStack { MissingView(id: DemoFixtures.savedPlaylistID) }
        .environment(AppModel.shared)
        .environment(Router.shared)
}
