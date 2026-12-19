import Observation
import SwiftUI

/// One shelf on Explore: its title (opens the page that keeps going) and its first albums.
struct ExploreShelfSection: View {
    let shelf: ExploreShelf
    @State private var navigation = ExploreNavigation.shared

    var body: some View {
        SectionHeader(shelf.title) {
            navigation.path.append(ExploreRoute.shelf(shelf.id, shelf.title))
        }
        .padding(.horizontal, Spacing.page)
        Shelf {
            ForEach(shelf.items) { item in
                ShelfCard(item: item, width: 150)
                    .scrollTransition(.interactive, axis: .horizontal) { content, phase in
                        content
                            .scaleEffect(phase.isIdentity ? 1 : 0.93)
                            .opacity(phase.isIdentity ? 1 : 0.75)
                    }
            }
        }
    }
}

/// An album on a shelf, cover first. One the library has plays in Navidrome; one it doesn't gets
/// Get best copy. Long-press for the rest.
struct ShelfCard: View {
    let item: ShelfItem
    var width: CGFloat?

    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL

    private var model: ExploreModel { ExploreModel.shared }
    private var link: URL? { item.navidromeLink.flatMap(URL.init(string:)) }

    var body: some View {
        Group {
            if item.inLibrary {
                VStack(alignment: .leading, spacing: 0) {
                    NavigationLink(value: SearchRoute.album(AlbumHit(title: item.album, artist: item.artist,
                                                                     year: item.year, cover: item.cover))) {
                        cover
                    }
                    .buttonStyle(.plain)
                    if let link {
                        Button { openURL(link) } label: {
                            HStack(spacing: 6) {
                                Image(systemName: "play.fill").font(.system(size: 12, weight: .bold))
                                Text("Play").lineLimit(1)
                            }
                            .font(.plex(size: 13.5, weight: .semibold, relativeTo: .subheadline))
                            .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.regular)
                        .padding(.top, Spacing.xs)
                    }
                }
                .frame(width: width, alignment: .leading)
            } else {
                PickCard(pick: item.pick, width: width)
            }
        }
        .contextMenu {
            if let link {
                Button { openURL(link) } label: { Label("Play in Navidrome", systemImage: "play.fill") }
            }
            if !item.inLibrary, app.canHunt || app.canRequest {
                Button {
                    Task { await model.get(item.pick) }
                } label: {
                    Label(app.canHunt ? "Get best copy" : "Ask for it",
                          systemImage: app.canHunt ? "arrow.down.to.line" : "hand.raised")
                }
            }
            if !item.inLibrary {
                Button {
                    Task { await model.dismiss(item.pick) }
                } label: {
                    Label("Not for me", systemImage: "hand.thumbsdown")
                }
            }
        } preview: {
            CoverArt.album(item.cover, artist: item.artist, album: item.album, size: 260, cornerRadius: Radius.xl)
        }
    }

    private var cover: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.album(item.cover, artist: item.artist, album: item.album, size: width, cornerRadius: Radius.xl,
                           state: app.coverState(artist: item.artist, album: item.album, inLibrary: true))
                .shadow(color: .black.opacity(0.35), radius: 14, y: 8)
            Text(item.album)
                .font(.plex(size: 14.5, weight: .medium, relativeTo: .subheadline))
                .foregroundStyle(.ink)
                .lineLimit(1)
                .padding(.top, Spacing.xs)
            Text(item.by ?? item.artist)
                .font(.plex(size: 12.5, weight: .regular, relativeTo: .footnote))
                .foregroundStyle(item.by == nil ? Color.inkSecondary : Color.brand)
                .lineLimit(1)
                .padding(.top, 2)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(item.by.map { "\(item.album) by \(item.artist), \($0) is playing it" }
                            ?? "\(item.album) by \(item.artist)")
    }
}

/// A shelf's pages as they come: the first albums from Explore at once, then page after page from
/// the server, each asked for before the last one runs out. Never the same album twice.
@MainActor
@Observable
final class ShelfFeed {
    let id: String
    private(set) var title: String?
    private(set) var items: [ShelfItem]
    private(set) var failed = false
    private(set) var done = false
    private(set) var loading = false
    private var next: String?
    /// The server's first page has replaced the preview.
    private var started = false

    init(id: String, preview: [ShelfItem]) {
        self.id = id
        items = preview
    }

    /// The next page, unless one is coming or the shelf has run out.
    func more() async {
        guard !loading, !done else { return }
        loading = true
        defer { loading = false }
        let (id, cursor) = (id, started ? next : nil)
        do {
            let page = try await AppModel.shared.api { try await $0.shelf(id, cursor: cursor) }
            if !started {
                items = []
                started = true
            }
            var seen = Set(items.map(\.id))
            items += page.items.filter { seen.insert($0.id).inserted }
            title = page.title
            next = page.next
            done = page.next == nil
            failed = false
        } catch {
            if !APIError.from(error).isCancelled { failed = true }
        }
    }

    /// From the top again.
    func reload() async {
        started = false
        next = nil
        done = false
        await more()
    }

    /// Ask for the next page once `item` is this close to the end.
    func appeared(_ item: ShelfItem) {
        guard let index = items.firstIndex(where: { $0.id == item.id }), index >= items.count - 8 else { return }
        Task { await more() }
    }
}

/// A whole shelf, two across, going on as long as the shelf does.
struct ShelfView: View {
    let title: String
    @State private var feed: ShelfFeed

    private let columns = [GridItem(.flexible(), spacing: Spacing.m, alignment: .top),
                           GridItem(.flexible(), spacing: Spacing.m, alignment: .top)]

    init(id: String, title: String) {
        self.title = title
        let preview = ExploreModel.shared.shelves.first { $0.id == id }?.items ?? []
        _feed = State(initialValue: ShelfFeed(id: id, preview: preview))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageTitle(feed.title ?? title)
                LazyVGrid(columns: columns, spacing: Spacing.xl) {
                    ForEach(feed.items) { item in
                        ShelfCard(item: item)
                            .onAppear { feed.appeared(item) }
                            .scrollTransition(.animated(.smooth), axis: .vertical) { content, phase in
                                content
                                    .opacity(phase.isIdentity ? 1 : 0.6)
                                    .offset(y: phase == .bottomTrailing ? 16 : 0)
                            }
                    }
                }
                .padding(.top, Spacing.s)
                footer
                    .frame(maxWidth: .infinity)
                    .padding(.top, Spacing.l)
            }
            .padding(.horizontal, Spacing.page)
            .padding(.bottom, Spacing.section)
        }
        .refreshable { await feed.reload() }
        .background { AlbumGlow(cover: feed.items.first?.cover, artist: feed.items.first?.artist, album: feed.items.first?.album) }
        .nightSky()
        .detailPage(feed.title ?? title)
        .task { await feed.more() }
    }

    @ViewBuilder
    private var footer: some View {
        if feed.failed {
            Button("Try again") { Task { await feed.more() } }
                .buttonStyle(.glass)
        } else if feed.items.isEmpty, feed.loading {
            LoadingState()
        } else if feed.items.isEmpty, feed.done {
            EmptyState("Nothing here yet", illumination: 0.2)
        }
    }
}
