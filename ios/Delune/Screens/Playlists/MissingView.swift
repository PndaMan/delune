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
        case .notStarted, .freeFlac, .bandcamp: .brand
        case .review: .statusGood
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
    /// Albums (indexes) being asked for.
    var getting: Set<Int> = []
    var gettingAll = false
    /// The hunt whose copies to pick from.
    var openHunt: Hunt?
    var problem: String?

    private var app: AppModel { AppModel.shared }

    func get(_ playlistID: String, album: Int) {
        getting.insert(album)
        problem = nil
        Task {
            defer { getting.remove(album) }
            do { try await app.playlists.get(playlistID, albums: [album]) } catch { problem = APIError.message(error) }
        }
    }

    /// Everything "Get all" covers: not started and free FLAC, never Bandcamp or a lossy copy.
    func getAll(_ playlist: SavedPlaylist) {
        gettingAll = true
        problem = nil
        let id = playlist.id
        Task {
            defer { gettingAll = false }
            do { try await app.playlists.get(id, albums: []) } catch { problem = APIError.message(error) }
        }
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
}

/// A missing album: what's happening about it, and the one thing to do, if any.
struct MissingAlbumRow: View {
    let playlistID: String
    let index: Int
    let album: SavedAlbum
    let actions: MissingActions
    var readOnly = false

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
        HStack(spacing: 14) {
            CoverArt.album(
                album.cover, artist: album.artist, album: album.album, size: CoverSize.row,
                progress: state == .downloading ? Double(album.progress ?? 0) / 100 : nil)
            VStack(alignment: .leading, spacing: 3) {
                Text(album.album)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(album.artist)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                if let status {
                    StatusLine(text: status.text, systemImage: status.symbol, color: status.color,
                               spinning: state == .looking, lineLimit: 1)
                        .padding(.top, 1)
                }
            }
            Spacer(minLength: Spacing.xs)
            if chevron {
                Image(systemName: "chevron.right")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
            } else if !readOnly {
                action
            }
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
    }

    private var status: (text: String, symbol: String?, color: Color)? {
        switch state {
        case .notStarted, .unknown: return nil
        case .freeFlac: return ("Free FLAC", "building.columns", Color.statusGood)
        case .bandcamp: return ("Free on Bandcamp", nil, Color.statusGood)
        case .looking: return ("Looking for FLAC", nil, Color.inkSecondary)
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
                Group {
                    if actions.getting.contains(index) { ProgressView().tint(.onBrand) } else { Text("Get") }
                }
                .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .controlSize(.small)
            .disabled(actions.getting.contains(index) || actions.gettingAll)
        case .bandcamp:
            if let url = album.freeUrl.flatMap({ URL(string: $0) }) {
                Link(destination: url) {
                    Label("Open", systemImage: "arrow.up.right")
                        .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
                }
                .buttonStyle(.glass)
                .controlSize(.small)
            }
        case .noFlac, .noFullCopy:
            Button(state == .noFlac ? "Get anyway" : "Pick") { actions.pick(huntID: album.huntId) }
                .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(album.huntId == nil)
        default:
            EmptyView()
        }
    }
}

/// A song no album was found for.
struct MissingSongRow: View {
    let song: SavedSong

    var body: some View {
        FlatRow(song.title, detail: song.artist, note: "Not found", noteStyle: .inkTertiary) {
            CoverArt(nil, size: CoverSize.row)
        }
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
/// open on Bandcamp), On the way, and Unavailable (pick a copy, or nothing found). Nothing
/// downloads without a tap.
struct MissingView: View {
    let id: String

    @Environment(AppModel.self) private var app
    @State private var actions = MissingActions()

    private var playlist: SavedPlaylist? { app.playlists.playlists[id] }
    private var readOnly: Bool { playlist.map { $0.owner != app.me?.username } ?? true }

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
            if let problem = actions.problem {
                Text(problem).font(.plex(.detail)).foregroundStyle(.danger).titleRow()
            }
            if let playlist {
                let groups = playlist.missingGroups()
                if groups.isEmpty {
                    EmptyState("Nothing missing", illumination: 1).titleRow()
                }
                ForEach(groups) { section in
                    Section {
                        MissingRows(playlist: playlist, items: section.items, actions: actions, readOnly: readOnly)
                    } header: {
                        header(section.group, playlist)
                    }
                }
            } else if let error = app.loadFailure(app.playlists.errors[id]) {
                ErrorState(error) { Task { await app.playlists.refresh(id) } }.titleRow()
            } else {
                LoadingState().titleRow()
            }
            Color.clear.frame(height: Spacing.xxl).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Missing")
        .refreshable { await app.playlists.refresh(id) }
        .task { await app.playlists.refresh(id) }
        .onAppear { app.playlists.appeared(id) }
        .onDisappear { app.playlists.disappeared(id) }
        .glassSheet(item: $actions.openHunt, detents: [.medium, .large]) { hunt in
            HuntDetailView(huntID: hunt.id, fallback: hunt)
        }
    }

    private func header(_ group: MissingGroup, _ playlist: SavedPlaylist) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(group.title)
                .plexStyle(.section)
                .foregroundStyle(.ink)
                .textCase(nil)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            if group == .available, !readOnly, !playlist.getAllAlbums.isEmpty {
                Button { actions.getAll(playlist) } label: {
                    Group {
                        if actions.gettingAll { ProgressView() } else { Text("Get all") }
                    }
                    .font(.plex(.bodyMedium))
                }
                .buttonStyle(.borderless)
                .foregroundStyle(.brand)
                .disabled(actions.gettingAll)
            }
        }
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
