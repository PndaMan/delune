import SwiftUI

/// Search before anything is typed: what you opened lately as big covers, then the library and
/// the server as plain rows. New releases and recent imports live in Explore.
struct SearchHome: View {
    /// Pushes a screen in the Search tab.
    let open: (SearchRoute) -> Void

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var recent = RecentlyOpened.shared
    @State private var stats: LibraryStats?
    @State private var version: String?

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    PageTitle("Search") { IdentifyButton() }.padding(.horizontal, Spacing.page)
                    recentRow
                    IdentifiedShelf()
                    library
                    server
                }
                // Room for the search field and tab bar floating at the bottom.
                .padding(.bottom, 120)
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
        async let s = try? await app.api { try await $0.libraryStats() }
        async let h = try? await app.api { try await $0.health() }
        let (fresh, health) = await (s, h)
        withAnimation(.smooth) {
            stats = fresh
            version = health?.version
        }
    }

    // MARK: Recent

    @ViewBuilder
    private var recentRow: some View {
        if !recent.items.isEmpty {
            SectionHeader("Recent").padding(.horizontal, Spacing.page)
            Shelf {
                ForEach(recent.items) { item in
                    RecentTile(item: item)
                        .contextMenu {
                            Button(role: .destructive) {
                                withAnimation(.smooth) { recent.forget(item) }
                            } label: { Label("Remove", systemImage: "trash") }
                        }
                }
            }
        }
    }

    // MARK: Library

    @ViewBuilder
    private var library: some View {
        if app.permissions?.search ?? true, let stats, stats.songs > 0 {
            SectionHeader("Library") { open(.stats) }
                .padding(.horizontal, Spacing.page)
            VStack(spacing: 0) {
                ForEach(LibraryFacts.rows(stats), id: \.label) { row in
                    ValueRow(row.label, value: row.value)
                }
            }
            .padding(.horizontal, Spacing.page)
        }
    }

    // MARK: Server

    @ViewBuilder
    private var server: some View {
        let status = app.canSoulseek ? app.soulseek : nil
        let navidrome = stats?.navidromeVersion.map { $0.split(separator: " ").first.map(String.init) ?? $0 }
        if status != nil || version != nil || navidrome != nil {
            SectionHeader("Server").padding(.horizontal, Spacing.page)
            VStack(spacing: 0) {
                if let status {
                    Button { router.go(.soulseek(.home)) } label: {
                        ValueRow("Soulseek", value: Self.soulseekWord(status.state), valueColor: Self.soulseekColor(status.state))
                    }
                    .buttonStyle(.plain)
                }
                if let navidrome {
                    ValueRow("Navidrome", value: navidrome)
                }
                if let version {
                    ValueRow("delune", value: version)
                }
            }
            .padding(.horizontal, Spacing.page)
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

    private static func soulseekColor(_ state: SoulseekState) -> Color {
        switch state {
        case .online: .statusGood
        case .stopped, .notConfigured: .statusBad
        default: .inkSecondary
        }
    }
}

/// The library as rows of numbers (Search before typing).
enum LibraryFacts {
    struct Fact: Hashable {
        var label: String
        var value: String
        init(_ label: String, _ value: String) {
            self.label = label
            self.value = value
        }
    }

    /// Albums, artists, songs, hi-res songs and this month's imports, each only when there's any.
    static func rows(_ stats: LibraryStats, now: Date = Date()) -> [Fact] {
        var rows: [Fact] = [
            Fact("Albums", SearchFormat.count(stats.albums)),
            Fact("Artists", SearchFormat.count(stats.artists)),
            Fact("Songs", SearchFormat.count(stats.songs)),
        ]
        if let albums = stats.hiresAlbums {
            if albums > 0 { rows.append(Fact("Hi-res albums", SearchFormat.count(albums))) }
        } else {
            let hires = stats.qualities.filter { $0.tier == "hires" }.reduce(0) { $0 + $1.count }
            if hires > 0 { rows.append(Fact("Hi-res songs", SearchFormat.count(hires))) }
        }
        let month = month(now)
        if let added = stats.imports?.first(where: { $0.label == month })?.count, added > 0 {
            rows.append(Fact("Added this month", SearchFormat.count(added)))
        }
        return rows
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

    init(_ label: String, value: String, valueColor: Color = .inkSecondary) {
        self.label = label
        self.value = value
        self.valueColor = valueColor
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
        }
        .padding(.vertical, 13)
        .overlay(alignment: .bottom) {
            Rectangle().fill(.hairline).frame(height: 0.5)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// One thing opened lately: an album's cover, or an artist's round picture.
private struct RecentTile: View {
    let item: OpenedItem
    private let size: CGFloat = 150

    var body: some View {
        switch item.kind {
        case .album:
            let hit = AlbumHit(title: item.title, artist: item.artist, cover: item.cover)
            NavigationLink(value: SearchRoute.album(hit)) {
                AlbumTile(cover: item.cover, title: item.title, artist: item.artist, zoomID: hit.zoomID, width: size) {
                    Text(item.artist)
                }
            }
            .buttonStyle(.plain)
        case .artist:
            NavigationLink(value: SearchRoute.artist(item.title)) {
                VStack(spacing: 0) {
                    CoverArt(item.cover, size: size, cornerRadius: size / 2)
                        .shadow(color: .black.opacity(0.35), radius: 14, y: 8)
                    Text(item.title)
                        .font(.plex(size: 14.5, weight: .medium, relativeTo: .subheadline))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                        .padding(.top, Spacing.xs)
                    Text("Artist")
                        .font(.plex(size: 12.5, weight: .regular, relativeTo: .footnote))
                        .foregroundStyle(.inkSecondary)
                        .padding(.top, 2)
                }
                .frame(width: size)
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
    @State private var working = false

    private var hit: AlbumHit {
        AlbumHit(title: release.title, artist: release.artist, cover: release.cover)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            NavigationLink(value: SearchRoute.album(hit)) {
                AlbumTile(cover: release.cover, title: release.title, artist: release.artist, zoomID: hit.zoomID, width: width,
                          inLibrary: release.inLibrary) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(release.artist), \(SearchFormat.kind(release.kind))")
                        Text(SearchFormat.releaseDay(release.releaseDate))
                            .monospacedDigit()
                    }
                }
                .overlay(alignment: .topLeading) {
                    if release.upcoming {
                        Label("Soon", systemImage: "calendar.badge.clock")
                            .font(.plex(size: 11.5, weight: .medium, relativeTo: .caption))
                            .foregroundStyle(.ink)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .glassEffect(.regular, in: .capsule)
                            .padding(8)
                    }
                }
            }
            .buttonStyle(.plain)
            status
                .font(.plex(size: 12.5, weight: .medium, relativeTo: .footnote))
                .frame(minHeight: 32, alignment: .leading)
        }
        .frame(width: width, alignment: .leading)
    }

    @ViewBuilder
    private var status: some View {
        if release.inLibrary {
            Label("In your library", systemImage: "checkmark.circle")
                .foregroundStyle(.qualityLossless)
        } else if release.downloading {
            Text("Downloading").foregroundStyle(.brand)
        } else if release.wished || wished {
            Label("On your wishlist", systemImage: "bookmark.fill")
                .foregroundStyle(.inkSecondary)
        } else if app.canHunt {
            Button(action: wish) {
                HStack(spacing: 5) {
                    if working { ProgressView().controlSize(.mini) } else { Image(systemName: "bookmark") }
                    Text(release.upcoming ? "Get it when it's out" : "Wish for it")
                        .lineLimit(1)
                }
                .foregroundStyle(.ink)
            }
            .buttonStyle(.glass)
            .controlSize(.small)
            .disabled(working)
        }
    }

    private func wish() {
        working = true
        let query = "\(release.artist) \(release.title)"
        let cover = release.cover
        Task {
            defer { working = false }
            do {
                try await app.wishlist.add(query: query, cover: cover)
                withAnimation(.smooth) { wished = true }
                Haptics.success()
            } catch {
                Haptics.error()
            }
        }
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
                    .font(.plex(size: compact ? 52 : 76, weight: .bold, relativeTo: .largeTitle))
                    .tracking(compact ? -1.6 : -2.6)
                    .monospacedDigit()
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                Text(stats.albums == 1 ? "album" : "albums")
                    .font(.plex(size: compact ? 20 : 24, weight: .semibold, relativeTo: .title2))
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
            HStack(spacing: 2) {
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
        default: .brand.opacity(0.75)
        }
    }
}
