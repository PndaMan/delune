import SwiftUI

/// An artist, Nautiline style: their photo fills the top and fades into the night with their name
/// over it, Download missing and Follow as its two buttons, then what the library holds and what
/// it doesn't yet (spec C4).
struct ArtistView: View {
    let name: String

    @Environment(AppModel.self) private var app
    @State private var info: ArtistInfo?
    @State private var gettingMissing = false
    @State private var gotMissing: Int?
    /// Why the lookup failed: nil while it hasn't, `.server(404, ...)` when Deezer doesn't know them.
    @State private var failure: APIError?
    /// Find on Soulseek: the results push over this page.
    @State private var finding: String?

    private let columns = [GridItem(.flexible(), spacing: Spacing.m, alignment: .top),
                           GridItem(.flexible(), spacing: Spacing.m, alignment: .top)]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header
                if let failure, case .server(404, let code, _) = failure, code != APIError.outdatedServer {
                    if app.canSearch {
                        EmptyState("Nothing found for \u{201C}\(name)\u{201D}", illumination: 0.2,
                                   actionTitle: "Search Soulseek anyway") { finding = name }
                    } else {
                        EmptyState("Nothing found for \u{201C}\(name)\u{201D}", illumination: 0.2)
                    }
                } else if let failure {
                    ErrorState(failure, retry: retryLoad)
                } else if let info {
                    // The albums come first; dates follow them, as on Apple Music.
                    discography(info)
                    ArtistConcerts(artist: name)
                } else {
                    SkeletonTiles(count: 4)
                        .padding(.top, Spacing.section)
                }
            }
            .padding(.bottom, Spacing.end)
        }
        .ignoresSafeArea(edges: .top)
        .nightSky()
        .detailPage(info?.name ?? name)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                if app.canSearch {
                    MoreMenu {
                        Button {
                            finding = info?.name ?? name
                        } label: {
                            Label("Search Soulseek", systemImage: "magnifyingglass")
                        }
                    }
                }
            }
        }
        .findDestination($finding)
        .task { await load() }
        // Follow shows whether you already do.
        .task { await FollowsModel.shared.refreshIfStale() }
    }

    /// Try again, only when asking again could help.
    private var retryLoad: (() -> Void)? {
        guard let failure, failure.isTransient else { return nil }
        return { reload() }
    }

    private func reload() {
        Task { await load() }
    }

    private func load() async {
        let name = name
        failure = nil
        do {
            let found = try await app.api { try await $0.artist(name) }
            withAnimation(.smooth) { info = found }
            RecentlyOpened.shared.record(.artist(found.name, picture: found.picture))
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            withAnimation(.smooth) { failure = failed }
        }
    }

    // MARK: Header

    private var header: some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .bottomLeading) {
                // The photo is an overlay, so a wide or square picture can't push the page past the
                // screen's edges and take the 20 pt margin with it.
                Color.clear
                    .overlay {
                        RemoteImage(address: info?.picture, maxPixels: 1400, cornerRadius: 0)
                            .mask {
                                LinearGradient(
                                    stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.45),
                                            .init(color: .black.opacity(0.35), location: 0.78), .init(color: .clear, location: 1)],
                                    startPoint: .top, endPoint: .bottom)
                            }
                    }
                    .clipped()
                    .accessibilityHidden(true)
                Text(info?.name ?? name)
                    .font(.plex(.display))
                    .tracking(-1)
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                    .minimumScaleFactor(0.7)
                    .shadow(color: .black.opacity(0.35), radius: 12, y: 2)
                    .padding(.horizontal, Spacing.page)
                    .padding(.bottom, Spacing.s)
                    .accessibilityAddTraits(.isHeader)
            }
            .frame(height: 430)
            .clipped()

            if failure == nil {
                Text(facts)
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .padding(.horizontal, Spacing.page)

                if app.canHunt {
                    HStack(spacing: Spacing.s) {
                        if !missing.isEmpty || gotMissing != nil {
                            downloadMissing
                        }
                        followButton
                    }
                    .padding(.horizontal, Spacing.page)
                    .padding(.top, Spacing.group)
                }
                // Following didn't go: the button went back, and this says why.
                if let reason = FollowsModel.shared.reason(.artist(info?.name ?? name)) {
                    ReasonLine(reason: reason)
                        .padding(.horizontal, Spacing.page)
                        .padding(.top, Spacing.xs)
                }
            }
        }
    }

    /// Studio albums the library doesn't have and nothing is getting yet.
    private var missing: [ArtistAlbum] {
        guard let info else { return [] }
        return info.albums.filter {
            $0.kind.lowercased() == "album" && !$0.inLibrary && app.hunts.hunt(artist: info.name, album: $0.title) == nil
        }
    }

    /// The best copy of every studio album that's missing, FLAC rules as always.
    @ViewBuilder
    private var downloadMissing: some View {
        if let gotMissing {
            // Each album's own status shows on its page; this one says it went, and stays here.
            Label("Getting \(gotMissing)", systemImage: "checkmark")
                .font(.plex(.bodyMedium))
                .foregroundStyle(.ink)
                .frame(maxWidth: .infinity)
                .padding(.vertical, Spacing.xs)
                .glassEffect(.regular, in: .capsule)
        } else {
            Button { getMissing() } label: {
                HStack(spacing: Spacing.xs) {
                    if gettingMissing {
                        InlineSpinner(.small, tint: .onBrand)
                    } else {
                        Image(systemName: "arrow.down.to.line")
                    }
                    Text("Download \(missing.count) missing")
                        .lineLimit(1)
                }
                .font(.plex(.bodyMedium))
                .frame(maxWidth: .infinity)
                .padding(.vertical, Spacing.xs)
            }
            .buttonStyle(.glassProminent)
            .disabled(gettingMissing)
        }
    }

    /// Follow, beside Download missing (Aidan: both are real buttons). It flips at once and goes
    /// back if the server says no.
    private var followButton: some View {
        let target = FollowTarget.artist(info?.name ?? name)
        let on = FollowsModel.shared.isOn(target)
        return Button {
            _ = FollowsModel.shared.set(target, on: !on)
        } label: {
            Label(on ? "Following" : "Follow", systemImage: on ? "person.fill.checkmark" : "person.badge.plus")
                .font(.plex(.bodyMedium))
                .padding(.vertical, Spacing.xs)
                .padding(.horizontal, Spacing.xs)
        }
        .buttonStyle(.glass)
        .fixedSize()
    }

    /// Nothing asks first: "Getting 6 albums" with Undo, and the server hears when the toast goes
    /// (Mail's send; simplicity audit S20). A failure takes "Getting" back and the toast says why.
    private func getMissing() {
        guard let info else { return }
        let requests = missing.map {
            HuntRequest(artist: info.name, album: $0.title, year: $0.year, cover: $0.cover, minQuality: .lossless)
        }
        guard !requests.isEmpty else { return }
        let hunts = app.hunts
        Toasts.shared.undoable(
            "Getting \(Format.plural(requests.count, "album"))",
            apply: { gotMissing = requests.count },
            revert: { gotMissing = nil },
            commit: {
                gettingMissing = true
                defer { gettingMissing = false }
                let batch = try await hunts.startMany(requests)
                gotMissing = batch.started + batch.already
            }
        )
    }

    /// "3 in your library, 14 released".
    private var facts: String {
        guard let info else { return " " }
        var parts: [String] = []
        if !info.inLibrary.isEmpty { parts.append("\(info.inLibrary.count) in your library") }
        if !info.albums.isEmpty { parts.append("\(info.albums.count) released") }
        return parts.joined(separator: ", ")
    }

    // MARK: Discography

    @ViewBuilder
    private func discography(_ info: ArtistInfo) -> some View {
        let albums = info.albums.filter { $0.kind.lowercased() == "album" }
        let singles = info.albums.filter { $0.kind.lowercased() != "album" }
        let owned = info.inLibrary.filter { held in
            !info.albums.contains { $0.inLibrary && SearchModel.key($0.title) == SearchModel.key(held.title) }
        }
        let have = albums.filter(\.inLibrary)
        let notYet = albums.filter { !$0.inLibrary }
        if !owned.isEmpty || !have.isEmpty {
            section("In your library") {
                ForEach(have, id: \.self) { album in
                    tile(title: album.title, year: album.year, cover: album.cover, inLibrary: true, artist: info.name)
                }
                ForEach(owned, id: \.self) { held in
                    tile(title: held.title, year: held.year, cover: nil, inLibrary: true, artist: info.name)
                }
            }
        }
        if !notYet.isEmpty {
            section("Not yet") {
                ForEach(notYet, id: \.self) { album in
                    tile(title: album.title, year: album.year, cover: album.cover, inLibrary: false, artist: info.name)
                }
            }
        }
        if !singles.isEmpty {
            section("Singles and EPs") {
                ForEach(singles, id: \.self) { album in
                    tile(title: album.title, year: album.year, cover: album.cover, inLibrary: album.inLibrary, artist: info.name,
                         kind: SearchFormat.kind(album.kind))
                }
            }
        }
    }

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            Text(title)
                .plexStyle(.section)
                .foregroundStyle(.ink)
                .accessibilityAddTraits(.isHeader)
            LazyVGrid(columns: columns, spacing: Spacing.xl) {
                content()
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.section)
    }

    private func tile(title: String, year: Int?, cover: String?, inLibrary: Bool, artist: String, kind: String? = nil) -> some View {
        let hit = AlbumHit(title: title, artist: artist, year: year, cover: cover)
        return NavigationLink(value: SearchRoute.album(hit)) {
            AlbumTile(cover: cover, title: title, artist: artist, zoomID: hit.zoomID, inLibrary: inLibrary) {
                // The cover carries the tick.
                Text([year.map(String.init), kind].compactMap { $0 }.joined(separator: ", "))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
        }
        .buttonStyle(.plain)
    }
}
