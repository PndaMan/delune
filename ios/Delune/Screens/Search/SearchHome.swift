import SwiftUI

/// Search before anything is typed: tonight's moon, then what's happening (spec A1, A2).
struct SearchHome: View {
    let submit: (String) -> Void

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @Environment(SearchModel.self) private var model
    @State private var recent: [RecentAlbum] = []
    @State private var radar: [RadarRelease] = []
    @State private var stats: LibraryStats?

    private let phase = MoonPhase.tonight

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                soulseekProblem
                recents
                reviewBanner
                onTheWay
                radarShelf
                recentShelf
                library
            }
            // Room for the search field and tab bar floating at the bottom, so the last rows
            // ("On the way") can scroll clear of them.
            .padding(.bottom, 120)
        }
        .scrollEdgeEffectStyle(.soft, for: .bottom)
        .refreshable { await load() }
        .task { await load() }
        // Imports change what's recent; follows change the radar.
        .onTopic(["downloads", "follows"]) { await load() }
    }

    private func load() async {
        let r = try? await app.api { try await $0.recentlyAdded() }
        let d = try? await app.api { try await $0.radar() }
        let s = try? await app.api { try await $0.libraryStats() }
        withAnimation(.smooth) {
            self.recent = r ?? []
            self.radar = d ?? []
            self.stats = s
        }
    }

    // MARK: Hero

    private var hero: some View {
        VStack(spacing: 0) {
            MoonView(illumination: phase.illumination, waxing: phase.waxing, size: 136, glow: true)
                .padding(.top, Spacing.xl)
                .accessibilityElement()
                .accessibilityLabel("\(phase.name), \(percentLit) percent lit")
            Text("\(phase.name), \(percentLit)% lit")
                .font(.plex(.detail))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
                .padding(.top, Spacing.m)
            Text("Find something\nto listen to")
                .plexStyle(.display)
                .multilineTextAlignment(.center)
                .foregroundStyle(.ink)
                .padding(.top, Spacing.l)
            if app.canHunt {
                Button { router.go(.wishlist) } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "bookmark")
                        Text("Wishlist")
                        if app.wishlist.waiting > 0 {
                            Text(app.wishlist.waiting > 99 ? "99+" : "\(app.wishlist.waiting)")
                                .font(.plex(size: 11, weight: .semibold, relativeTo: .caption))
                                .monospacedDigit()
                                .foregroundStyle(.onBrand)
                                .padding(.horizontal, 6)
                                .frame(minWidth: 18, minHeight: 18)
                                .background(.brand, in: .capsule)
                        }
                    }
                    .font(.plex(.bodyMedium))
                    .foregroundStyle(.ink)
                }
                .buttonStyle(.glass)
                .padding(.top, Spacing.xl)
                .accessibilityLabel(app.wishlist.waiting > 0 ? "Wishlist, \(app.wishlist.waiting) waiting" : "Wishlist")
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
    }

    private var percentLit: Int { Int((phase.illumination * 100).rounded()) }

    /// Only when Soulseek is down: searches won't find anything until it's back.
    @ViewBuilder
    private var soulseekProblem: some View {
        if app.canSoulseek, let status = app.soulseek, status.state == .stopped || status.state == .notConfigured {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                Image(systemName: "exclamationmark.triangle")
                Text(status.state == .notConfigured ? "Soulseek isn't set up" : "\(status.summary). Searches won't find anything until it's back.")
            }
            .font(.plex(.detail))
            .foregroundStyle(.danger)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.l)
        }
    }

    // MARK: Recent searches

    @ViewBuilder
    private var recents: some View {
        if !model.recents.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(model.recents.prefix(4), id: \.self) { q in
                    HStack(spacing: Spacing.s) {
                        Button { submit(q) } label: {
                            HStack(spacing: Spacing.s) {
                                Image(systemName: "clock.arrow.circlepath")
                                    .font(.system(size: 15))
                                    .foregroundStyle(.inkTertiary)
                                    .frame(width: 22)
                                Text(q)
                                    .font(.plex(.body))
                                    .foregroundStyle(.ink)
                                    .lineLimit(1)
                                Spacer(minLength: 0)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        Button {
                            withAnimation(.smooth) { model.forget(q) }
                        } label: {
                            Image(systemName: "xmark")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.inkTertiary)
                                .frame(width: 32, height: 32)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(q) from recent searches")
                    }
                    .padding(.vertical, 6)
                    .contextMenu {
                        Button { submit(q) } label: { Label("Search again", systemImage: "magnifyingglass") }
                        Button(role: .destructive) { model.forget(q) } label: { Label("Remove", systemImage: "trash") }
                    }
                }
            }
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xl)
        }
    }

    // MARK: Review

    @ViewBuilder
    private var reviewBanner: some View {
        let ready = app.downloads.readyForReview
        if !ready.isEmpty {
            Button { router.go(.review) } label: {
                HStack(spacing: Spacing.m) {
                    ZStack(alignment: .leading) {
                        ForEach(Array(ready.prefix(3).enumerated().reversed()), id: \.offset) { index, job in
                            CoverArt.folder(artist: job.parent, album: job.title, size: 52)
                                .shadow(color: .black.opacity(0.4), radius: 6, x: 2)
                                .offset(x: CGFloat(index) * 12)
                        }
                    }
                    .frame(width: 52 + CGFloat(min(ready.count, 3) - 1) * 12, alignment: .leading)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(ready.count == 1 ? "1 album waiting for review" : "\(ready.count) albums waiting for review")
                            .font(.plex(.rowTitle))
                            .foregroundStyle(.qualityHiRes)
                        Text(reviewNames(ready))
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.section)
        }
    }

    private func reviewNames(_ jobs: [DownloadJob]) -> String {
        let names = jobs.prefix(3).map { Format.albumName($0.title) }
        return names.joined(separator: ", ") + (jobs.count > 3 ? " and more" : "")
    }

    // MARK: On the way

    @ViewBuilder
    private var onTheWay: some View {
        let running = Array(app.downloads.active.filter(\.isRunning).prefix(6))
        if !running.isEmpty {
            SectionHeader("On the way") { router.go(.tab(.downloads)) }
                .padding(.horizontal, Spacing.page)
            VStack(spacing: 0) {
                ForEach(running) { job in
                    Button { router.go(.tab(.downloads)) } label: {
                        FlatRow(Format.albumName(job.title), detail: JobDescription.describe(job)) {
                            CoverArt.folder(artist: job.parent, album: job.title, size: CoverSize.row,
                                            progress: job.status == .downloading ? job.progress : nil)
                        } trailing: {
                            if job.status == .downloading {
                                Text("\(Int((job.progress * 100).rounded()))%")
                                    .font(.plex(.footnote))
                                    .monospacedDigit()
                                    .foregroundStyle(.inkSecondary)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, Spacing.page)
        }
    }

    // MARK: Shelves

    @ViewBuilder
    private var radarShelf: some View {
        let releases = Array(radar.filter { !$0.inLibrary }.prefix(12))
        if app.permissions?.search ?? true, !releases.isEmpty {
            LinkedHeader("New from artists you follow", link: "All releases", route: .radar)
            Shelf {
                ForEach(releases) { release in
                    RadarCard(release: release, width: 140)
                }
            }
        }
    }

    @ViewBuilder
    private var recentShelf: some View {
        if !recent.isEmpty {
            SectionHeader("Recently added").padding(.horizontal, Spacing.page)
            Shelf {
                ForEach(recent) { album in
                    let hit = AlbumHit(title: album.title, artist: album.artist ?? "", year: album.year, cover: album.cover)
                    NavigationLink(value: SearchRoute.album(hit)) {
                        AlbumTile(cover: album.cover, title: album.title, artist: album.artist, zoomID: hit.zoomID, width: 140, inLibrary: true) {
                            Text([album.artist, album.year.map(String.init)].compactMap { $0 }.joined(separator: ", "))
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    // MARK: Library

    @ViewBuilder
    private var library: some View {
        if app.permissions?.search ?? true, let stats, stats.songs > 0 {
            LinkedHeader("Your library", link: "All stats", route: .stats)
            NavigationLink(value: SearchRoute.stats) {
                LibraryHeadline(stats: stats, compact: true)
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Spacing.page)
        }
    }
}

/// A section header whose link pushes a screen in the Search tab.
struct LinkedHeader: View {
    let title: String
    let link: String
    let route: SearchRoute

    init(_ title: String, link: String, route: SearchRoute) {
        self.title = title
        self.link = link
        self.route = route
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title)
                .plexStyle(.section)
                .foregroundStyle(.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: Spacing.xs)
            NavigationLink(value: route) {
                HStack(spacing: 4) {
                    Text(link)
                    Image(systemName: "arrow.right").font(.system(size: 12, weight: .semibold))
                }
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
                .fixedSize()
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.section)
        .padding(.bottom, Spacing.s)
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

/// The library in big type: one number you can feel, then the rest as a sentence.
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
            Text(sentence)
                .font(.plex(size: compact ? 16 : 18, weight: .regular, relativeTo: .body))
                .foregroundStyle(Color.ink.opacity(0.85))
                .fixedSize(horizontal: false, vertical: true)
            QualityBar(shares: stats.qualities)
                .padding(.top, Spacing.s)
            Text(qualityCaption)
                .font(.plex(.detail))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    private var sentence: String {
        let songs = "\(SearchFormat.count(stats.songs)) songs"
        let artists = "\(SearchFormat.count(stats.artists)) artists"
        return "\(songs) by \(artists). \(SearchFormat.listening(stats.seconds)) of listening, \(Format.bytes(stats.bytes))."
    }

    private var qualityCaption: String {
        let total = max(1, stats.qualities.reduce(0) { $0 + $1.count })
        let lossless = stats.qualities.filter { $0.tier == "hires" || $0.tier == "lossless" }.reduce(0) { $0 + $1.count }
        let hires = stats.qualities.filter { $0.tier == "hires" }.reduce(0) { $0 + $1.count }
        var text = "\(Int((Double(lossless) / Double(total) * 100).rounded()))% lossless"
        if hires > 0 { text += ", \(SearchFormat.count(hires)) hi-res \(hires == 1 ? "song" : "songs")" }
        return text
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
