import SwiftUI

enum SearchRoute: Hashable {
    case release(Candidate)
    case album(AlbumHit)
}

struct SearchView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var model = SearchModel()
    @State private var path: [SearchRoute] = []
    @Namespace private var zoom

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $path) {
            content
                .navigationTitle("Search")
                .searchable(
                    text: $model.text,
                    placement: .navigationBarDrawer(displayMode: .always),
                    prompt: "Artist, album or link"
                )
                .onSubmit(of: .search) { model.submit(model.text) }
                .toolbar { toolbar }
                .navigationDestination(for: SearchRoute.self) { route in
                    switch route {
                    case .release(let candidate):
                        ReleaseView(candidate: candidate, context: model.searchedFor ?? model.query)
                            .zoomDestination(id: candidate.id, in: zoom)
                    case .album(let album):
                        AlbumView(album: album)
                            .zoomDestination(id: album.id, in: zoom)
                    }
                }
        }
        .onChange(of: router.pendingSearch) { _, query in
            guard let query else { return }
            router.pendingSearch = nil
            path = []
            model.submit(query)
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Button { router.showingSettings = true } label: {
                Image(systemName: "person.crop.circle")
            }
            .accessibilityLabel("Settings")
        }
        if !model.candidates.isEmpty {
            ToolbarItem(placement: .topBarLeading) {
                Menu {
                    @Bindable var model = model
                    Picker("Sort", selection: $model.sort) {
                        ForEach(SearchModel.Sort.allCases) { Text($0.label).tag($0) }
                    }
                    Toggle("Lossless only", isOn: $model.losslessOnly)
                } label: {
                    Image(systemName: "line.3.horizontal.decrease.circle")
                }
            }
        }
    }

    @ViewBuilder
    private var content: some View {
        if model.status == .idle {
            IdleSearch()
        } else if let link = model.resolved, link.isPlaylist {
            PlaylistImportView(link: link, url: model.query ?? model.text)
        } else {
            results
        }
    }

    private var results: some View {
        List {
            if let link = model.resolved {
                ResolvedHeader(link: link, query: model.query)
                    .listRowSeparator(.hidden)
                // A pasted album link: the same best-copy hunt as a catalogue album.
                if link.kind == "album", let artist = link.artist {
                    BestCopyButton(artist: artist, album: link.album ?? link.title, year: link.year)
                        .listRowSeparator(.hidden)
                        .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 12, trailing: 20))
                }
            }

            if !model.albums.isEmpty {
                Section {
                    AlbumStrip(albums: model.albums, zoom: zoom) { path.append(.album($0)) }
                        .listRowInsets(EdgeInsets())
                        .listRowSeparator(.hidden)
                } header: {
                    SectionTitle("Albums")
                }
            }

            Section {
                if model.status == .failed {
                    failure
                } else if model.status == .done && model.candidates.isEmpty {
                    nothingFound
                } else if model.visible.isEmpty && model.status == .running {
                    HStack(spacing: 12) {
                        ProgressView()
                        Text(model.resolved == nil && SearchModel.looksLikeLink(model.query ?? "")
                            ? "Reading that link" : "Asking the network")
                            .foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 24)
                    .frame(maxWidth: .infinity)
                    .listRowSeparator(.hidden)
                } else {
                    ForEach(model.visible) { candidate in
                        Button { path.append(.release(candidate)) } label: {
                            CandidateRow(candidate: candidate, context: model.searchedFor ?? model.query, zoom: zoom)
                        }
                        .buttonStyle(.plain)
                    }
                }
            } header: {
                if !model.visible.isEmpty {
                    HStack(alignment: .firstTextBaseline) {
                        SectionTitle("On Soulseek")
                        Spacer()
                        if model.status == .running { ProgressView().controlSize(.small) }
                        Text("\(model.visible.count)")
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        .listStyle(.plain)
        .animation(.default, value: model.visible.count)
    }

    private var failure: some View {
        ContentUnavailableView {
            Label(model.errorCode == "search-excluded" ? "Soulseek won't search for this" : "The search didn't go through",
                  systemImage: "exclamationmark.triangle")
        } description: {
            Text(model.error ?? "")
        } actions: {
            if model.errorCode != "search-excluded" {
                Button("Try again") { model.submit(model.query ?? model.text) }
            }
        }
        .listRowSeparator(.hidden)
    }

    private var nothingFound: some View {
        ContentUnavailableView {
            Label("Nobody's sharing this right now", systemImage: "moon.zzz")
        } actions: {
            KeepLookingButton(query: model.searchedFor ?? model.query ?? "")
        }
        .listRowSeparator(.hidden)
    }
}

/// Before anything is typed: a calm, empty canvas.
private struct IdleSearch: View {
    var body: some View {
        VStack {
            Spacer()
            Image(systemName: "moon.stars")
                .font(.system(size: 56, weight: .light))
                .foregroundStyle(.tint.opacity(0.6))
            Spacer()
            Spacer()
        }
        .frame(maxWidth: .infinity)
    }
}

/// "Keep looking for it": the wishlist searches until someone shares a good copy.
struct KeepLookingButton: View {
    let query: String
    @Environment(AppModel.self) private var app
    @State private var state: Phase = .idle

    enum Phase { case idle, working, added, failed(String) }

    var body: some View {
        if app.me?.permissions.download ?? true, !query.isEmpty {
            switch state {
            case .added:
                Button("See the wishlist") { Router.shared.go(.wishlist) }
            case .failed(let message):
                Text(message).foregroundStyle(.red)
            default:
                Button {
                    state = .working
                    Task {
                        do {
                            try await app.wishlist.add(query: query)
                            state = .added
                        } catch {
                            state = .failed(APIError.from(error).localizedDescription)
                        }
                    }
                } label: {
                    if case .working = state { ProgressView() } else { Text("Keep looking for it") }
                }
                .buttonStyle(.borderedProminent)
            }
        }
    }
}

private struct ResolvedHeader: View {
    let link: ResolvedLink
    let query: String?

    var body: some View {
        HStack(spacing: 16) {
            FolderArtwork(artist: link.artist, album: link.album ?? link.title, context: query, large: true, cornerRadius: 14)
                .frame(width: 96, height: 96)
            VStack(alignment: .leading, spacing: 4) {
                Text(link.title)
                    .font(.title2.bold())
                    .lineLimit(3)
                if let artist = link.artist {
                    Text(artist).font(.headline).foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 8)
    }
}

/// Deezer's albums: big covers, sideways.
private struct AlbumStrip: View {
    let albums: [AlbumHit]
    let zoom: Namespace.ID
    let open: (AlbumHit) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: 14) {
                ForEach(albums) { album in
                    Button { open(album) } label: {
                        VStack(alignment: .leading, spacing: 6) {
                            RemoteImage(address: album.cover, maxPixels: 500, cornerRadius: 12)
                                .frame(width: 150, height: 150)
                                .zoomSource(id: album.id, in: zoom)
                                .shadow(color: .black.opacity(0.25), radius: 10, y: 6)
                            Text(album.title)
                                .font(.subheadline.weight(.semibold))
                                .lineLimit(1)
                            Text(album.artist)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        .frame(width: 150)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 4)
        }
    }
}

/// One person's folder: art, what it is, and how good a copy it is.
struct CandidateRow: View {
    let candidate: Candidate
    let context: String?
    let zoom: Namespace.ID

    var body: some View {
        HStack(spacing: 14) {
            FolderArtwork(artist: candidate.parent, album: candidate.title, context: context, cornerRadius: 10)
                .frame(width: 64, height: 64)
                .zoomSource(id: candidate.id, in: zoom)
            VStack(alignment: .leading, spacing: 3) {
                Text(candidate.title)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                if let parent = candidate.parent {
                    Text(parent)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                HStack(spacing: 8) {
                    Text(candidate.qualityText)
                        .foregroundStyle(candidate.tier.color)
                        .fontWeight(.medium)
                    Text(Format.plural(candidate.audioFiles, "track"))
                        .foregroundStyle(.secondary)
                    if candidate.mixedQuality {
                        Text("Mixed").foregroundStyle(.orange)
                    }
                }
                .font(.footnote)
            }
            Spacer(minLength: 8)
            VStack(alignment: .trailing, spacing: 3) {
                Image(systemName: candidate.freeSlot ? "bolt.fill" : "hourglass")
                    .font(.footnote)
                    .foregroundStyle(candidate.freeSlot ? Color.accentColor : .secondary)
                    .accessibilityLabel(candidate.freeSlot ? "Ready to send" : "Has a queue")
                Text(candidate.username)
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .frame(maxWidth: 90, alignment: .trailing)
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }
}
