import SwiftUI

/// On the page of an album the library has: your album stars (or the faded suggestion and Keep),
/// and Log when it isn't in your diary yet. Shows nothing until the server finds the album.
struct LibraryDiaryRow: View {
    let artist: String
    let album: String

    @Environment(AppModel.self) private var app
    @State private var found: DiaryAlbum?
    @State private var logging = false

    private var model: DiaryModel { DiaryModel.shared }

    var body: some View {
        // A stack, not a Group: an empty Group is no view at all, so its task would never start.
        VStack(spacing: 0) {
            if let found {
                HStack(spacing: Spacing.s) {
                    AlbumStars(album: found, size: 24) { rating in rate(rating) }
                    Spacer(minLength: 0)
                    if found.entry == nil {
                        Button {
                            Task { await log(found) }
                        } label: {
                            Label("Log", systemImage: "book")
                        }
                        .font(.plex(.detail, weight: .semibold))
                        .buttonStyle(.glass)
                        .disabled(logging)
                    }
                }
                .transition(.opacity)
            }
        }
        .animation(.smooth, value: found)
        .task(id: "\(artist)|\(album)") { await load() }
    }

    private func load() async {
        let (artist, album) = (artist, album)
        // 404 `not-in-library` (or an older server): nothing to show.
        found = try? await app.api { try await $0.diaryAlbum(artist: artist, album: album) }
    }

    private func rate(_ rating: Int) {
        guard let before = found else { return }
        found?.rating = rating
        found?.suggested = nil
        Task {
            if let fresh = await model.rateAlbum(before.id, rating: rating) {
                found = fresh
            } else {
                found = before
            }
        }
    }

    private func log(_ album: DiaryAlbum) async {
        logging = true
        defer { logging = false }
        if let entry = await model.log(album.id) { found?.entry = entry }
    }
}
