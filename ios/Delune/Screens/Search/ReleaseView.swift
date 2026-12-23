import SwiftUI

/// One person's copy of a release, in Apple Music's order: the big cover, the title, one line of
/// facts, Download, then every track to tick. Everything else is under ⋯ (spec A10).
struct ReleaseView: View {
    let candidate: Candidate
    let context: String?

    @Environment(AppModel.self) private var app
    /// The search it came from, for hiding someone's results; none when pushed from elsewhere.
    @Environment(SearchModel.self) private var model: SearchModel?
    @State private var artwork: Artwork?
    /// The sharer's page, pushed from ⋯.
    @State private var sharer: String?
    @State private var holding: LibraryHolding?
    /// Audio paths ticked to download.
    @State private var selected: Set<String> = []
    @State private var starting = false
    @State private var problem: String?
    @State private var repeatDownload: RepeatDownload?
    @State private var wished = false
    /// A note for the request, written from ⋯ by someone who may only ask.
    @State private var note = ""
    @State private var writingNote = false

    private var job: DownloadJob? { app.downloads.job(for: candidate) }
    private var audio: [CandidateFile] { candidate.audio }
    private var others: [CandidateFile] { candidate.files.filter { !$0.audio } }
    private var albumTitle: String { artwork?.album ?? Format.albumName(candidate.title) }
    private var artistName: String? { artwork?.artist ?? candidate.parent }
    private var allTicked: Bool { selected.count == audio.count }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                facts
                // Apple Music's order: the one action sits under the facts, above the tracks.
                actionBar
                tracklist
            }
            .padding(.bottom, Spacing.end)
        }
        .scrollIndicators(.hidden)
        .background { ReleaseGlow(artist: candidate.parent, album: candidate.title, context: context) }
        .nightSky()
        .detailPage(albumTitle)
        .toolbar(.hidden, for: .tabBar)
        .toolbar { toolbar }
        .task { await FollowsModel.shared.refreshIfStale() }
        .repeatDownloadConfirm($repeatDownload)
        .alert("Add a note", isPresented: $writingNote) {
            TextField("Note", text: $note)
            Button("Done") {}
        }
        .navigationDestination(item: $sharer) { SharerPage(username: $0) }
        .task(id: candidate.id) { await load() }
    }

    private func load() async {
        selected = Set(audio.map(\.path))
        let (artist, album, context, app) = (candidate.parent, candidate.title, context, app)
        // Same lookup (and cache entry) as the cover's.
        artwork = await ArtworkCache.shared.lookup(artist: artist, album: album, context: context) {
            do {
                let found = try await app.api { try await $0.artwork(artist: artist, album: album, context: context) }
                return .some(found)
            } catch {
                return nil
            }
        }
        let found = await app.holding(artist: artist, album: album, context: context)
        withAnimation(.smooth) {
            holding = found
            // Owning part of it: start with just the missing tracks ticked.
            if let found, found.owned, !missing.isEmpty, missing.count < audio.count {
                selected = Set(missing.map(\.path))
            }
        }
        if DemoMode.screen == .releaseRepeat {
            try? await Task.sleep(for: .milliseconds(600))
            confirmThenDownload()
        }
    }

    // MARK: Hero

    private var hero: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.folder(artist: candidate.parent, album: candidate.title, context: context, cornerRadius: Radius.xxl,
                            state: app.coverState(for: candidate, holding: holding))
                .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
                .padding(.top, Spacing.s)
            Text(albumTitle)
                .font(.plex(.title, weight: .bold))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.75)
                .padding(.top, Spacing.xl)
            if let artistName {
                NavigationLink(value: SearchRoute.artist(artistName)) {
                    Text(artistName)
                        .font(.plex(.headline, weight: .regular))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.top, Spacing.hair)
            }
        }
        .padding(.horizontal, Spacing.page)
    }

    // MARK: Facts

    /// One line: the quality, how long and big, whether it can start now, and +N when it fills in
    /// tracks the library is missing. A warning when most earlier downloads from them failed. Who
    /// shares it, and how fast, is under ⋯.
    private var facts: some View {
        let parts = [candidate.durationSecs.flatMap { $0 > 0 ? SearchFormat.length($0) : nil }, Format.bytes(candidate.totalBytes)]
            .compactMap { $0 }
        let quality = (candidate.qualityLabel ?? "Unknown quality") + (candidate.mixedQuality ? " or better" : "")
        let availability = candidate.freeSlot ? "Ready" : "\(candidate.queueLength) ahead"
        return HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            if peerMostlyFailed, let peer = candidate.peer {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.danger)
                    .accessibilityLabel("\(peer.filesFailed) of \(peer.filesDone + peer.filesFailed) files from \(candidate.username) failed before")
            }
            Text("\(Text(quality).fontWeight(.semibold).foregroundStyle(candidate.tier.color)), \(parts.joined(separator: ", ")), \(Text(availability).foregroundStyle(candidate.freeSlot ? Color.qualityLossless : Color.inkSecondary))")
                .foregroundStyle(.inkSecondary)
                .monospacedDigit()
                .lineLimit(2)
                .accessibilityHint(SearchFormat.quality(candidate.quality))
            if fillsIn > 0 {
                Text("+\(fillsIn)")
                    .font(.plex(.body, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(.statusGood)
                    .accessibilityLabel("Fills in \(Format.plural(fillsIn, "missing track"))")
            }
        }
        .font(.plex(.body))
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.xs)
    }

    private var peerMostlyFailed: Bool {
        guard let peer = candidate.peer else { return false }
        return peer.filesFailed > peer.filesDone
    }

    /// Tracks this copy adds to an album the library has part of.
    private var fillsIn: Int {
        guard let holding, holding.owned, !missing.isEmpty, missing.count < audio.count else { return 0 }
        return missing.count
    }

    // MARK: Tracks

    /// Audio the library doesn't have yet (all of it when the album isn't there).
    private var missing: [CandidateFile] { LibraryCopy.missing(audio, in: holding) }

    private var tracklist: some View {
        let missingPaths = Set(missing.map(\.path))
        let owned = holding?.owned == true
        return VStack(spacing: 0) {
            ForEach(Array(audio.enumerated()), id: \.element.path) { index, file in
                let on = selected.contains(file.path)
                Button {
                    toggle(file)
                } label: {
                    HStack(spacing: Spacing.s) {
                        Image(systemName: on ? "checkmark.circle.fill" : "circle")
                            .font(.glyph(.section))
                            .foregroundStyle(on ? Color.brand : Color.inkTertiary)
                            .contentTransition(.symbolEffect(.replace))
                        TrackLine(number: index + 1, title: Format.trackTitle(file.name), duration: file.durationSecs,
                                  dimmed: owned && !missingPaths.contains(file.path)) {
                            if owned && !missingPaths.contains(file.path) {
                                Image(systemName: "checkmark.circle")
                                    .font(.glyph(.footnote))
                                    .foregroundStyle(.qualityLossless)
                            } else if owned {
                                Text("Missing")
                                    .font(.plex(.footnote, weight: .medium))
                                    .foregroundStyle(.warning)
                            }
                        }
                    }
                    .opacity(on ? 1 : 0.5)
                }
                .buttonStyle(.plain)
                .disabled(job != nil)
                .sensoryFeedback(.selection, trigger: on)
                .contextMenu {
                    if app.canDownload, job == nil {
                        Button {
                            selected = [file.path]
                            confirmThenDownload()
                        } label: {
                            Label("Download just this", systemImage: "arrow.down.to.line")
                        }
                    }
                }
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.xl)
    }

    private func toggle(_ file: CandidateFile) {
        if selected.contains(file.path) { selected.remove(file.path) } else { selected.insert(file.path) }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            MoreMenu {
                if job == nil, app.canDownload, !allTicked {
                    Button {
                        withAnimation(.smooth) { selected = Set(audio.map(\.path)) }
                    } label: {
                        Label("Every track", systemImage: "checklist.checked")
                    }
                    Divider()
                }
                if job == nil, !app.canDownload, app.canRequest {
                    Button {
                        writingNote = true
                    } label: {
                        Label(note.isEmpty ? "Add a note" : "Edit the note", systemImage: "text.bubble")
                    }
                    Divider()
                }
                if app.canHunt, let artistName {
                    Button {
                        wish(artist: artistName)
                    } label: {
                        Label(wished ? "On your wishlist" : "Add to wishlist", systemImage: wished ? "bookmark.fill" : "bookmark")
                    }
                    .disabled(wished)
                    FollowMenuItems(artist: artistName, album: albumTitle)
                    Divider()
                }
                Button {
                    // Their shares push here, in this stack (Apple Music's artist link does).
                    sharer = candidate.username
                } label: {
                    Label(candidate.username, systemImage: "person")
                    if let speed = SearchFormat.speed(candidate.avgSpeed) { Text(speed) }
                }
                if let model {
                    if model.hidden.contains(candidate.username) {
                        Button {
                            model.setHidden(candidate.username, false)
                        } label: {
                            Label("Show \(candidate.username)'s results again", systemImage: "eye")
                        }
                    } else {
                        Button {
                            model.setHidden(candidate.username, true)
                            Haptics.impact()
                        } label: {
                            Label("Hide results from \(candidate.username)", systemImage: "eye.slash")
                        }
                    }
                }
                if !others.isEmpty {
                    Section {
                        ForEach(others, id: \.path) { file in
                            Button {} label: {
                                Label(file.name, systemImage: Self.isImage(file.name) ? "photo" : "doc")
                                Text(Format.bytes(file.size))
                            }
                            .disabled(true)
                        }
                    }
                }
            }
        }
    }

    private static func isImage(_ name: String) -> Bool {
        ["jpg", "jpeg", "png", "webp", "gif"].contains((name as NSString).pathExtension.lowercased())
    }

    private func wish(artist: String) {
        let query = "\(artist) \(albumTitle)"
        let cover = artwork?.cover
        Task {
            do {
                try await app.wishlist.add(query: query, cover: cover)
                wished = true
                Haptics.success()
                Toasts.shared.show("On your wishlist", action: ("See", { Router.shared.go(.wishlist) }))
            } catch {
                Toasts.shared.error(APIError.message(error))
            }
        }
    }

    // MARK: The action

    @ViewBuilder
    private var actionBar: some View {
        VStack(spacing: Spacing.xs) {
            if let job {
                JobProgressCard(job: job, album: AlbumHit(title: albumTitle, artist: artistName ?? ""))
            } else if app.canDownload {
                StickyActionButton(
                    title: downloadTitle, systemImage: "arrow.down.to.line", isEnabled: !selected.isEmpty,
                    isWorking: starting
                ) {
                    confirmThenDownload()
                }
                if let problem {
                    Text(problem)
                        .font(.plex(.footnote))
                        .foregroundStyle(.danger)
                        .multilineTextAlignment(.center)
                }
            } else if app.canRequest {
                // The one Ask for it, with this copy and the note from ⋯.
                AskForItButton(artist: artistName ?? "", album: albumTitle, cover: artwork?.cover,
                               download: DownloadJobRequest(candidate: candidate), qualityLabel: candidate.qualityLabel,
                               note: note)
            } else {
                Text("Downloading isn't turned on for your account.")
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, Spacing.s)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.group)
    }

    private var downloadTitle: String {
        if selected.isEmpty { return "Pick a track" }
        if allTicked { return "Download" }
        return "Download \(selected.count) of \(audio.count)"
    }

    /// Every picked track already in the library, at this quality or better: ask first.
    private func confirmThenDownload() {
        let picked = audio.filter { selected.contains($0.path) }
        if LibraryCopy.needsConfirm(holding, candidate: candidate, files: picked) {
            repeatDownload = RepeatDownload(album: albumTitle, fact: LibraryCopy.fact(holding), start: download)
        } else {
            download()
        }
    }

    private func download() {
        starting = true
        problem = nil
        // Picked tracks go with every picture, cue and log in the folder.
        let files: [CandidateFile]? = allTicked ? nil : audio.filter { selected.contains($0.path) } + others
        Task {
            defer { starting = false }
            do {
                _ = try await app.downloads.start(candidate, files: files)
                Haptics.success()
            } catch {
                problem = APIError.message(error)
                Haptics.error()
            }
        }
    }
}

