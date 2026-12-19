import SwiftUI

/// What a search found: the words as a big title with the moon filling as answers arrive, the
/// artist they name, Deezer's albums, single songs, then everyone's copies (spec A3).
struct SearchResults: View {
    let submit: (String) -> Void

    @Environment(AppModel.self) private var app
    @Environment(SearchModel.self) private var model

    var body: some View {
        @Bindable var model = model
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                header
                if waitingForFirstAnswer {
                    RisingMoon()
                        .transition(.asymmetric(insertion: .opacity, removal: .identity))
                } else {
                    bodyContent
                }
            }
            .padding(.bottom, 80)
        }
        .scrollDismissesKeyboard(.immediately)
        .safeAreaInset(edge: .bottom) {
            if model.correctedFrom != nil, let fixed = model.query {
                FixedBar(fixed: fixed) {
                    Haptics.light()
                    model.undoFix()
                }
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.smooth, value: model.visible.count)
        .animation(.smooth, value: model.status)
        .animation(.smooth, value: model.correctedFrom)
        .repeatDownloadConfirm($model.repeatDownload)
    }

    private var waitingForFirstAnswer: Bool {
        model.status == .running && model.candidates.isEmpty
    }

    // MARK: Header

    private var header: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            Text(title)
                .font(.plex(size: 30, weight: .bold, relativeTo: .largeTitle))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.8)
            if let facts = linkFacts {
                Text(facts)
                    .font(.plex(size: 17, weight: .regular, relativeTo: .body))
                    .foregroundStyle(Color.ink.opacity(0.85))
            }
            if !waitingForFirstAnswer, !model.statusLine.isEmpty {
                HStack(spacing: Spacing.xs) {
                    SearchMoon(size: 18)
                    Text(model.statusLine)
                        .font(.plex(.detail))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .contentTransition(.numericText())
                }
            }
            if let target = model.bestCopyTarget, !waitingForFirstAnswer {
                BestCopyButton(artist: target.artist, album: target.album, year: target.year, cover: target.cover)
                    .padding(.top, Spacing.s)
            }
            if let link = model.resolved, !waitingForFirstAnswer {
                ResolvedLinkActions(link: link, url: model.query ?? model.text,
                                    nothingFound: model.status == .done && model.candidates.isEmpty)
                    .padding(.top, Spacing.xs)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.m)
    }

    private var title: String {
        if let link = model.resolved { return link.title }
        if SearchModel.looksLikeLink(model.query ?? "") { return "Reading that link" }
        return model.query ?? ""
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
        if model.status == .failed {
            failure
        } else if model.status == .done && model.candidates.isEmpty {
            nothingFound
        } else {
            artistRow
            kindPicker
            switch model.kind {
            case .all:
                albumStrip
                songs(limit: 4)
                copies(showHeader: true)
            case .albums:
                copies(showHeader: false)
            case .songs:
                songs(limit: nil)
            }
        }
    }

    @ViewBuilder
    private var artistRow: some View {
        if let artist = model.artist, model.resolved == nil {
            NavigationLink(value: SearchRoute.artist(artist.name)) {
                HStack(spacing: Spacing.m) {
                    CoverArt(artist.picture, size: 56, cornerRadius: 28)
                        .shadow(color: .black.opacity(0.35), radius: 8, y: 4)
                    Text(artist.name)
                        .font(.plex(size: 18, weight: .semibold, relativeTo: .headline))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(.inkTertiary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xl)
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
        if !model.albums.isEmpty {
            Text(model.artist.map { "\($0.name)\u{2019}s albums" } ?? "Albums")
                .font(.plex(size: 19, weight: .semibold, relativeTo: .title3))
                .foregroundStyle(.ink)
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.xl)
                .padding(.bottom, Spacing.s)
            Shelf {
                ForEach(model.albums) { album in
                    NavigationLink(value: SearchRoute.album(album)) {
                        AlbumTile(cover: album.cover, title: album.title, artist: album.artist, zoomID: album.zoomID, width: 132) {
                            HStack(spacing: 4) {
                                Text(album.artist)
                                if let year = album.year {
                                    Text(String(year)).foregroundStyle(.inkTertiary)
                                }
                            }
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    @ViewBuilder
    private func songs(limit: Int?) -> some View {
        let hits = limit.map { Array(model.tracks.prefix($0)) } ?? model.tracks
        if !hits.isEmpty {
            if limit != nil { sectionTitle("Songs") } else { Color.clear.frame(height: Spacing.m) }
            VStack(spacing: 0) {
                ForEach(hits) { hit in
                    NavigationLink(value: SearchRoute.release(hit.candidate.narrowed(to: hit.file))) {
                        SongRow(hit: hit, context: model.searchedFor ?? model.query)
                    }
                    .buttonStyle(.plain)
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
            if let limit, model.tracks.count > limit {
                Button {
                    model.kind = .songs
                } label: {
                    HStack(spacing: 4) {
                        Text("All \(model.tracks.count) copies of these songs")
                        Image(systemName: "chevron.right").font(.system(size: 12, weight: .semibold))
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                }
                .buttonStyle(.plain)
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.xs)
            }
        }
    }

    @ViewBuilder
    private func copies(showHeader: Bool) -> some View {
        if model.visible.isEmpty {
            VStack(spacing: Spacing.m) {
                Text("No results match these filters")
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
                ClearFiltersButton()
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, Spacing.section)
        } else {
            if showHeader { sectionTitle("Copies on Soulseek") } else { Color.clear.frame(height: Spacing.m) }
            ForEach(model.visible) { candidate in
                NavigationLink(value: SearchRoute.release(candidate)) {
                    CandidateRow(candidate: candidate, context: model.searchedFor ?? model.query)
                }
                .buttonStyle(.plain)
                .contextMenu { CandidateMenu(candidate: candidate) }
                .padding(.horizontal, Spacing.page)
            }
        }
    }

    private func sectionTitle(_ text: String) -> some View {
        Text(text)
            .font(.plex(size: 19, weight: .semibold, relativeTo: .title3))
            .foregroundStyle(.ink)
            .accessibilityAddTraits(.isHeader)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xl)
            .padding(.bottom, Spacing.xxs)
    }

    // MARK: Nothing, or a failure

    @ViewBuilder
    private var failure: some View {
        if model.errorCode == "search-excluded" {
            ResultsEmpty(title: "Soulseek won't search for this") {
                if let artist = model.artist {
                    NavigationLink(value: SearchRoute.artist(artist.name)) {
                        Text("See \(artist.name)\u{2019}s albums")
                    }
                    .buttonStyle(.glassProminent)
                }
            }
        } else {
            ErrorState(model.error ?? "") { submit(model.query ?? model.text) }
                .padding(.top, Spacing.s)
        }
    }

    @ViewBuilder
    private var nothingFound: some View {
        let shown = model.resolved?.title ?? model.query ?? ""
        if let artist = model.artist, (artist.listeners ?? 0) > 100_000, model.resolved == nil {
            // A well-known artist with nobody answering: Soulseek quietly drops some names.
            ResultsEmpty(title: "Nothing on Soulseek") {
                NavigationLink(value: SearchRoute.artist(artist.name)) {
                    Text("See \(artist.name)\u{2019}s albums")
                }
                .buttonStyle(.glassProminent)
            }
        } else {
            ResultsEmpty(title: "Nobody's sharing it right now") {
                KeepLookingButton(query: model.searchedFor ?? model.query ?? "")
            }
        }
    }
}

/// The moon for a search: waxes while it runs, full when it's done.
/// The search fixed a typo: what it searched for instead, and a way back to the words as typed.
struct FixedBar: View {
    let fixed: String
    let undo: () -> Void

    var body: some View {
        HStack(spacing: Spacing.xs) {
            Text("Fixed to \(fixed)")
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .lineLimit(1)
            Spacer(minLength: Spacing.xs)
            Button(action: undo) {
                Label("Undo", systemImage: "arrow.uturn.backward")
                    .font(.plex(size: 15, weight: .semibold, relativeTo: .body))
            }
            .buttonStyle(.plain)
            .foregroundStyle(Color.brand)
            .padding(.horizontal, Spacing.s)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .padding(.leading, 18)
        .padding(.trailing, Spacing.xs)
        .frame(height: 48)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, Spacing.page)
        .padding(.bottom, Spacing.s)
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

/// Before anyone answers: one big moon filling up, and what's happening in a few words.
private struct RisingMoon: View {
    @Environment(SearchModel.self) private var model

    var body: some View {
        VStack(spacing: Spacing.xl) {
            SearchMoon(size: 168, glow: true)
            Text(model.statusLine)
                .font(.plex(.body))
                .foregroundStyle(.inkSecondary)
                .multilineTextAlignment(.center)
                .phaseAnimator([1.0, 0.55]) { view, opacity in
                    view.opacity(opacity)
                } animation: { _ in .easeInOut(duration: 1.2) }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.xxl)
        .padding(.top, 72)
        .accessibilityElement(children: .combine)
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

/// "Keep looking for it": the wishlist searches until someone shares a good copy.
struct KeepLookingButton: View {
    let query: String
    @Environment(AppModel.self) private var app
    @State private var state: Phase = .idle

    enum Phase { case idle, working, added, failed(String) }

    var body: some View {
        if app.canHunt, !query.isEmpty {
            switch state {
            case .added:
                VStack(spacing: Spacing.s) {
                    Label("On your wishlist", systemImage: "bookmark.fill")
                        .foregroundStyle(.qualityLossless)
                    Button("See the wishlist") { Router.shared.go(.wishlist) }
                        .buttonStyle(.glass)
                }
            case .failed(let message):
                VStack(spacing: Spacing.s) {
                    Text(message).foregroundStyle(.danger)
                    Button("Try again", action: add).buttonStyle(.glass)
                }
            default:
                Button(action: add) {
                    HStack(spacing: 6) {
                        if case .working = state { ProgressView().tint(.onBrand) } else { Image(systemName: "bookmark") }
                        Text("Keep looking for it")
                    }
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
            }
        }
    }

    private func add() {
        state = .working
        Task {
            do {
                try await app.wishlist.add(query: query)
                withAnimation(.smooth) { state = .added }
                Haptics.success()
            } catch {
                state = .failed(APIError.message(error))
                Haptics.error()
            }
        }
    }
}

// MARK: - Rows

/// One person's folder: art with the sharer's initial, what it is, and how good a copy it is.
/// The tier's colour runs down the left edge.
struct CandidateRow: View {
    let candidate: Candidate
    let context: String?

    @Environment(AppModel.self) private var app
    @State private var holding: LibraryHolding?

    var body: some View {
        HStack(spacing: 14) {
            CoverArt.folder(artist: candidate.parent, album: candidate.title, context: context, size: 64,
                            state: app.coverState(for: candidate, holding: holding))
                .searchZoomSource(candidate.zoomID)
                .overlay(alignment: .bottomTrailing) {
                    SharerMark(username: candidate.username).offset(x: 5, y: 5)
                }
            VStack(alignment: .leading, spacing: 2) {
                Text(Format.albumName(candidate.title))
                    .font(.plex(size: 15.5, weight: .medium, relativeTo: .body))
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text(candidate.parent ?? candidate.username)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                HStack(spacing: 10) {
                    QualityMark(candidate)
                        .fontWeight(.semibold)
                    Text(Format.plural(candidate.audioFiles, "track"))
                        .font(.plex(.caption))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                    Spacer(minLength: 4)
                    status
                        .font(.plex(size: 12, weight: .medium, relativeTo: .caption))
                        .lineLimit(1)
                }
                .padding(.top, 2)
            }
        }
        .padding(.vertical, 10)
        .padding(.leading, 12)
        .overlay(alignment: .leading) {
            Capsule()
                .fill(candidate.tier.color.opacity(0.8))
                .frame(width: 3)
                .padding(.vertical, 20)
        }
        .contentShape(Rectangle())
        .task(id: candidate.id) {
            let found = await app.holding(artist: candidate.parent, album: candidate.title, context: context)
            withAnimation(.smooth) { holding = found }
        }
    }

    @ViewBuilder
    private var status: some View {
        if let job = app.downloads.job(for: candidate) {
            switch job.status {
            case .imported: Text("Imported").foregroundStyle(.qualityLossless)
            case .ready: Text("In review").foregroundStyle(.qualityLossless)
            case .failed: Text("Failed").foregroundStyle(.danger)
            case .cancelled: Text("Stopped").foregroundStyle(.inkSecondary)
            default: Text("\(Int((job.progress * 100).rounded()))%").monospacedDigit().foregroundStyle(.brand)
            }
        } else if candidate.freeSlot {
            Text("Ready").foregroundStyle(.qualityLossless)
        } else {
            Text(candidate.queueLength > 0 ? "\(candidate.queueLength) ahead" : "Queued")
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
    }
}

/// A song inside someone's folder.
struct SongRow: View {
    let hit: SongHit
    let context: String?

    var body: some View {
        HStack(spacing: Spacing.s) {
            CoverArt.folder(artist: hit.candidate.parent, album: hit.candidate.title, context: context, size: CoverSize.small)
                .overlay(alignment: .bottomTrailing) {
                    SharerMark(username: hit.candidate.username, size: 16).offset(x: 4, y: 4)
                }
            VStack(alignment: .leading, spacing: 2) {
                Text(hit.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text([hit.candidate.parent, Format.albumName(hit.candidate.title)].compactMap { $0 }.joined(separator: ", "))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            VStack(alignment: .trailing, spacing: 2) {
                QualityMark(label: hit.file.qualityLabel ?? hit.candidate.qualityText, tier: QualityTier(hit.file.quality ?? hit.candidate.quality))
                Text(Format.bytes(hit.file.size))
                    .font(.plex(.footnote))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
        }
        .padding(.vertical, 9)
        .contentShape(Rectangle())
    }
}

/// The sharer as a small coloured initial, the same colour for the same person everywhere.
struct SharerMark: View {
    let username: String
    var size: CGFloat = 20

    var body: some View {
        Text(username.first.map { String($0).uppercased() } ?? "?")
            .font(.plex(size: size * 0.52, weight: .semibold, relativeTo: .caption2))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Self.colour(for: username), in: .circle)
            .overlay(Circle().stroke(Color.ground, lineWidth: 2))
            .accessibilityLabel("Shared by \(username)")
    }

    /// Web: hue = (hash * 31 + code point) mod 360 over the name.
    static func colour(for username: String) -> Color {
        var hash = 0
        for scalar in username.unicodeScalars { hash = (hash * 31 + Int(scalar.value)) % 360 }
        return Color(hue: Double(hash) / 360, saturation: 0.45, brightness: 0.68)
    }
}

/// Long-press on a copy: download it now, or hide the person sharing it.
struct CandidateMenu: View {
    let candidate: Candidate
    @Environment(AppModel.self) private var app
    @Environment(SearchModel.self) private var model

    var body: some View {
        if app.canDownload, app.downloads.job(for: candidate) == nil {
            Button {
                Task {
                    let (app, candidate) = (app, candidate)
                    let start = {
                        Task {
                            do {
                                _ = try await app.downloads.start(candidate)
                                Haptics.success()
                            } catch {
                                Haptics.error()
                            }
                        }
                    }
                    let holding = await app.holding(artist: candidate.parent, album: candidate.title, context: model.searchedFor ?? model.query)
                    if LibraryCopy.needsConfirm(holding, candidate: candidate, files: candidate.audio) {
                        model.repeatDownload = RepeatDownload(album: Format.albumName(candidate.title), fact: LibraryCopy.fact(holding)) { _ = start() }
                    } else {
                        _ = start()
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
    @State private var showHidden = false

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
            if !model.hidden.isEmpty {
                Section {
                    Button {
                        showHidden = true
                    } label: {
                        Label("Hidden people \(model.hidden.count)", systemImage: "eye.slash")
                    }
                    .menuActionDismissBehavior(.enabled)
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
        .task(id: model.hidden.count) {
            if DemoMode.screen == .hiddenPeople, !model.hidden.isEmpty { showHidden = true }
        }
        .sheet(isPresented: $showHidden) {
            HiddenPeopleView()
                .environment(model)
                .presentationDetents([.medium, .large])
        }
        .sensoryFeedback(.selection, trigger: model.visible.count)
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
