import Observation
import SwiftUI

/// Screens pushed inside Explore. Artist and album pages from Search push here too (`SearchRoute`).
enum ExploreRoute: Hashable, Sendable {
    /// One pick's album page, by pick id.
    case pick(String)
    /// A whole row of picks, by its place in the feed.
    case row(Int)
    /// A shelf's page that keeps going, by its id, with its title.
    case shelf(String, String)
}

/// The Explore tab's navigation, so demo screenshots can push into it.
@MainActor
@Observable
final class ExploreNavigation {
    static let shared = ExploreNavigation()
    var path = NavigationPath()
}

/// Explore: one big pick, then Out now, then a row for each album you play most ("Because you
/// play Untrue"), then more from artists you play. Every card has one button. Pull down for a fresh set.
struct ExploreView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var navigation = ExploreNavigation.shared

    private var model: ExploreModel { ExploreModel.shared }

    var body: some View {
        NavigationStack(path: $navigation.path) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    PageTitle("Explore").padding(.horizontal, Spacing.page)
                    content
                    if model.loaded { ExploreShelves() }
                }
                .padding(.bottom, Spacing.section)
            }
            .refreshable {
                Haptics.impact()
                await model.rebuild()
            }
            .nightSky()
            .deluneTopBar("Explore")
            .navigationDestination(for: ExploreRoute.self) { route in
                switch route {
                case .pick(let id): PickView(pickID: id)
                case .row(let index): PickRowView(index: index)
                case .shelf(let id, let title): ShelfView(id: id, title: title)
                }
            }
            .searchDestinations()
        }
        .task {
            if !model.loaded { await model.refresh() }
            await openDemoScreen()
        }
    }

    @ViewBuilder
    private var content: some View {
        if !model.loaded {
            Group {
                if let error = app.loadFailure(model.error) {
                    ErrorState(error) {
                        app.connection.reconnect()
                        Task { await model.refresh() }
                    }
                } else {
                    LoadingState()
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.top, Spacing.section)
        } else if model.outdated || model.status == .needsPlays {
            // A server from before Explore, or before it could build from the library.
            EmptyState("Update your delune server", illumination: 0.1)
                .frame(maxWidth: .infinity)
                .padding(.top, Spacing.section)
        } else if model.isEmpty {
            if model.status == .needsSignIn {
                SignInAgainLine()
                    .padding(.horizontal, Spacing.page)
                    .padding(.top, Spacing.xs)
            }
            Group {
                if model.status == .building || (model.status == .needsSignIn && !model.built) {
                    LoadingState()
                } else {
                    EmptyState(model.seeds.isEmpty ? "Your library is empty" : "Nothing new yet", illumination: 0.2)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.top, Spacing.section)
        } else {
            if model.status == .needsSignIn {
                SignInAgainLine()
                    .padding(.horizontal, Spacing.page)
                    .padding(.top, Spacing.xs)
                    .padding(.bottom, Spacing.s)
            }
            // The big pick leads; Out now and concerts come after it.
            if let hero = model.hero {
                HeroPick(pick: hero)
                    .padding(.horizontal, Spacing.page)
                    .padding(.top, Spacing.xs)
            }
            if !model.newReleases.isEmpty {
                OutNowSection(picks: model.newReleases)
            }
            if let city = model.concertCity, !model.concerts.isEmpty {
                ConcertsSection(city: city, concerts: model.concerts)
            }
            // The picks' rows and the shelves, taking turns, strongest first.
            ForEach(feed, id: \.id) { entry in
                switch entry {
                case .row(let index, let row): pickRow(index, row)
                case .shelf(let shelf): ExploreShelfSection(shelf: shelf)
                }
            }
        }
    }

    private enum FeedEntry {
        case row(Int, ExploreRow)
        case shelf(ExploreShelf)

        var id: String {
            switch self {
            case .row(let index, _): "row-\(index)"
            case .shelf(let shelf): shelf.id
            }
        }
    }

    private var feed: [FeedEntry] {
        let rows = Array(model.rows.enumerated()).map { FeedEntry.row($0.offset, $0.element) }
        let shelves = model.shelves.map(FeedEntry.shelf)
        var out: [FeedEntry] = []
        for i in 0..<max(rows.count, shelves.count) {
            if i < rows.count { out.append(rows[i]) }
            if i < shelves.count { out.append(shelves[i]) }
        }
        return out
    }

    @ViewBuilder
    private func pickRow(_ index: Int, _ row: ExploreRow) -> some View {
        let title = row.title(fromLibrary: model.fromLibrary)
        SectionHeader(title) {
            // A "because" row keeps going on its own page; more from artists you play is one page.
            if row.kind == .because, let seed = row.seed {
                navigation.path.append(ExploreRoute.shelf("because:\(seed.key)", title))
            } else {
                navigation.path.append(ExploreRoute.row(index))
            }
        }
        .padding(.horizontal, Spacing.page)
        Shelf {
            ForEach(row.picks) { pick in
                PickCard(pick: pick, width: 150)
                    .scrollTransition(.interactive, axis: .horizontal) { content, phase in
                        content
                            .scaleEffect(phase.isIdentity ? 1 : 0.93)
                            .opacity(phase.isIdentity ? 1 : 0.75)
                    }
            }
        }
    }

    private func openDemoScreen() async {
        guard let screen = DemoMode.screen, screen == .pick || screen == .pickDismissed || screen == .exploreShelf else {
            return
        }
        try? await Task.sleep(for: .milliseconds(400))
        if screen == .exploreShelf {
            if let shelf = model.shelves.first { navigation.path.append(ExploreRoute.shelf(shelf.id, shelf.title)) }
        } else if let hero = model.hero {
            navigation.path.append(ExploreRoute.pick(hero.id))
        }
    }
}

/// delune lost its key to your Navidrome account: one line and the way back. Explore's picks
/// from your library still show under it; the Diary uses it when ratings can't be reached.
struct SignInAgainLine: View {
    var text = "Explore can't see your plays"
    @Environment(AppModel.self) private var app

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text(text)
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
                .lineLimit(2)
            Spacer(minLength: Spacing.xs)
            Button("Sign in again") {
                Task { await app.signOut() }
            }
            .font(.plex(.detail, weight: .semibold))
            .buttonStyle(.glass)
            .fixedSize()
        }
    }
}

