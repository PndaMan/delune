import SwiftUI

/// Search before anything is typed: what you opened lately as a grid of covers, what the library
/// took in lately as a shelf of covers, songs you identified, then the library in one big number
/// with its sound quality as a line of colour. Soulseek only shows when it's down.
struct SearchHome: View {
    /// Pushes a screen in the Search tab.
    let open: (SearchRoute) -> Void

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var recent = RecentlyOpened.shared
    @State private var stats: LibraryStats?
    @State private var added: [RecentAlbum] = []

    /// Two columns of covers, like a library grid.
    private let columns = [GridItem(.flexible(), spacing: Spacing.m, alignment: .top),
                           GridItem(.flexible(), spacing: Spacing.m, alignment: .top)]

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    PageTitle("Search") { IdentifyButton() }.padding(.horizontal, Spacing.page)
                    recentGrid
                    addedShelf
                    IdentifiedShelf()
                    library
                    soulseekRow
                }
                // Room for the search field and tab bar floating at the bottom.
                .padding(.bottom, Spacing.clearance)
            }
            .scrollEdgeEffectStyle(.soft, for: .bottom)
            .task {
                guard DemoMode.screen == .searchIdentified else { return }
                try? await Task.sleep(for: .milliseconds(600))
                proxy.scrollTo("identified", anchor: .top)
            }
        }
        .refreshable { await load() }
        .task {
            recent.load()
            await load()
        }
        // Imports change the library's numbers.
        .onTopic(["downloads"]) { await load() }
    }

    private func load() async {
        // Side by side: one round trip, not two.
        async let s = try? await app.api { try await $0.libraryStats() }
        async let r = try? await app.api { try await $0.recentlyAdded() }
        let (fresh, recent) = await (s, r)
        withAnimation(.smooth) {
            stats = fresh
            if let recent { added = recent }
        }
    }

    private var canSearch: Bool { app.permissions?.search ?? true }

    // MARK: Recent

    @ViewBuilder
    private var recentGrid: some View {
        if !recent.items.isEmpty {
            LazyVGrid(columns: columns, alignment: .leading, spacing: Spacing.l) {
                ForEach(recent.items.prefix(6)) { item in
                    RecentTile(item: item)
                        .contextMenu {
                            Button(role: .destructive) {
                                withAnimation(.smooth) { recent.forget(item) }
                            } label: { Label("Remove", systemImage: "minus.circle") }
                        }
                }
            }
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.m)
        }
    }

    // MARK: Recently added

    /// What arrived lately, newest first, as covers that open the album.
    @ViewBuilder
    private var addedShelf: some View {
        if canSearch, !added.isEmpty {
            SectionHeader(RecentAlbum.shelfTitle).padding(.horizontal, Spacing.page)
            Shelf {
                ForEach(added.prefix(12)) { album in
                    let hit = AlbumHit(title: album.title, artist: album.artist ?? "", year: album.year, cover: album.cover)
                    NavigationLink(value: SearchRoute.album(hit)) {
                        AlbumTile(cover: album.cover, title: album.title, artist: album.artist, zoomID: hit.zoomID,
                                  width: 150, inLibrary: true) {
                            Text(album.artist ?? "")
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    // MARK: Library and Soulseek

    /// The library in one big number with its quality line; it opens the stats.
    @ViewBuilder
    private var library: some View {
        if canSearch, let stats, LibraryFacts.headline(stats) != nil {
            SectionHeader("Library") { open(.stats) }
                .padding(.horizontal, Spacing.page)
            Button { open(.stats) } label: {
                LibraryHeadline(stats: stats, compact: true)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Library, \(LibraryFacts.headline(stats) ?? "")")
            .padding(.horizontal, Spacing.page)
        }
    }

    @ViewBuilder
    private var soulseekRow: some View {
        if app.canSoulseek, let down = app.soulseek, Self.isDown(down.state) {
            // Not set up is fixed in Settings › Connections, not on the tab.
            Button { router.go(Self.soulseekFix(down.state, canSettings: app.canSettings)) } label: {
                ValueRow("Soulseek", value: Self.soulseekWord(down.state), valueColor: .statusBad, chevron: true)
            }
            .buttonStyle(.row)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xl)
        }
    }

    /// Where the Soulseek row goes: Connections for an admin when it isn't set up, else the tab.
    static func soulseekFix(_ state: SoulseekState, canSettings: Bool) -> Destination {
        state == .notConfigured && canSettings ? .settingsSection(.connections) : .soulseek(.home)
    }

    /// Only worth a row on Search when it can't search.
    nonisolated static func isDown(_ state: SoulseekState) -> Bool {
        switch state {
        case .stopped, .notConfigured: true
        default: false
        }
    }

    static func soulseekWord(_ state: SoulseekState) -> String {
        switch state {
        case .online: "Online"
        case .connecting, .reconnecting: "Connecting"
        case .stopped: "Offline"
        case .notConfigured: "Not set up"
        case .unknown: "Checking"
        }
    }
}

/// The library in one number for Search's home.
enum LibraryFacts {
    /// "1,284 albums", or nil for an empty library.
    static func headline(_ stats: LibraryStats) -> String? {
        guard stats.songs > 0 else { return nil }
        return "\(SearchFormat.count(stats.albums)) \(stats.albums == 1 ? "album" : "albums")"
    }

    /// "2026-12", the way the server names months.
    static func month(_ date: Date) -> String {
        let parts = Calendar(identifier: .gregorian).dateComponents([.year, .month], from: date)
        return String(format: "%04d-%02d", parts.year ?? 0, parts.month ?? 0)
    }
}

/// A plain row: a name, and its value on the right.
struct ValueRow: View {
    let label: String
    let value: String
    var valueColor: Color = .inkSecondary
    var chevron = false

    init(_ label: String, value: String, valueColor: Color = .inkSecondary, chevron: Bool = false) {
        self.label = label
        self.value = value
        self.valueColor = valueColor
        self.chevron = chevron
    }

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text(label)
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .lineLimit(1)
            Spacer(minLength: Spacing.xs)
            Text(value)
                .font(.plex(.body))
                .monospacedDigit()
                .foregroundStyle(valueColor)
                .lineLimit(1)
            if chevron {
                Image(systemName: "chevron.right")
                    .font(.glyph(.footnote, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
            }
        }
        .padding(.vertical, Spacing.s)
        .overlay(alignment: .bottom) {
            Rectangle().fill(.hairline).frame(height: 0.5)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// One thing opened lately: an album's cover, or an artist's round picture, filling its column.
private struct RecentTile: View {
    let item: OpenedItem

    var body: some View {
        switch item.kind {
        case .album:
            let hit = AlbumHit(title: item.title, artist: item.artist, cover: item.cover)
            NavigationLink(value: SearchRoute.album(hit)) {
                AlbumTile(cover: item.cover, title: item.title, artist: item.artist, zoomID: hit.zoomID) {
                    Text(item.artist)
                }
            }
            .buttonStyle(.plain)
        case .artist:
            NavigationLink(value: SearchRoute.artist(item.title)) {
                VStack(alignment: .leading, spacing: 0) {
                    CoverArt(item.cover, cornerRadius: 0)
                        .clipShape(.circle)
                        .shadow(color: .black.opacity(0.35), radius: 14, y: 8)
                    Text(item.title)
                        .font(.plex(.detail, weight: .medium))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity)
                        .padding(.top, Spacing.xs)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(item.title), artist")
        }
    }
}

/// One release from an artist someone follows, with what's become of it.
struct RadarCard: View {
    let release: RadarRelease
    var width: CGFloat?

    @Environment(AppModel.self) private var app
    @State private var wished = false

    private var hit: AlbumHit {
        AlbumHit(title: release.title, artist: release.artist, cover: release.cover)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            NavigationLink(value: SearchRoute.album(hit)) {
                AlbumTile(cover: release.cover, title: release.title, artist: release.artist, zoomID: hit.zoomID, width: width,
                          inLibrary: release.inLibrary) {
                    VStack(alignment: .leading, spacing: Spacing.hair) {
                        Text("\(release.artist), \(SearchFormat.kind(release.kind))")
                        Text(SearchFormat.releaseDay(release.releaseDate))
                            .monospacedDigit()
                    }
                }
                .overlay(alignment: .topLeading) {
                    if release.upcoming {
                        Label("Soon", systemImage: "calendar.badge.clock")
                            .font(.plex(.caption, weight: .medium))
                            .foregroundStyle(.ink)
                            .padding(.horizontal, Spacing.xs)
                            .padding(.vertical, Spacing.xxs)
                            .glassEffect(.regular, in: .capsule)
                            .padding(Spacing.xs)
                    }
                }
            }
            .buttonStyle(.plain)
            status
                .font(.plex(.footnote, weight: .medium))
                .frame(minHeight: 32, alignment: .leading)
        }
        .frame(width: width, alignment: .leading)
    }

    /// Out now: Get best copy, which turns into the hunt's status. Upcoming: "Get it when it's
    /// out" puts it on the wishlist. People who can only ask get Ask for it either way.
    @ViewBuilder
    private var status: some View {
        if release.inLibrary {
            Label("In your library", systemImage: "checkmark.circle")
                .foregroundStyle(.qualityLossless)
        } else if release.downloading, app.hunts.hunt(artist: release.artist, album: release.title) == nil {
            Text("Downloading").foregroundStyle(.statusBusy)
        } else if app.canHunt, !release.upcoming {
            CardGetButton(artist: release.artist, album: release.title, cover: release.cover)
        } else if let reason = Starts.shared.reason(wishID) {
            ReasonLine(reason: reason, retry: wish)
        } else if app.canHunt, release.wished || wished {
            HStack(spacing: Spacing.xxs) {
                if Starts.shared.isStarting(wishID) {
                    StartingMark(size: 13)
                } else {
                    Image(systemName: "bookmark.fill")
                }
                Text("On your wishlist")
            }
            .foregroundStyle(.inkSecondary)
        } else if app.canHunt {
            Button(action: wish) {
                Label("Get it when it's out", systemImage: "bookmark")
                    .lineLimit(1)
                    .foregroundStyle(.ink)
            }
            .buttonStyle(.glass)
        } else if app.canRequest {
            AskForItButton(artist: release.artist, album: release.title, cover: release.cover, size: .compact)
        }
    }

    private var query: String { "\(release.artist) \(release.title)" }
    /// The wishlist placeholder's id (WishlistModel.placeholder), where its start is kept.
    private var wishID: String { StartKey.id(query, "") }

    /// On the wishlist at once; a refusal shows its reason here, with Try again.
    private func wish() {
        app.wishlist.begin(query: query, cover: release.cover)
        withAnimation(.smooth) { wished = true }
    }
}

/// The library in big type: one number you can feel, then its sound quality as a line of colour.
struct LibraryHeadline: View {
    let stats: LibraryStats
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            HStack(alignment: .lastTextBaseline, spacing: Spacing.xs) {
                Text(SearchFormat.count(stats.albums))
                    .font(.plex(.hero, weight: .bold))
                    .tracking(compact ? -1.6 : -2.6)
                    .monospacedDigit()
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                Text(stats.albums == 1 ? "album" : "albums")
                    .font(.plex(.section, weight: .semibold))
                    .foregroundStyle(.inkSecondary)
            }
            QualityBar(shares: stats.qualities)
                .padding(.top, Spacing.s)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

/// Songs by quality as one thin line of colour: gold, sea, slate.
struct QualityBar: View {
    let shares: [StatShare]
    var height: CGFloat = 6

    var body: some View {
        let total = max(1, shares.reduce(0) { $0 + $1.count })
        GeometryReader { proxy in
            HStack(spacing: Spacing.hair) {
                ForEach(shares, id: \.label) { share in
                    Capsule()
                        .fill(StatsTier.color(share.tier))
                        .frame(width: max(height, proxy.size.width * CGFloat(share.count) / CGFloat(total) - 2))
                }
            }
        }
        .frame(height: height)
        .accessibilityHidden(true)
    }
}

enum StatsTier {
    static func color(_ tier: String?) -> Color {
        switch tier {
        case "hires": .qualityHiRes
        case "lossless": .qualityLossless
        case "lossy": .qualityLossy
        default: .qualityUnknown
        }
    }
}
