import SwiftUI

/// A pasted Spotify/Deezer playlist: pick songs and put them (or their whole albums) on the
/// wishlist, which finds and downloads them for review (web: playlist-import.tsx).
struct PlaylistImportView: View {
    let link: ResolvedLink

    @Environment(AppModel.self) private var app
    @State private var mode: Mode = .songs
    @State private var quality: MinQuality = .lossless
    @State private var auto = true
    @State private var skipped: Set<Int> = []
    @State private var working = false
    @State private var added: Int?
    @State private var problem: String?

    enum Mode: String, CaseIterable, Identifiable {
        case songs, albums
        var id: String { rawValue }
        var label: String { self == .songs ? "Songs" : "Whole albums" }
    }

    private var hasAlbums: Bool { link.tracks.contains { $0.album != nil } }
    private var requests: [WishlistRequest] {
        PlaylistImport.requests(
            tracks: link.tracks.enumerated().filter { !skipped.contains($0.offset) }.map(\.element),
            playlist: link.title, mode: mode == .albums ? .albums : .songs, auto: auto, quality: quality)
    }

    var body: some View {
        List {
            VStack(alignment: .leading, spacing: 6) {
                Text(link.title)
                    .font(.title.bold())
                Text(Format.plural(link.tracks.count, "song"))
                    .font(.headline)
                    .foregroundStyle(.secondary)
            }
            .listRowSeparator(.hidden)
            .padding(.vertical, 6)

            if link.tracks.isEmpty {
                ContentUnavailableView("This playlist is empty", systemImage: "music.note.list")
                    .listRowSeparator(.hidden)
            } else {
                Section {
                    if hasAlbums {
                        Picker("Add", selection: $mode) {
                            ForEach(Mode.allCases) { Text($0.label).tag($0) }
                        }
                        .pickerStyle(.segmented)
                    }
                    Picker("Quality", selection: $quality) {
                        ForEach(MinQuality.allCases) { Text($0.label).tag($0) }
                    }
                    Toggle("Download when found", isOn: $auto)
                }

                Section {
                    ForEach(Array(link.tracks.enumerated()), id: \.offset) { index, track in
                        Button {
                            if skipped.contains(index) { skipped.remove(index) } else { skipped.insert(index) }
                        } label: {
                            HStack(spacing: 14) {
                                Image(systemName: skipped.contains(index) ? "circle" : "checkmark.circle.fill")
                                    .font(.title3)
                                    .foregroundStyle(skipped.contains(index) ? Color.secondary : Color.accentColor)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(track.title).lineLimit(1)
                                    if let byline = [track.artist, track.album].compactMap({ $0 }).joined(separator: ", ").nilIfEmpty {
                                        Text(byline)
                                            .font(.subheadline)
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer()
                                Text(Format.trackTime(track.durationSecs))
                                    .font(.subheadline.monospacedDigit())
                                    .foregroundStyle(.secondary)
                            }
                            .contentShape(Rectangle())
                            .opacity(skipped.contains(index) ? 0.5 : 1)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .listStyle(.plain)
        .safeAreaInset(edge: .bottom) {
            if !link.tracks.isEmpty { addBar }
        }
    }

    private var addBar: some View {
        VStack(spacing: 6) {
            if let problem {
                Text(problem).font(.footnote).foregroundStyle(.red)
            }
            if let added {
                Button {
                    Router.shared.go(.wishlist)
                } label: {
                    Label(added == 0 ? "Already on the wishlist" : "Added \(Format.plural(added, "search", "searches"))",
                          systemImage: "checkmark")
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                }
                .buttonStyle(.bordered)
            } else {
                Button(action: add) {
                    Group {
                        if working {
                            ProgressView()
                        } else {
                            Text("Add \(Format.plural(requests.count, mode == .albums ? "album" : "song"))")
                        }
                    }
                    .font(.headline)
                    .frame(maxWidth: .infinity)
                    .frame(height: 50)
                }
                .buttonStyle(.borderedProminent)
                .disabled(working || requests.isEmpty)
            }
        }
        .buttonBorderShape(.roundedRectangle(radius: 14))
        .padding(.horizontal, 20)
        .padding(.vertical, 10)
        .background(.bar)
    }

    private func add() {
        working = true
        problem = nil
        let batch = requests
        Task {
            defer { working = false }
            do {
                added = try await app.wishlist.add(batch)
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

/// Pure: which wishlist searches a playlist becomes. Mirrors web/src/components/playlist-import.tsx.
enum PlaylistImport {
    enum Mode { case songs, albums }

    /// "Hey Jude (Remastered 2015)" → "Hey Jude": folder names rarely carry edition notes.
    static func clean(_ title: String) -> String {
        var text = title.replacingOccurrences(of: #"\s*[(\[][^)\]]*[)\]]"#, with: "", options: .regularExpression)
        text = text.replacingOccurrences(
            of: #"\s+-\s+.*(remaster|version|edit|mono|stereo|live).*$"#, with: "",
            options: [.regularExpression, .caseInsensitive])
        return text.trimmingCharacters(in: .whitespaces)
    }

    static func requests(
        tracks: [ResolvedTrack], playlist: String, mode: Mode, auto: Bool, quality: MinQuality
    ) -> [WishlistRequest] {
        var seen = Set<String>()
        var out: [WishlistRequest] = []
        for track in tracks {
            let artist = track.artist?.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
            if mode == .albums, let album = track.album {
                let query = "\(artist) \(clean(album))".trimmingCharacters(in: .whitespaces)
                guard seen.insert(query.lowercased()).inserted else { continue }
                out.append(WishlistRequest(query: query, track: nil, playlist: playlist, autoDownload: auto, minQuality: quality))
            } else {
                let title = clean(track.title)
                out.append(WishlistRequest(
                    query: "\(artist) \(title)".trimmingCharacters(in: .whitespaces), track: title,
                    playlist: playlist, autoDownload: auto, minQuality: quality))
            }
        }
        return out
    }
}

extension String {
    var nilIfEmpty: String? { isEmpty ? nil : self }
}
