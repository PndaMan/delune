import SwiftUI

/// Everything the Search tab pushes.
enum SearchRoute: Hashable {
    /// One person's copy, or one song of it, with the words it was found for (for its artwork).
    case release(Candidate, context: String? = nil)
    /// A catalogue album.
    case album(AlbumHit)
    case artist(String)
    case radar
    case stats
    /// One song and its words.
    case song(SongRef)
    /// Soulseek's results for these words, pushed in this stack (`FindResultsPage`).
    case find(String)
}

extension AlbumHit {
    /// The zoom-transition id for this album's cover.
    var zoomID: String { "album:\(artist.lowercased())|\(title.lowercased())" }
}

extension Candidate {
    var zoomID: String { "release:\(id)" }
}

// MARK: - Pages

/// Every Search page, the same in each stack that pushes one (Search, Explore, Profile, Identify),
/// so an album row opens the same album page wherever it sits. A copy (release) needs the search
/// it came from, so only Search's own stack, which has one, pushes it.
struct SearchDestination: View {
    let route: SearchRoute
    @Environment(SearchModel.self) private var model: SearchModel?
    @Environment(\.searchZoom) private var zoom

    var body: some View {
        switch route {
        case .release(let candidate, let context):
            zoomed(ReleaseView(candidate: candidate, context: context ?? model?.searchedFor ?? model?.query), candidate.zoomID)
        case .album(let album): zoomed(AlbumView(album: album), album.zoomID)
        case .artist(let name): ArtistView(name: name)
        case .radar: RadarView()
        case .stats: StatsView()
        case .song(let song): SongView(song: song)
        case .find(let query): FindResultsPage(query: query)
        }
    }

    @ViewBuilder
    private func zoomed(_ page: some View, _ id: String) -> some View {
        if let zoom {
            page.navigationTransition(.zoom(sourceID: id, in: zoom))
        } else {
            page
        }
    }
}

extension View {
    /// Pushes Search's pages (album, artist, song, …) in this stack.
    func searchDestinations() -> some View {
        navigationDestination(for: SearchRoute.self) { route in
            SearchDestination(route: route).reportScreen("page", route)
        }
    }

    /// "Find on Soulseek" from a page: the results push here, in this stack, and the Search tab
    /// keeps its own search (Apple Music's "See All" and Spotify's "Search in…" push in place).
    func findDestination(_ query: Binding<String?>) -> some View {
        navigationDestination(item: query) { FindResultsPage(query: $0) }
    }
}

/// Soulseek's results for some words, pushed over the page that asked, with a search of its own.
struct FindResultsPage: View {
    let query: String
    @State private var model = SearchModel()
    /// A song's page, from a song row's menu.
    @State private var song: SongRef?
    /// A copy's own page, from a copy row's menu when a tap opens the library's album.
    @State private var copy: Candidate?

    var body: some View {
        Group {
            if let link = model.resolved, link.isPlaylist {
                PlaylistImportView(link: link, url: model.query ?? query)
            } else {
                SearchResults { model.submit($0) }
            }
        }
        .environment(model)
        .nightSky()
        .detailPage(model.query ?? query)
        .toolbar {
            if !model.candidates.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    ResultFilterMenu().environment(model)
                }
            }
        }
        .onChange(of: model.openSong) { _, opened in
            guard let opened else { return }
            model.openSong = nil
            song = opened
        }
        .navigationDestination(item: $song) { SongView(song: $0) }
        .onChange(of: model.openCopy) { _, opened in
            guard let opened else { return }
            model.openCopy = nil
            copy = opened
        }
        .navigationDestination(item: $copy) { ReleaseView(candidate: $0, context: model.searchedFor ?? model.query) }
        .task {
            if model.status == .idle { model.submit(query) }
        }
    }
}

// MARK: - Zoom transitions

extension EnvironmentValues {
    /// The Search tab's namespace for covers that grow into the next screen.
    @Entry var searchZoom: Namespace.ID? = nil
}

private struct SearchZoomSource: ViewModifier {
    let id: String
    @Environment(\.searchZoom) private var namespace