extension ExploreRow {
    /// "Because you play Untrue", or "have" when the picks come from the library.
    func title(fromLibrary: Bool) -> String {
        let verb = fromLibrary ? "have" : "play"
        switch kind {
        case .because: return seed.map { "Because you \(verb) \($0.album)" } ?? "Because you \(verb)"
        case .moreFrom, .unknown: return fromLibrary ? "More from artists you have" : "More from artists you play"
        }
    }
}

/// The big pick at the top: its cover over a soft glow of itself, the album and the button, and
/// which of your albums led here.
private struct HeroPick: View {
    let pick: Pick
    @Environment(AppModel.self) private var app

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            NavigationLink(value: ExploreRoute.pick(pick.id)) {
                CoverArt.album(pick.cover, artist: pick.artist, album: pick.album, cornerRadius: Radius.xxl,
                               state: app.coverState(artist: pick.artist, album: pick.album))
                    .shadow(color: .black.opacity(0.45), radius: 28, y: 16)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(pick.album) by \(pick.artist)")
            .background {
                CoverArt.album(pick.cover, artist: pick.artist, album: pick.album, cornerRadius: Radius.xxl)
                    .blur(radius: 60)
                    .opacity(0.45)
                    .scaleEffect(1.1)
                    .accessibilityHidden(true)
            }

            HStack(alignment: .center, spacing: Spacing.s) {
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(pick.album)
                        .font(.plex(.section, weight: .bold))
                        .tracking(-0.3)
                        .foregroundStyle(.ink)
                        .lineLimit(2)
                    Text(pick.artist)
                        .font(.plex(.rowTitle, weight: .regular))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                // The album's name keeps its width; the button or its status is what gives.
                .layoutPriority(1)
                Spacer(minLength: Spacing.xs)
                PickButton(pick: pick, short: true).fixedSize()
            }
            .padding(.top, Spacing.m)

            if !pick.because.isEmpty {
                BecauseLine(titles: pick.because, fromLibrary: ExploreModel.shared.fromLibrary)
                    .padding(.top, Spacing.xs)
            }
        }
    }
}

