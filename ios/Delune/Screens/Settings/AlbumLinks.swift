import SwiftUI

/// A row about one album: tapping it opens that album's page, the one Search opens. The page goes
/// by artist and title, so an album that's in the library shows as such, and one that isn't opens
/// as a release to get.
protocol AlbumRow {
    var rowArtist: String { get }
    var rowTitle: String { get }
}

extension AlbumRow {
    var albumRoute: SearchRoute {
        .album(AlbumHit(title: rowTitle, artist: rowArtist, year: nil, cover: nil, trackCount: nil))
    }
}

extension HealthFinding: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { title }
}

extension TagFinding: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { album }
}

extension SplitFinding: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { album }
}

extension AlbumSize: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { album }
}

extension UnplayedAlbum: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { album }
}

extension UpgradeAlbum: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { title }
}

extension CheckFinding: AlbumRow {
    /// The tags' album when they agree, else the first folder's "<artist>/<album>".
    var rowArtist: String { albumArtist ?? folderParts.artist }
    var rowTitle: String { album ?? folderParts.album }

    private var folderParts: (artist: String, album: String) {
        let parts = (folders.first ?? "").split(separator: "/", maxSplits: 1).map(String.init)
        return (parts.first ?? "", parts.count > 1 ? parts[1] : parts.first ?? "")
    }
}

/// The cover and titles of a row, opening the album. Only this part is the link, so the row's
/// own buttons, menus and swipes keep working.
struct AlbumLink<Label: View>: View {
    var row: any AlbumRow
    @ViewBuilder var label: Label

    var body: some View {
        Button {
            SettingsNavigation.shared.path.append(row.albumRoute)
        } label: {
            label.contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(.isLink)
    }
}