    func body(content: Content) -> some View {
        if let namespace {
            content.matchedTransitionSource(id: id, in: namespace)
        } else {
            content
        }
    }
}

extension View {
    /// A cover that zooms into the screen it opens (album, release).
    func searchZoomSource(_ id: String) -> some View {
        modifier(SearchZoomSource(id: id))
    }
}

// MARK: - Follows

/// What a follow switch is for: an artist (their new releases go on the wishlist) or one album
/// kept complete.
enum FollowTarget: Equatable, Sendable {
    case artist(String)
    case album(artist: String, title: String)

    /// The `Starts` id while it's on its way, and for why it didn't go.
    var startID: String {
        switch self {
        case .artist(let name): StartKey.id("follow", name)
        case .album(let artist, let title): StartKey.id("keep", artist, title)
        }
    }
}

/// Artists followed and albums kept complete, shared by every follow switch. A switch flips the
/// moment it's tapped; the server is asked in the background, and if it says no the switch goes
/// back and `reason` says why.
@MainActor
@Observable
final class FollowsModel {
    static let shared = FollowsModel()

    private(set) var artists: [Follow] = []
    private(set) var albums: [AlbumFollow] = []
    /// What a tap asked for, shown until the server answers.
    private(set) var asked: [String: Bool] = [:]
    @ObservationIgnored private var lastLoad: Date = .distantPast
    private let server: ServerRoute

    init(server: ServerRoute = .app) {
        self.server = server
    }

    /// At most once a minute, unless something changed.
    func refreshIfStale() async {
        guard Date().timeIntervalSince(lastLoad) > 60 else { return }
        lastLoad = Date()
        if let artists = try? await server.api({ try await $0.follows() }) { self.artists = artists }
        if let albums = try? await server.api({ try await $0.albumFollows() }) { self.albums = albums }
    }

    /// Deezer's spelling may differ from the one asked for ("Beyonce", "Beyoncé"), so names
    /// compare by letters and digits only.
    func artist(_ name: String) -> Follow? {
        let key = SearchModel.key(name)
        return artists.first { SearchModel.key($0.artist) == key }
    }

    func album(artist: String, title: String) -> AlbumFollow? {
        let a = SearchModel.key(artist), t = SearchModel.key(title)
        return albums.first { SearchModel.key($0.artist) == a && SearchModel.key($0.title) == t }
    }

    /// On, as the server last said.
    func saved(_ target: FollowTarget) -> Bool {
        switch target {
        case .artist(let name): artist(name) != nil
        case .album(let artist, let title): album(artist: artist, title: title) != nil
        }
    }

    /// On, as the last tap left it: what was asked while the server answers, then the server's word.
    func isOn(_ target: FollowTarget) -> Bool {
        asked[target.startID] ?? saved(target)
    }

    func reason(_ target: FollowTarget) -> String? { Starts.shared.reason(target.startID) }

    /// Turn `target` on or off. Shows at once; goes back if the server says no.
    @discardableResult
    func set(_ target: FollowTarget, on: Bool) -> Task<Result<Void, APIError>, Never>? {
        let id = target.startID
        guard on != isOn(target), !Starts.shared.isStarting(id) else { return nil }
        let call: @MainActor @Sendable () async throws -> Void
        switch target {
        case .artist(let name):
            if on {
                call = { try await self.follow(artist: name) }
            } else if let follow = artist(name) {
                call = { try await self.unfollow(follow) }
            } else {
                return nil
            }
        case .album(let artist, let title):
            if on {
                call = { try await self.keep(artist: artist, album: title) }
            } else if let follow = album(artist: artist, title: title) {
                call = { try await self.stopKeeping(follow) }
            } else {
                return nil
            }
        }
        return Starts.shared.run(id, show: { self.asked[id] = on }, call,
                                 done: { _ in
                                     self.asked[id] = nil
                                     Haptics.success()
                                 },
                                 failed: { _ in self.asked[id] = nil })
    }

    func follow(artist: String) async throws {
        let follow = try await server.api { try await $0.follow(artist: artist) }
        artists.removeAll { $0.deezerId == follow.deezerId }
        artists.append(follow)
    }