/// "Because you play OK Computer and Kid A" ("have" for library picks), the albums in semibold.
struct BecauseLine: View {
    let titles: [String]
    var fromLibrary = false

    var body: some View {
        let shown = Array(titles.prefix(2))
        let verb = fromLibrary ? "have" : "play"
        Group {
            if shown.count == 2 {
                Text("Because you \(verb) \(Text(shown[0]).fontWeight(.semibold).foregroundStyle(.ink)) and \(Text(shown[1]).fontWeight(.semibold).foregroundStyle(.ink))")
            } else {
                Text("Because you \(verb) \(Text(shown.first ?? "").fontWeight(.semibold).foregroundStyle(.ink))")
            }
        }
        .font(.plex(.detail))
        .foregroundStyle(.inkSecondary)
        .lineLimit(2)
    }
}

/// A pick in a row: cover (opens the album), album, artist, and the one button.
struct PickCard: View {
    let pick: Pick
    var width: CGFloat?
    @Environment(AppModel.self) private var app

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            NavigationLink(value: ExploreRoute.pick(pick.id)) {
                VStack(alignment: .leading, spacing: 0) {
                    CoverArt.album(pick.cover, artist: pick.artist, album: pick.album, size: width, cornerRadius: Radius.xl,
                                   state: app.coverState(artist: pick.artist, album: pick.album))
                        .shadow(color: .black.opacity(0.35), radius: 14, y: 8)
                    Text(pick.album)
                        .font(.plex(.detail, weight: .medium))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                        .padding(.top, Spacing.xs)
                    Text(pick.artist)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                        .padding(.top, Spacing.hair)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            PickButton(pick: pick, compact: true)
                .padding(.top, Spacing.xs)
        }
        .frame(width: width, alignment: .leading)
    }
}

