import SwiftUI

/// What a search found, artwork first: the album or artist the words name as a big cover with
/// Get best copy, that artist's other albums, then everyone's copies as a flat list, then songs.
/// The copies' section says how the search is going; placeholders hold its place until the
/// first answer (spec A3).
struct SearchResults: View {
    let submit: (String) -> Void

    @Environment(AppModel.self) private var app
    @Environment(SearchModel.self) private var model

    var body: some View {
        @Bindable var model = model
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                fixedLine
                header
                if showsBigState {
                    bigState
                } else {
                    bodyContent
                }
            }
            .padding(.bottom, Spacing.clearance)
        }
        .scrollDismissesKeyboard(.immediately)
        .scrollEdgeEffectStyle(.soft, for: .bottom)
        .animation(.smooth, value: model.visible.count)
        .animation(.smooth, value: model.status)
        .animation(.smooth, value: model.correctedFrom)
        .animation(.smooth, value: model.albums.count)
        .repeatDownloadConfirm($model.repeatDownload)
    }

    private var waitingForFirstAnswer: Bool {
        model.status == .running && model.candidates.isEmpty
    }

    private var finishedEmpty: Bool {
        model.status == .failed || (model.status == .done && model.candidates.isEmpty)
    }

    /// Copies on Soulseek: only for people who may search it (the server refuses the rest).
    private var searchesSoulseek: Bool { app.canSearch }

    /// The search finished and nobody on Soulseek shares it.
    private var soulseekEmpty: Bool { model.status == .done && model.candidates.isEmpty }

    /// Nothing from the catalogue either: the empty or failed state gets the whole screen.
    private var showsBigState: Bool {
        finishedEmpty && heroAlbum == nil && model.artist == nil && model.resolved == nil && model.albums.isEmpty
    }

    /// The catalogue album the words name (not a guess from the top copy).
    private var heroAlbum: AlbumHit? {
        guard model.resolved == nil, let target = model.bestCopyTarget else { return nil }
        return model.albums.first { $0.title == target.album && $0.artist == target.artist }
    }

    /// Whose music the page is about, so copies by them don't repeat the name.
    private var knownArtist: String? {
        heroAlbum?.artist ?? model.artist?.name ?? model.resolved?.artist
    }

    // MARK: Fixed typo

    /// The search fixed a typo: what it searched for instead, and the words as typed.
    @ViewBuilder
    private var fixedLine: some View {
        if model.correctedFrom != nil, let fixed = model.query {
            HStack(spacing: Spacing.xs) {
                Text("Fixed to \(fixed)")
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                Spacer(minLength: Spacing.xs)
                Button {
                    model.undoFix()
                } label: {
                    Label("Undo", systemImage: "arrow.uturn.backward")
                        .font(.plex(.body, weight: .semibold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.brand)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .padding(.horizontal, Spacing.page)
            .transition(.opacity)
        }
    }

    // MARK: Header

    @ViewBuilder
    private var header: some View {
        if let link = model.resolved {
            linkHero(link)
        } else if let album = heroAlbum {
            albumHero(album)
        } else if let artist = model.artist {
            artistHero(artist)
        } else {
            wordsHeader
        }
    }

    private func albumHero(_ album: AlbumHit) -> some View {
        VStack(spacing: 0) {
            NavigationLink(value: SearchRoute.album(album)) {
                CoverArt.album(album.cover, artist: album.artist, album: album.title, size: 248,
                               state: app.coverState(artist: album.artist, album: album.title, inLibrary: owns(album)))
                    .searchZoomSource(album.zoomID)
                    .shadow(color: .black.opacity(0.4), radius: 22, y: 12)
            }
            .buttonStyle(.plain)
            Text(album.title)
                .font(.plex(.section, weight: .bold))
                .tracking(-0.5)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
                .lineLimit(2)
                .padding(.top, Spacing.l)
            NavigationLink(value: SearchRoute.artist(album.artist)) {
                HStack(spacing: Spacing.xs) {
                    Text(album.artist).foregroundStyle(.inkSecondary)
                    if let year = album.year {
                        Text(String(year)).foregroundStyle(.inkSecondary)
                    }
                }
                .font(.plex(.headline, weight: .medium))
                .lineLimit(1)
            }
            .buttonStyle(.plain)
            .padding(.top, Spacing.xxs)
            BestCopyButton(artist: album.artist, album: album.title, year: album.year, cover: album.cover,
                           soulseekEmpty: soulseekEmpty)
                .padding(.top, Spacing.l)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
        .task(id: album.id) { await lookUp(album) }
    }

    private func artistHero(_ artist: ArtistHit) -> some View {
        NavigationLink(value: SearchRoute.artist(artist.name)) {
            VStack(spacing: 0) {
                CoverArt(artist.picture, size: 168, cornerRadius: 84)
                    .shadow(color: .black.opacity(0.4), radius: 22, y: 12)
                HStack(spacing: Spacing.xs) {
                    Text(artist.name)
                        .font(.plex(.title, weight: .bold))
                        .tracking(-0.5)
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                    Image(systemName: "chevron.right")
                        .font(.glyph(.body, weight: .bold))
                        .foregroundStyle(.inkTertiary)
                }
                .padding(.top, Spacing.l)
            }
            .frame(maxWidth: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
    }

    private func linkHero(_ link: ResolvedLink) -> some View {
        VStack(spacing: 0) {
            if let album = ResolvedLinkActions.album(of: link) {
                CoverArt.folder(artist: link.artist, album: album, size: 216)
                    .shadow(color: .black.opacity(0.4), radius: 22, y: 12)
                    .padding(.bottom, Spacing.l)
            }
            Text(link.title)
                .font(.plex(.section, weight: .bold))
                .tracking(-0.5)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
                .lineLimit(2)
            if let facts = linkFacts {
                Text(facts)
                    .font(.plex(.rowTitle, weight: .regular))
                    .foregroundStyle(.inkSecondary)
                    .multilineTextAlignment(.center)
                    .padding(.top, Spacing.xxs)
            }
            if let target = model.bestCopyTarget {
                BestCopyButton(artist: target.artist, album: target.album, year: target.year, cover: target.cover,
                               soulseekEmpty: soulseekEmpty)
                    .padding(.top, Spacing.l)
            }
            // With an album to hunt for, Fetch with goes through its hunt (above); the bare link
            // fetch is only for what has none.
            ResolvedLinkActions(link: link, url: model.query ?? model.text,
                                nothingFound: soulseekEmpty && model.bestCopyTarget == nil)
                .frame(maxWidth: .infinity)
                .padding(.top, Spacing.xs)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
    }

    /// Words the catalogue doesn't know: the words themselves, and Get best copy for the top copy.
    private var wordsHeader: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(SearchModel.looksLikeLink(model.query ?? "") ? "Reading that link" : model.query ?? "")
                .font(.plex(.title, weight: .bold))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.8)
            if let target = model.bestCopyTarget, !waitingForFirstAnswer {
                BestCopyButton(artist: target.artist, album: target.album, year: target.year, cover: target.cover)
                    .padding(.top, Spacing.m)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.m)
    }

    /// "Radiohead, 1997, Spotify album": what a pasted link turned out to be.
    private var linkFacts: String? {
        guard let link = model.resolved else { return nil }
        var parts = [link.artist, link.year.map(String.init)].compactMap { $0 }
        parts.append("\(ProviderName.of(link.provider)) \(link.kind)")
        var line = parts.joined(separator: ", ")
        if link.kind == "track", let album = link.album { line += " from \(album)" }
        return line
    }

    // MARK: Body

    @ViewBuilder
    private var bodyContent: some View {
        kindPicker
        switch model.kind {
        case .all:
            if !searchesSoulseek {
                // The catalogue alone: the hero above has Ask for it.
                albumStrip
            } else if finishedEmpty {
                // Why there are no copies goes first, above the albums.
                copies(showHeader: true)
                albumStrip
            } else {
                albumStrip
                copies(showHeader: true)
                songs(limit: 4)
            }
        case .albums:
            copies(showHeader: false)
        case .songs:
            songs(limit: nil)
        }
    }

    @ViewBuilder
    private var kindPicker: some View {
        if !model.tracks.isEmpty {
            @Bindable var model = model
            Picker("Show", selection: $model.kind) {
                Text("All").tag(SearchModel.Kind.all)
                Text("Albums \(model.visible.count)").tag(SearchModel.Kind.albums)
                Text("Songs \(model.tracks.count)").tag(SearchModel.Kind.songs)
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xl)
            .sensoryFeedback(.selection, trigger: model.kind)
        }
    }

    @ViewBuilder
    private var albumStrip: some View {
        let hero = heroAlbum
        let others = model.albums.filter { $0.id != hero?.id }
        if !others.isEmpty {
            sectionTitle(knownArtist.map { "More by \($0)" } ?? "Albums")
                .padding(.bottom, Spacing.s - Spacing.xxs)
            Shelf {
                ForEach(others) { album in
                    NavigationLink(value: SearchRoute.album(album)) {
                        AlbumTile(cover: album.cover, title: album.title, artist: album.artist, zoomID: album.zoomID, width: 140,
                                  inLibrary: owns(album)) {
                            if let year = album.year, album.artist == knownArtist {
                                Text(String(year))
                            } else {
                                Text(album.artist)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .task(id: album.id) { await lookUp(album) }
                }
            }
        }
    }

    /// The library has this catalogue album, by the server's last answer.
    private func owns(_ album: AlbumHit) -> Bool {
        app.knownHolding(artist: album.artist, album: album.title, context: nil)?.owned == true
    }

    private func lookUp(_ album: AlbumHit) async {
        _ = await app.holding(artist: album.artist, album: album.title, context: nil)
    }

    /// A copy opens as itself, or as the library's album when it would only repeat it.
    private func route(_ candidate: Candidate) -> SearchRoute {
        let context = model.searchedFor ?? model.query
        let holding = app.knownHolding(artist: candidate.parent, album: candidate.title, context: context)
        if app.downloads.job(for: candidate) == nil, let album = LibraryCopy.libraryAlbum(holding, audio: candidate.audio) {
            return .album(album)
        }
        return .release(candidate, context: context)
    }

    @ViewBuilder
    private func songs(limit: Int?) -> some View {
        let hits = limit.map { Array(model.tracks.prefix($0)) } ?? model.tracks
        if !hits.isEmpty {
            if limit != nil {
                sectionTitle("Songs") {
                    if let limit, model.tracks.count > limit {
                        Button { model.kind = .songs } label: {
                            Text("See all")
                                .font(.plex(.body, weight: .medium))
                                .foregroundStyle(.inkSecondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
            } else {
                Color.clear.frame(height: Spacing.m)
            }
            VStack(spacing: 0) {
                ForEach(hits) { hit in
                    NavigationLink(value: SearchRoute.release(hit.candidate.narrowed(to: hit.file), context: model.searchedFor ?? model.query)) {
                        SongRow(hit: hit, context: model.searchedFor ?? model.query)
                    }
                    .buttonStyle(.row)
                    .contextMenu {
                        Button {
                            model.openSong = SongRef(title: hit.title, artist: hit.candidate.parent,
                                                     album: Format.albumName(hit.candidate.title))
                        } label: {
                            Label("Song and words", systemImage: "quote.bubble")
                        }
                    }
                }
            }
            .padding(.horizontal, Spacing.page)
        }
    }

    // MARK: Copies on Soulseek

    @ViewBuilder
    private func copies(showHeader: Bool) -> some View {
        if showHeader || finishedEmpty || waitingForFirstAnswer {
            sectionTitle("On Soulseek") { searchProgress }
        } else {
            Color.clear.frame(height: Spacing.xs)
        }
        if waitingForFirstAnswer {
            CopyPlaceholders()
                .padding(.horizontal, Spacing.page)
        } else if model.status == .failed {
            failure
        } else if model.status == .done && model.candidates.isEmpty {
            nothingFound
        } else if model.visible.isEmpty {
            VStack(alignment: .leading, spacing: Spacing.s) {
                EmptyLine("No copies match these filters")
                ClearFiltersButton()
            }
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xs)
        } else {
            ForEach(model.visible) { candidate in
                NavigationLink(value: route(candidate)) {
                    CandidateRow(candidate: candidate, context: model.searchedFor ?? model.query, knownArtist: knownArtist)
                }
                .buttonStyle(.row)
                .contextMenu { CandidateMenu(candidate: candidate) }
                .padding(.horizontal, Spacing.page)
            }
        }
    }

    /// The moon filling while it runs, then how many copies.
    @ViewBuilder
    private var searchProgress: some View {
        if !model.statusLine.isEmpty {
            HStack(spacing: Spacing.xs) {
                if model.status == .running { SearchMoon(size: 15) }
                Text(model.statusLine)
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                    .contentTransition(.numericText())
            }
        }
    }

    private func sectionTitle(_ text: String) -> some View {
        sectionTitle(text) { EmptyView() }
    }

    private func sectionTitle<Trailing: View>(_ text: String, @ViewBuilder trailing: () -> Trailing) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
            Text(text)
                .font(.plex(.section, weight: .bold))
                .foregroundStyle(.ink)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: Spacing.xs)
            trailing()
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.section - Spacing.xs)
        .padding(.bottom, Spacing.xxs)
    }

    // MARK: Nothing, or a failure

    /// Under the album or artist: a few words and, when nothing above does it, one way on.
    @ViewBuilder
    private var failure: some View {
        if model.errorCode == "search-excluded" {
            InlineState(title: "Soulseek won't search for this")
        } else {
            InlineState(title: ErrorState(model.error ?? "").message, color: .danger) {
                Button { submit(model.query ?? model.text) } label: {
                    Label("Try again", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.glass)
            }
        }
    }

    @ViewBuilder
    private var nothingFound: some View {
        if let artist = model.artist, (artist.listeners ?? 0) > 100_000, model.resolved == nil, heroAlbum == nil {
            // A well-known artist with nobody answering: Soulseek quietly drops some names.
            InlineState(title: "Nothing on Soulseek")
        } else if model.bestCopyTarget != nil {
            // Get best copy above keeps trying.
            InlineState(title: "Nobody's sharing it right now")
        } else {
            InlineState(title: "Nobody's sharing it right now") {
                KeepLookingButton(query: model.searchedFor ?? model.query ?? "", prominent: false)
            }
        }
    }

    /// No catalogue match either: the whole screen says it.
    @ViewBuilder
    private var bigState: some View {
        if !searchesSoulseek {
            ResultsEmpty(title: model.errorCode == SearchModel.catalogueOnly ? "Search for it by name" : "Nothing by that name") {
                EmptyView()
            }
        } else if model.status == .failed {
            if model.errorCode == "search-excluded" {
                ResultsEmpty(title: "Soulseek won't search for this") { EmptyView() }
            } else {
                ErrorState(model.error ?? "") { submit(model.query ?? model.text) }
                    .padding(.top, Spacing.s)
            }
        } else {
            ResultsEmpty(title: "Nobody's sharing it right now") {
                KeepLookingButton(query: model.searchedFor ?? model.query ?? "")
            }
        }
    }
}

/// A few words in place of the copies, and at most one button.
private struct InlineState<Action: View>: View {
    let title: String
    var color: Color = .inkSecondary
    @ViewBuilder var action: Action

    init(title: String, color: Color = .inkSecondary, @ViewBuilder action: () -> Action) {
        self.title = title
        self.color = color
        self.action = action()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            Text(title)
                .font(.plex(.body))
                .foregroundStyle(color)
            action
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.xxs)
    }
}

extension InlineState where Action == EmptyView {
    init(title: String, color: Color = .inkSecondary) {
        self.init(title: title, color: color) { EmptyView() }
    }
}

/// Where the copies will be, while Soulseek is asked: rows in the copies' shape, breathing.
private struct CopyPlaceholders: View {
    @State private var dim = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            ForEach(0..<5, id: \.self) { index in
                HStack(spacing: Spacing.s) {
                    RoundedRectangle(cornerRadius: Radius.lg, style: .continuous)
                        .frame(width: CoverSize.row, height: CoverSize.row)
                    VStack(alignment: .leading, spacing: Spacing.xs) {
                        Capsule().frame(width: [150, 118, 170, 132, 104][index], height: 11)
                        Capsule().frame(width: 72, height: 9)
                    }
                    Spacer(minLength: 0)
                    Capsule().frame(width: 58, height: 9)
                }
                .padding(.vertical, Spacing.s)
            }
        }
        .foregroundStyle(Color.ink.opacity(dim ? 0.05 : 0.1)) // colour: skeleton
        .animation(reduceMotion ? nil : .easeInOut(duration: 1.1).repeatForever(autoreverses: true), value: dim)
        .onAppear { dim = true }
        .accessibilityElement()
        .accessibilityLabel("Asking Soulseek")
    }
}

struct SearchMoon: View {
    var size: CGFloat
    var glow = false
    @Environment(SearchModel.self) private var model

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { context in
            MoonView(illumination: model.progress(at: context.date), size: size, glow: glow)
                .animation(.smooth(duration: 0.7), value: model.progress(at: context.date))
        }
        .frame(width: size, height: size)
    }
}

/// An empty search: the shared state layout with a thin moon and the search's own action.
private struct ResultsEmpty<Action: View>: View {
    let title: String
    @ViewBuilder var action: Action

    var body: some View {
        StateLayout(title: title, illumination: 0.08) { action }
            .padding(.top, Spacing.s)
    }
}

/// "Keep looking": the wishlist searches until someone shares a good copy. One name for it
/// everywhere, and a toast says it went (audit S28).
struct KeepLookingButton: View {
    let query: String
    /// The screen's one primary action; otherwise plain glass under something that is.
    var prominent = true
    @Environment(AppModel.self) private var app
    @State private var added = false

    /// The wishlist placeholder's id (WishlistModel.placeholder), where its start is kept.
    private var id: String { StartKey.id(query, "") }

    var body: some View {
        if app.canHunt, !query.isEmpty {
            if let reason = Starts.shared.reason(id) {
                ReasonLine(reason: reason, retry: retry)
            } else if added {
                HStack(spacing: Spacing.xs) {
                    if Starts.shared.isStarting(id) { StartingMark() } else { Image(systemName: "bookmark.fill") }
                    // The toast says where it went; the button turns into what's happening.
                    Text("Looking for it")
                }
                .foregroundStyle(.qualityLossless)
            } else {
                let label = Label("Keep looking", systemImage: "bookmark")
                if prominent {
                    Button(action: add) { label }
                        .buttonStyle(.glassProminent)
                        .controlSize(.large)
                } else {
                    Button(action: add) { label.foregroundStyle(.ink) }
                        .buttonStyle(.glass)
                }
            }
        }
    }

    /// Try again only when it could go now; a refusal says why and stops there.
    private var retry: (() -> Void)? {
        guard Starts.shared.isTransient(id) else { return nil }
        return { add() }
    }

    /// On the wishlist at once; a refusal shows its reason here.
    private func add() {
        app.wishlist.begin(query: query)
        withAnimation(.smooth) { added = true }
        Toasts.shared.show("On your wishlist", action: (title: "See", run: { Router.shared.go(.wishlist) }))
    }
}

// MARK: - Rows

/// One person's folder as a flat row: art with the sharer's initial, the album and its track
/// count, then quality and whether it can start now on the right.
struct CandidateRow: View {
    let candidate: Candidate
    let context: String?
    /// The artist the page is about: copies by them don't repeat the name.
    var knownArtist: String? = nil

    @Environment(AppModel.self) private var app

    /// What the library holds of it, by the server's last answer.
    private var holding: LibraryHolding? {
        app.knownHolding(artist: candidate.parent, album: candidate.title, context: context)
    }

    private var detail: String {
        let tracks = Format.plural(candidate.audioFiles, "track")
        let artist = candidate.parent ?? candidate.username
        if let knownArtist, artist.lowercased() == knownArtist.lowercased() { return tracks }
        return "\(artist), \(tracks)"
    }

    var body: some View {
        HStack(spacing: Spacing.s) {
            CoverArt.folder(artist: candidate.parent, album: candidate.title, context: context, size: CoverSize.row,
                            state: app.coverState(for: candidate, holding: holding))
                .searchZoomSource(candidate.zoomID)
                .overlay(alignment: .bottomTrailing) {
                    SharerMark(username: candidate.username, size: 18).offset(x: 4, y: 4)
                }
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(Format.albumName(candidate.title))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(detail)
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            VStack(alignment: .trailing, spacing: Spacing.hair) {
                QualityMark(candidate)
                    .fontWeight(.semibold)
                status
                    .font(.plex(.caption))
                    .lineLimit(1)
            }
        }
        .padding(.vertical, Spacing.s)
        .overlay(alignment: .bottom) {
            Rectangle().fill(.hairline).frame(height: 0.5).padding(.leading, CoverSize.row + Spacing.s)
        }
        .contentShape(Rectangle())
        .animation(.smooth, value: holding?.owned)
        .task(id: candidate.id) {
            _ = await app.holding(artist: candidate.parent, album: candidate.title, context: context)
        }
    }

    @ViewBuilder
    private var status: some View {
        if let job = app.downloads.job(for: candidate), job.isPlaceholder {
            StartingMark()
        } else if let job = app.downloads.job(for: candidate) {
            switch job.status {
            case .imported: Text("Imported").foregroundStyle(.qualityLossless)
            case .ready: Text("In review").foregroundStyle(.qualityLossless)
            case .failed: Text("Failed").foregroundStyle(.danger)
            case .cancelled: Text("Stopped").foregroundStyle(.inkSecondary)
            default: Text("\(Int((job.progress * 100).rounded()))%").monospacedDigit().foregroundStyle(.statusBusy)
            }
        } else if let reason = app.downloads.reason(for: candidate) {
            ReasonLine(reason: reason)
        } else if LibraryCopy.state(holding, audio: candidate.audio) == .inLibrary {
            // Whether it could start now doesn't matter: the library has it (Apple Music's quiet "Added").
            Text("In library").foregroundStyle(.inkSecondary)
        } else if candidate.freeSlot {
            Text("Ready").foregroundStyle(.qualityLossless)
        } else {
            Text(candidate.queueLength > 0 ? "\(candidate.queueLength) ahead" : "Queued")
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
    }
}

/// A song inside someone's folder: the song, where it's from, and its quality.
struct SongRow: View {
    let hit: SongHit
    let context: String?

    var body: some View {
        HStack(spacing: Spacing.s) {
            CoverArt.folder(artist: hit.candidate.parent, album: hit.candidate.title, context: context, size: CoverSize.small)
                .overlay(alignment: .bottomTrailing) {
                    SharerMark(username: hit.candidate.username, size: 16).offset(x: 4, y: 4)
                }
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(hit.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text([hit.candidate.parent, Format.albumName(hit.candidate.title)].compactMap { $0 }.joined(separator: ", "))
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            QualityMark(label: hit.file.qualityLabel ?? hit.candidate.qualityText, tier: QualityTier(hit.file.quality ?? hit.candidate.quality))
                .fontWeight(.semibold)
        }
        .padding(.vertical, Spacing.xs)
        .overlay(alignment: .bottom) {
            Rectangle().fill(.hairline).frame(height: 0.5).padding(.leading, CoverSize.small + Spacing.s)
        }
        .contentShape(Rectangle())
    }
}

/// The sharer as a small initial in the tertiary ink, like a monogram in Messages (web: SharerAvatar).
struct SharerMark: View {
    let username: String
    var size: CGFloat = 20

    var body: some View {
        Text(username.first.map { String($0).uppercased() } ?? "?")
            .font(.plex(size: size * 0.52, weight: .semibold, relativeTo: .caption2)) // type-scale: fixed
            .foregroundStyle(.ground)
            .frame(width: size, height: size)
            .background(Color.inkTertiary, in: .circle)
            .overlay(Circle().stroke(Color.ground, lineWidth: 2))
            .accessibilityLabel("Shared by \(username)")
    }
}

/// Long-press on a copy: download it now, or hide the person sharing it.
struct CandidateMenu: View {
    let candidate: Candidate
    @Environment(AppModel.self) private var app
    @Environment(SearchModel.self) private var model

    var body: some View {
        let context = model.searchedFor ?? model.query
        if LibraryCopy.libraryAlbum(app.knownHolding(artist: candidate.parent, album: candidate.title, context: context),
                                    audio: candidate.audio) != nil {
            // A tap opens the library's album; this copy is still a long-press away.
            Button {
                model.openCopy = candidate
            } label: {
                Label("See this copy", systemImage: "folder")
            }
        }
        if app.canDownload, app.downloads.job(for: candidate) == nil {
            Button {
                Task {
                    let (app, candidate) = (app, candidate)
                    // Shows in Downloads at once; a refusal stays on the row with its reason.
                    let start = { _ = app.downloads.begin(candidate) }
                    let holding = await app.holding(artist: candidate.parent, album: candidate.title, context: model.searchedFor ?? model.query)
                    if LibraryCopy.needsConfirm(holding, candidate: candidate, files: candidate.audio) {
                        model.repeatDownload = RepeatDownload(album: Format.albumName(candidate.title), fact: LibraryCopy.fact(holding)) { start() }
                    } else {
                        start()
                    }
                }
            } label: {
                Label("Download for review", systemImage: "arrow.down.to.line")
            }
        }
        Button {
            withAnimation(.smooth) { model.setHidden(candidate.username, true) }
        } label: {
            Label("Hide results from \(candidate.username)", systemImage: "eye.slash")
        }
    }
}

// MARK: - Filters

/// Sort, quality, ready-now and format in one glass menu instead of a rail of chips.
struct ResultFilterMenu: View {
    @Environment(SearchModel.self) private var model

    var body: some View {
        @Bindable var model = model
        Menu {
            Picker("Sort", selection: $model.sort) {
                ForEach(SearchModel.Sort.allCases) { Text($0.label).tag($0) }
            }
            Section("Quality") {
                Picker("Quality", selection: $model.tier) {
                    Text("Every quality").tag(QualityTier?.none)
                    ForEach([QualityTier.hiRes, .lossless, .lossy], id: \.self) { tier in
                        if let count = model.tierCounts[tier], count > 0 || model.tier == tier {
                            Text("\(tier.name) \(count)").tag(QualityTier?.some(tier))
                        }
                    }
                }
                .pickerStyle(.inline)
                Toggle("Ready now", systemImage: "bolt", isOn: $model.readyOnly)
            }
            if model.codecCounts.count >= 2 {
                Section("Format") {
                    ForEach(model.codecCounts, id: \.self) { codec in
                        Toggle(codec.displayName, isOn: Binding(
                            get: { model.codecs.contains(codec) },
                            set: { on in
                                if on { model.codecs.insert(codec) } else { model.codecs.remove(codec) }
                            }))
                    }
                }
            }
            // Who's hidden, in the same menu (audit S24): Show brings their results back, with Undo.
            if !model.hidden.isEmpty {
                Section {
                    Menu {
                        ForEach(model.hidden.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }, id: \.self) { name in
                            Button("Show \(name)", systemImage: "eye") { show(name) }
                                .menuActionDismissBehavior(.enabled)
                        }
                    } label: {
                        Label("Hidden \(model.hidden.count)", systemImage: "eye.slash")
                    }
                }
            }
            if model.filtersActive {
                Button("Clear filters", systemImage: "xmark.circle") { model.clearFilters() }
            }
        } label: {
            Image(systemName: model.filtersActive
                  ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
                .foregroundStyle(model.filtersActive ? Color.brand : Color.ink)
        }
        .menuActionDismissBehavior(.disabled)
        .accessibilityLabel("Filters")
        // A filter moved, not a result arriving: results stream in and mustn't buzz.
        .sensoryFeedback(.selection, trigger: filterState)
    }

    private func show(_ name: String) {
        let model = model
        withAnimation(.smooth) { model.setHidden(name, false) }
        Haptics.impact()
        Toasts.shared.show("Showing \(name)", action: (title: "Undo", run: {
            withAnimation(.smooth) { model.setHidden(name, true) }
        }))
    }

    private var filterState: [String] {
        ["\(model.sort)", String(describing: model.tier), "\(model.readyOnly)", "\(model.codecs.count)"]
    }
}

private struct ClearFiltersButton: View {
    @Environment(SearchModel.self) private var model

    var body: some View {
        // Hidden people stay hidden (the Filters menu shows them again), so this only
        // shows when it has something to clear.
        if model.filtersActive {
            Button("Clear filters") { model.clearFilters() }
                .buttonStyle(.glass)
        }
    }
}

extension SearchModel {
    func clearFilters() {
        tier = nil
        readyOnly = false
        codecs = []
        filterText = ""
        sort = .quality
    }
}

extension Codec {
    var displayName: String {
        switch self {
        case .flac: "FLAC"
        case .alac: "ALAC"
        case .wav: "WAV"
        case .aiff: "AIFF"
        case .mp3: "MP3"
        case .aac: "AAC"
        case .opus: "Opus"
        case .vorbis: "Vorbis"
        case .unknown: "Other"
        }
    }
}

/// Music services by name (web: providerName).
enum ProviderName {
    static func of(_ provider: String) -> String {
        switch provider.lowercased() {
        case "soulseek": "Soulseek"
        case "qobuz": "Qobuz"
        case "tidal": "Tidal"
        case "deezer": "Deezer"
        case "youtube-music", "youtube": "YouTube Music"
        case "soundcloud", "sound-cloud": "SoundCloud"
        case "bandcamp": "Bandcamp"
        case "spotify": "Spotify"
        case "apple-music", "apple": "Apple Music"
        case "musicbrainz": "MusicBrainz"
        default: provider.capitalized
        }
    }
}