    func unfollow(_ follow: Follow) async throws {
        try await server.api { try await $0.unfollow(follow) }
        artists.removeAll { $0.deezerId == follow.deezerId }
    }

    func keep(artist: String, album: String) async throws {
        let follow = try await server.api { try await $0.followAlbum(artist: artist, album: album) }
        albums.removeAll { $0.id == follow.id }
        albums.append(follow)
    }

    func stopKeeping(_ follow: AlbumFollow) async throws {
        try await server.api { try await $0.unfollowAlbum(follow) }
        albums.removeAll { $0.id == follow.id }
    }
}

/// Follow the artist and keep the album complete, as ⋯ menu items that show a tick when on. They
/// flip at once and go back if the server says no.
struct FollowMenuItems: View {
    let artist: String
    var album: String?
    @Environment(AppModel.self) private var app
    private var follows: FollowsModel { FollowsModel.shared }

    var body: some View {
        if app.canHunt {
            Toggle(isOn: binding(.artist(artist))) {
                Label("Follow \(artist)", systemImage: "person.badge.plus")
            }
            if let album {
                Toggle(isOn: binding(.album(artist: artist, title: album))) {
                    Label("Keep complete", systemImage: "text.badge.plus")
                }
            }
        }
    }

    private func binding(_ target: FollowTarget) -> Binding<Bool> {
        Binding(get: { follows.isOn(target) }, set: { on in _ = follows.set(target, on: on) })
    }
}

// MARK: - Album tiles

/// A cover with its title under it: shelves, the artist's discography, new releases.
struct AlbumTile<Meta: View>: View {
    let cover: String?
    let title: String
    /// Who made it: finds the cover when there's no address for one.
    var artist: String? = nil
    var zoomID: String?
    var width: CGFloat?
    /// The server says the library has it; downloads and hunts mark the cover too.
    var inLibrary = false
    @ViewBuilder var meta: Meta

    @Environment(AppModel.self) private var app

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.album(cover, artist: artist, album: title, size: width, cornerRadius: Radius.xl,
                           state: app.coverState(artist: artist, album: title, inLibrary: inLibrary))
                .modifier(OptionalZoom(id: zoomID))
                .shadow(color: .black.opacity(0.35), radius: 14, y: 8)
            Text(title)
                .font(.plex(.detail, weight: .medium))
                .foregroundStyle(.ink)
                .lineLimit(1)
                .padding(.top, Spacing.xs)
            meta
                .font(.plex(.footnote))
                .foregroundStyle(.inkSecondary)
                .lineLimit(1)
                .padding(.top, Spacing.hair)
        }
        .frame(width: width, alignment: .leading)
        .contentShape(Rectangle())
    }
}

private struct OptionalZoom: ViewModifier {
    let id: String?
    func body(content: Content) -> some View {
        if let id { content.searchZoomSource(id) } else { content }
    }
}

/// A horizontal shelf of tiles that bleeds to the screen edges.
struct Shelf<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(alignment: .top, spacing: Spacing.m) {
                content
            }
            .scrollTargetLayout()
            .padding(.horizontal, Spacing.page)
        }
        .scrollIndicators(.hidden)
        .scrollTargetBehavior(.viewAligned)
    }
}

// MARK: - Track rows

/// One song in a tracklist: number, title, length, and whatever trails it.
struct TrackLine<Trailing: View>: View {
    let number: Int
    let title: String
    var duration: Double?
    var dimmed = false
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("\(number)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(width: 24, alignment: .trailing)
            Text(title)
                .font(.plex(.body))
                .foregroundStyle(dimmed ? Color.inkSecondary : Color.ink)
                .lineLimit(1)
            trailing
            Spacer(minLength: Spacing.xs)
            Text(Format.trackTime(duration))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
        .padding(.vertical, Spacing.s)
        .contentShape(Rectangle())
    }
}

extension TrackLine where Trailing == EmptyView {
    init(number: Int, title: String, duration: Double? = nil, dimmed: Bool = false) {
        self.init(number: number, title: title, duration: duration, dimmed: dimmed) { EmptyView() }
    }
}

// MARK: - Formatting