/// A soft wash of the cover's colour behind the top of the page.
private struct ReleaseGlow: View {
    let artist: String?
    let album: String
    let context: String?

    var body: some View {
        GeometryReader { proxy in
            CoverArt.folder(artist: artist, album: album, context: context, cornerRadius: 0)
                .frame(width: proxy.size.width * 1.4)
                .blur(radius: 80)
                .opacity(0.35)
                .offset(x: -proxy.size.width * 0.2, y: -proxy.size.width * 0.35)
                .mask(LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .init(x: 0.5, y: 0.55)))
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// A download in flight, where the Download button was: a flat row with a ring for progress. Its
/// button opens the download's sheet over this page while it's on its way, its review once it's
/// ready, and the album once it's in the library (Apple Music turns Get into Play).
struct JobProgressCard: View {
    let job: DownloadJob
    /// The album it's of, for Open album once it's imported.
    var album: AlbumHit? = nil

    @State private var showing: DownloadJob?

    var body: some View {
        HStack(spacing: Spacing.s) {
            ZStack {
                Circle().stroke(Color.ink.opacity(0.15), lineWidth: 3)
                Circle()
                    .trim(from: 0, to: job.status == .imported || job.status == .ready ? 1 : max(0.02, job.progress))
                    .stroke(job.status == .failed ? Color.danger : job.status == .imported || job.status == .ready ? Color.statusGood : Color.ink, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .animation(.smooth, value: job.progress)
                if job.status == .imported || job.status == .ready {
                    Image(systemName: "checkmark").font(.glyph(.caption, weight: .bold)).foregroundStyle(.statusGood)
                }
            }
            .frame(width: 26, height: 26)
            Text(JobDescription.describe(job))
                .font(.plex(.detail))
                .foregroundStyle(.ink)
                .lineLimit(2)
            Spacer(minLength: Spacing.xs)
            action
                .font(.plex(.bodyMedium))
                .buttonStyle(.borderless)
                .foregroundStyle(.brand)
        }
        .padding(.vertical, Spacing.xs)
        .glassSheet(item: $showing, detents: [.medium, .large]) { shown in
            JobSheet(jobID: shown.id, fallback: shown)
        }
    }

    @ViewBuilder
    private var action: some View {
        switch job.status {
        case .ready:
            Button("Review") { Router.shared.openReview(job.id) }
        case .imported:
            if let album, !album.title.isEmpty {
                NavigationLink("Open album", value: SearchRoute.album(album))
            }
        default:
            Button("Progress") { showing = job }
        }
    }
}

/// Someone's shares pushed in the stack that asked (a copy's ⋯), not the Soulseek tab: what it
/// opens from there pushes here too.
private struct SharerPage: View {
    let username: String

    @State private var model: SoulseekModel = {
        let model = SoulseekModel()
        model.pushesHere = true
        return model
    }()
    @Namespace private var zoom

    var body: some View {
        SoulseekUserView(username: username, zoom: zoom)
            .environment(model)
            .navigationDestination(item: $model.pushedHere) { route in
                Group {
                    switch route {
                    case .user(let name): SharerPage(username: name)
                    case .conversation(let name): ConversationView(username: name)
                    case .room(let name): RoomChatView(name: name)
                    case .release(let candidate, let context): ReleaseView(candidate: candidate, context: context)
                    case .sharedCopy(let name, let folder): SharedCopyView(username: name, folder: folder, zoom: zoom)
                    }
                }
                .environment(model)
            }
    }
}
