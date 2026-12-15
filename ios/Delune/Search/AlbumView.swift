import SwiftUI

/// An album from Deezer's catalogue: what exists, not a file anyone shares yet.
/// "Get best copy" has delune find, download and check the best complete copy; "Find it" searches
/// Soulseek to pick one by hand (web: music-views.tsx AlbumBody).
struct AlbumView: View {
    let album: AlbumHit

    @Environment(AppModel.self) private var app
    @State private var info: AlbumInfo?
    @State private var loading = true

    private var title: String { info?.title ?? album.title }
    private var artist: String { info?.artist ?? album.artist }
    private var query: String { "\(artist) \(title)".trimmingCharacters(in: .whitespaces) }

    var body: some View {
        List {
            VStack(alignment: .leading, spacing: 14) {
                RemoteImage(address: info?.cover ?? album.cover, maxPixels: 1200, cornerRadius: 20)
                    .aspectRatio(1, contentMode: .fit)
                    .frame(maxWidth: .infinity)
                    .shadow(color: .black.opacity(0.35), radius: 24, y: 14)
                    .padding(.bottom, 6)
                Text(title)
                    .font(.title.bold())
                Text(artist)
                    .font(.title3)
                    .foregroundStyle(.secondary)
                if let facts = facts {
                    Text(facts)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                if info?.inLibrary?.inLibrary == true {
                    Label("In your library", systemImage: "checkmark.circle.fill")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.green)
                }
            }
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 8, leading: 20, bottom: 8, trailing: 20))

            VStack(spacing: 10) {
                if canGetBestCopy {
                    BestCopyButton(artist: artist, album: title, year: info?.year ?? album.year,
                                   cover: info?.cover ?? album.cover)
                    findButton.buttonStyle(.bordered)
                } else {
                    findButton.buttonStyle(.borderedProminent)
                }
            }
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 16, trailing: 20))

            if loading {
                ProgressView().frame(maxWidth: .infinity).listRowSeparator(.hidden)
            } else if let tracks = info?.tracks {
                ForEach(tracks, id: \.self) { track in
                    TrackRow(number: track.position, title: track.title, duration: track.durationSecs,
                             detail: track.artist != nil && track.artist != artist ? track.artist : nil)
                }
            }
        }
        .listStyle(.plain)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            let (artist, title) = (album.artist, album.title)
            info = try? await app.api { try await $0.album(artist: artist, title: title) }
            loading = false
        }
    }

    /// Not for albums already in the library, nor for people who can't download.
    private var canGetBestCopy: Bool {
        app.canHunt && info?.inLibrary?.inLibrary != true && !artist.isEmpty
    }

    private var findButton: some View {
        Button {
            Router.shared.search(query)
        } label: {
            Label("Find it", systemImage: "magnifyingglass")
                .font(.headline)
                .frame(maxWidth: .infinity)
                .frame(height: 50)
        }
        .buttonBorderShape(.roundedRectangle(radius: 14))
    }

    private var facts: String? {
        var parts: [String] = []
        if let year = info?.year ?? album.year { parts.append(String(year)) }
        if let count = info?.tracks.count ?? album.trackCount, count > 0 { parts.append(Format.plural(count, "track")) }
        let seconds = info?.tracks.compactMap(\.durationSecs).reduce(0, +) ?? 0
        if seconds > 0 { parts.append(Format.runtime(seconds)) }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }
}
