import SwiftUI

/// A playlist's cover: four of its albums' covers in a square, or the one when there are fewer.
struct PlaylistMosaic: View {
    var covers: [String]
    var size: CGFloat? = nil
    var cornerRadius: CGFloat? = nil

    private var radius: CGFloat { cornerRadius ?? ((size ?? .infinity) <= 64 ? Radius.lg : Radius.xl) }

    var body: some View {
        if covers.count < 4 {
            CoverArt(covers.first, size: size, cornerRadius: radius)
        } else {
            let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .frame(width: size, height: size)
                .overlay {
                    Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                        GridRow { tile(0); tile(1) }
                        GridRow { tile(2); tile(3) }
                    }
                }
                .clipShape(shape)
                .overlay(shape.strokeBorder(.hairline, lineWidth: 1))
                .accessibilityHidden(true)
        }
    }

    private func tile(_ index: Int) -> some View {
        Color.clear
            .aspectRatio(1, contentMode: .fit)
            .overlay { RemoteImage(address: covers[index], maxPixels: (size ?? 300) * 1.5, cornerRadius: 0) }
            .clipped()
    }
}

/// Profile's Playlists: the playlists you pasted and kept, newest first.
struct PlaylistsView: View {
    @Environment(AppModel.self) private var app

    private var model: PlaylistsModel { app.playlists }

    var body: some View {
        List {
            PageTitle("Playlists").titleRow()
            if model.loaded {
                if model.summaries.isEmpty {
                    EmptyState("No playlists yet", illumination: 0.1).titleRow()
                } else {
                    ForEach(model.summaries) { playlist in
                        NavigationLink(value: SettingsRoute.playlist(playlist.id)) {
                            PlaylistRow(playlist: playlist)
                        }
                        .flatListRow()
                    }
                }
            } else if let error = app.loadFailure(model.error) {
                ErrorState(message: error, retrying: { await model.refresh() }).titleRow()
            } else {
                LoadingState(inList: true).titleRow()
            }
            Color.clear.frame(height: Spacing.end).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Playlists")
        .refreshable { await model.refresh() }
        .task { await model.refresh() }
        .onAppear { model.listAppeared() }
        .onDisappear { model.listDisappeared() }
    }
}

/// Mosaic, name, songs, and how many are missing (only when some are).
struct PlaylistRow: View {
    let playlist: SavedPlaylistSummary

    var body: some View {
        // Two lines: the name, then its songs and, in the brand colour, how many are missing.
        HStack(spacing: Spacing.s) {
            PlaylistMosaic(covers: playlist.covers, size: CoverSize.row)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(playlist.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                facts
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
    }

    private var facts: Text {
        let songs = Format.plural(playlist.songs, "song")
        guard playlist.missing > 0 else { return Text(songs) }
        return Text("\(songs), \(Text("\(playlist.missing) missing").foregroundStyle(Color.warning))")
    }
}

#Preview {
    NavigationStack { PlaylistsView() }
        .environment(AppModel.shared)
        .environment(Router.shared)
}