/// Get best copy, or Ask for it for people who can't download. Once tapped it says where the
/// album has got to, and opens Downloads.
struct PickButton: View {
    let pick: Pick
    /// Card size: fills the card's width, short words.
    var compact = false
    /// Short words at full size (the big pick), so a status never squeezes the album's name.
    var short = false

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    private var model: ExploreModel { ExploreModel.shared }
    private var hunt: Hunt? { app.hunts.hunt(artist: pick.artist, album: pick.album) }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Group {
                if let hunt {
                    status(icon: AnyView(HuntStatusIcon(hunt: hunt)), text: compact || short ? hunt.shortLabel(for: app.me) : hunt.label(for: app.me),
                           color: hunt.labelColor(for: app.me)) { router.go(hunt.status == .review ? .review : .tab(.downloads)) }
                } else if app.coverState(artist: pick.artist, album: pick.album) == .inLibrary {
                    // Got since Explore was built: say so, not Get again.
                    status(icon: AnyView(Image(systemName: "checkmark").font(.glyph(.footnote, weight: .bold))),
                           text: compact || short ? "In library" : "In your library", color: .qualityLossless) {
                        // In Explore's own stack: only links switch tabs.
                        ExploreNavigation.shared.path.append(
                            SearchRoute.album(AlbumHit(title: pick.album, artist: pick.artist, year: pick.year, cover: pick.cover)))
                    }
                } else if model.state(of: pick) == .getting {
                    status(icon: AnyView(InlineSpinner(.small, tint: .statusBusy)), text: "Getting", color: .ink) {
                        router.go(.tab(.downloads))
                    }
                } else if model.state(of: pick) == .requested {
                    status(icon: AnyView(Image(systemName: "checkmark").font(.glyph(.footnote, weight: .bold))),
                           text: "Asked", color: .inkSecondary) { router.go(.tab(.downloads)) }
                } else if app.canHunt {
                    start("Get best copy", systemImage: "arrow.down.to.line")
                } else if app.canRequest {
                    start("Ask for it", systemImage: "hand.raised")
                }
            }
            .animation(.smooth, value: hunt?.status)
            .animation(.smooth, value: model.state(of: pick))
            .repeatDownloadConfirm(Binding(get: { model.repeatDownload(for: pick) },
                                           set: { if $0 == nil { model.clearRepeat(for: pick) } }))
            if let problem = model.problem(for: pick) {
                ReasonLine(reason: problem) { _ = model.begin(pick) }
                    .frame(maxWidth: compact ? .infinity : 220, alignment: .leading)
            }
        }
    }

    private var font: Font {
        compact ? .plex(.detail, weight: .semibold)
            : .plex(.rowTitle, weight: .semibold)
    }

    private func start(_ title: String, systemImage: String) -> some View {
        let starting = model.isStarting(pick)
        return Button {
            _ = model.begin(pick)
        } label: {
            HStack(spacing: Spacing.xs) {
                if starting {
                    StartingMark(size: compact ? 13 : 16)
                } else {
                    Image(systemName: systemImage).font(.glyph(compact ? .caption : .body, weight: .bold))
                }
                Text(starting ? "Looking" : title).lineLimit(1)
            }
            .font(font)
            .frame(maxWidth: compact ? .infinity : nil)
            .padding(.horizontal, compact ? 0 : Spacing.xs)
            .padding(.vertical, compact ? 0 : Spacing.xxs)
        }
        .buttonStyle(.glassProminent)
        .controlSize(compact ? .regular : .large)
        .disabled(starting)
    }

    private func status(icon: AnyView, text: String, color: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: Spacing.xs) {
                icon.frame(width: 18, height: 18)
                Text(text).foregroundStyle(color).lineLimit(1)
            }
            .font(font)
            .frame(maxWidth: compact ? .infinity : nil)
            .padding(.horizontal, compact ? 0 : Spacing.xs)
            .padding(.vertical, compact ? 0 : Spacing.xxs)
        }
        .buttonStyle(.glass)
        .controlSize(compact ? .regular : .large)
    }
}

extension Hunt {
    /// Where it is in a word or two, for a card.
    var shortLabel: String {
        switch status {
        case .searching: "Looking"
        case .downloading: "Downloading"
        case .checking: "Checking"
        case .review: "Ready to check"
        case .needsPick: "Pick a copy"
        case .watching: noFlac == true ? "No FLAC" : "Waiting"
        case .done: "In your library"
        case .cancelled: "Stopped"
        case .unknown: "Getting"
        }
    }
    /// The card's words for this person: a pick they can't make, or a review that isn't theirs.
    func shortLabel(for me: Me?) -> String {
        let full = self.label(for: me)
        return full == "Being looked at" || full == "Ready" ? full : shortLabel
    }
}

/// A whole row of picks, two across.
private struct PickRowView: View {
    let index: Int

    private var model: ExploreModel { ExploreModel.shared }
    private let columns = [GridItem(.flexible(), spacing: Spacing.m, alignment: .top),
                           GridItem(.flexible(), spacing: Spacing.m, alignment: .top)]

    var body: some View {
        let row = model.rows.indices.contains(index) ? model.rows[index] : nil
        let title = row?.title(fromLibrary: model.fromLibrary)
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageTitle(title ?? "Explore")
                LazyVGrid(columns: columns, spacing: Spacing.xl) {
                    ForEach(row?.picks ?? []) { pick in
                        PickCard(pick: pick)
                    }
                }
                .padding(.top, Spacing.s)
            }
            .padding(.horizontal, Spacing.page)
            .padding(.bottom, Spacing.section)
        }
        .nightSky()
        .detailPage(title ?? "")
    }
}
