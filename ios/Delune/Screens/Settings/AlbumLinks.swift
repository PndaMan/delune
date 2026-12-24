#if canImport(SwiftUI)
    import SwiftUI
#endif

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

    /// Its page, pushed over where you are: Upgrades is in Downloads, the library's checks in Profile.
    @MainActor func open(in router: Router = .shared) { router.push(albumRoute) }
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

extension MusicRequest: AlbumRow {
    var rowArtist: String { artist ?? "" }
    var rowTitle: String { title }
}

extension UpgradeAlbum: AlbumRow {
    var rowArtist: String { artist }
    var rowTitle: String { title }
}

#if canImport(SwiftUI)
/// The cover and titles of a row, opening the album. Only this part is the link, so the row's
/// own buttons, menus and swipes keep working.
struct AlbumLink<Label: View>: View {
    var row: any AlbumRow
    @ViewBuilder var label: Label

    var body: some View {
        Button {
            row.open()
        } label: {
            label.contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(.isLink)
    }
}
#endif