enum SearchFormat {
    /// "35 min", "1 h 04 min".
    static func length(_ seconds: Double?) -> String {
        guard let seconds, seconds > 0 else { return "None" }
        let minutes = Int((seconds / 60).rounded())
        return minutes >= 60 ? String(format: "%d h %02d min", minutes / 60, minutes % 60) : "\(minutes) min"
    }

    /// "1.2 MB/s", or nil when unknown.
    static func speed(_ bytesPerSecond: Double) -> String? {
        bytesPerSecond >= 1 ? Format.speed(bytesPerSecond) : nil
    }

    /// "24 bit, 96 kHz", "320 kbps".
    static func quality(_ quality: Quality?) -> String {
        guard let quality else { return "Quality not reported" }
        if quality.codec.isLossless {
            guard let bits = quality.bitDepth, let rate = quality.sampleRate else { return "Lossless" }
            let khz = Double(rate) / 1000
            let rateText = khz.rounded() == khz ? String(Int(khz)) : String(format: "%.1f", khz)
            return "\(bits) bit, \(rateText) kHz"
        }
        guard let kbps = quality.bitrateKbps else { return "Bitrate not reported" }
        return quality.vbr ? "\(kbps) kbps, variable" : "\(kbps) kbps"
    }

    /// "Out tomorrow", "Out in 4 days", "Yesterday", "3 Mar".
    static func releaseDay(_ iso: String, now: Date = Date()) -> String {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        guard let date = formatter.date(from: iso) else { return iso }
        let calendar = Calendar.current
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: date)).day ?? 0
        let short = date.formatted(.dateTime.day().month(.abbreviated))
        switch days {
        case 1: return "Out tomorrow"
        case 2..<14: return "Out in \(days) days"
        case 14...: return "Out \(short)"
        case 0: return "Out today"
        case -1: return "Yesterday"
        case -6 ... -2: return "\(-days) days ago"
        default:
            let sameYear = calendar.component(.year, from: date) == calendar.component(.year, from: now)
            return sameYear ? short : date.formatted(.dateTime.day().month(.abbreviated).year())
        }
    }

    /// Days from today to a `YYYY-MM-DD` date (negative in the past).
    static func daysUntil(_ iso: String, now: Date = Date()) -> Int {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        guard let date = formatter.date(from: iso) else { return 0 }
        let calendar = Calendar.current
        return calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: date)).day ?? 0
    }

    /// "Album", "EP", "Single".
    static func kind(_ kind: String) -> String {
        switch kind.lowercased() {
        case "ep": "EP"
        case "single": "Single"
        default: "Album"
        }
    }

    /// "52 hours", "12 days", "40 minutes".
    static func listening(_ seconds: Int64) -> String {
        let hours = Double(seconds) / 3600
        if hours >= 72 { return Format.plural(Int((hours / 24).rounded()), "day") }
        if hours >= 1 { return Format.plural(Int(hours.rounded()), "hour") }
        return Format.plural(Int((Double(seconds) / 60).rounded()), "minute")
    }

    static func count(_ n: Int) -> String { n.formatted(.number) }

    /// "just now", "12 min ago", "3 h ago", "3 Mar".
    static func ago(_ unix: Int64, now: Date = Date()) -> String {
        let seconds = now.timeIntervalSince1970 - Double(unix)
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(Int(seconds / 60)) min ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3600)) h ago" }
        return Date(timeIntervalSince1970: Double(unix)).formatted(.dateTime.day().month(.abbreviated))
    }
}

extension View {
    /// Fades the page out under a pinned bottom action, so rows scrolling behind the glass don't
    /// fight with its label.
    func bottomScrim() -> some View {
        background(alignment: .bottom) {
            LinearGradient(
                stops: [
                    .init(color: Color.ground.opacity(0), location: 0),
                    .init(color: Color.ground.opacity(0.96), location: 0.3),
                    .init(color: Color.ground, location: 0.45),
                ],
                startPoint: .top, endPoint: .bottom
            )
            .padding(.top, -36) // spacing: the fade starts above the button
            .ignoresSafeArea(edges: .bottom)
            .allowsHitTesting(false)
        }
    }
}
