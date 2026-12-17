import SwiftUI

/// One person's copy of a release: the big cover, the facts, every track to tick, and Download
/// pinned on glass at the bottom (spec A10).
struct ReleaseView: View {
    let candidate: Candidate
    let context: String?

    @Environment(AppModel.self) private var app
    @Environment(SearchModel.self) private var model
    @State private var artwork: Artwork?
    @State private var holding: LibraryHolding?
    /// Audio paths ticked to download.
    @State private var selected: Set<String> = []
    @State private var starting = false
    @State private var problem: String?
    @State private var confirmingDuplicate = false
    @State private var wished = false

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
                notes
                followRow
                tracklist
                otherFiles
            }
            .padding(.bottom, Spacing.xl)
        }
        .scrollIndicators(.hidden)
        .background { ReleaseGlow(artist: candidate.parent, album: candidate.title, context: context) }
        .nightSky()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar { toolbar }
        .safeAreaInset(edge: .bottom, spacing: 0) { actionBar.bottomScrim() }
        .confirmationDialog("", isPresented: $confirmingDuplicate, titleVisibility: .hidden) {
            Button("Download anyway") { download() }
            Button("Keep mine", role: .cancel) {}
        } message: {
            Text(duplicateMessage)
        }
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
        let found = try? await app.api { try await $0.libraryAlbum(artist: artist, album: album, context: context) }
        withAnimation(.smooth) {
            holding = found
            // Owning part of it: start with just the missing tracks ticked.
            if let found, found.owned, !missing.isEmpty, missing.count < audio.count {
                selected = Set(missing.map(\.path))
            }
        }
    }

    // MARK: Hero

    private var hero: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.folder(artist: candidate.parent, album: candidate.title, context: context, cornerRadius: Radius.xxl,
                            state: app.coverState(for: candidate, holding: holding, missing: holding?.owned == true ? missing.count : 0))
                .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
                .padding(.horizontal, Spacing.xl)
                .padding(.top, Spacing.s)
            HStack(spacing: Spacing.xs) {
                Circle().fill(candidate.tier.color).frame(width: 8, height: 8)
                Text(candidate.qualityLabel ?? "Unknown quality")
                    .font(.plex(size: 14, weight: .semibold, relativeTo: .subheadline))
                    .foregroundStyle(candidate.tier.color)
                Text(SearchFormat.quality(candidate.quality))
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
            }
            .padding(.top, Spacing.xl)
            Text(albumTitle)
                .font(.plex(size: 30, weight: .bold, relativeTo: .largeTitle))
                .tracking(-0.8)
                .foregroundStyle(.ink)
                .lineLimit(3)
                .minimumScaleFactor(0.75)
                .padding(.top, Spacing.xs)
            if let artistName {
                NavigationLink(value: SearchRoute.artist(artistName)) {
                    Text(artistName)
                        .font(.plex(size: 18, weight: .regular, relativeTo: .title3))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.top, 2)
            }
        }
        .padding(.horizontal, Spacing.page)
    }

    // MARK: Facts

    private var facts: some View {
        FactGrid(facts: [
            .init(label: "Tracks", value: "\(candidate.audioFiles)"),
            .init(label: "Length", value: SearchFormat.length(candidate.durationSecs)),
            .init(label: "Size", value: Format.bytes(candidate.totalBytes)),
            .init(label: "Availability", value: candidate.freeSlot ? "Ready" : "\(candidate.queueLength) ahead",
                  color: candidate.freeSlot ? .qualityLossless : .ink),
            .init(label: "Speed", value: SearchFormat.speed(candidate.avgSpeed) ?? "Unknown"),
            .init(label: "From", value: candidate.username),
        ])
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.xl)
    }

    @ViewBuilder
    private var notes: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            if let peer = candidate.peer, peer.filesDone + peer.filesFailed > 0 {
                let total = peer.filesDone + peer.filesFailed
                if peer.filesFailed > peer.filesDone {
                    Text("Most downloads from \(candidate.username) failed before (\(peer.filesFailed) of \(total) files).")
                        .foregroundStyle(.danger)
                } else {
                    Text(trackRecord(peer))
                        .foregroundStyle(.inkSecondary)
                }
            }
            if let holding, holding.owned {
                let quality = holding.qualityLabel.map { " as \($0)" } ?? ""
                if missing.isEmpty {
                    Label("Already in your library\(quality).", systemImage: "checkmark.circle")
                        .foregroundStyle(.qualityLossless)
                } else {
                    Label("Your library has \(audio.count - missing.count) of these \(audio.count) tracks\(quality). This copy fills in the \(missing.count) missing.",
                          systemImage: "checkmark.circle")
                        .foregroundStyle(.qualityHiRes)
                }
            }
            if candidate.mixedQuality {
                Label("Not every file is the same quality; the label shows the lowest.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.qualityHiRes)
            }
        }
        .font(.plex(.detail))
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.m)
    }

    private func trackRecord(_ peer: PeerHistory) -> String {
        var text = "You've downloaded \(Format.plural(peer.filesDone, "file")) from \(candidate.username) before"
        if peer.filesFailed > 0 { text += ", \(peer.filesFailed) failed" }
        if let speed = SearchFormat.speed(peer.averageSpeed) { text += ", at about \(speed)" }
        return text + "."
    }

    @ViewBuilder
    private var followRow: some View {
        if let artistName, app.canHunt {
            GlassEffectContainer(spacing: Spacing.xs) {
                HStack(spacing: Spacing.xs) {
                    FollowButton(target: .artist(artistName))
                    FollowButton(target: .album(artist: artistName, title: albumTitle))
                }
            }
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.l)
        }
    }

    // MARK: Tracks

    /// Audio the library doesn't have yet (all of it when the album isn't there).
    private var missing: [CandidateFile] {
        guard let holding, holding.owned else { return audio }
        let owned = Set(holding.tracks.map { SearchModel.key($0.title) })
        return audio.filter { !owned.contains(SearchModel.key(Format.trackTitle($0.name))) }
    }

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
                            .font(.system(size: 20))
                            .foregroundStyle(on ? Color.brand : Color.inkTertiary)
                            .contentTransition(.symbolEffect(.replace))
                        TrackLine(number: index + 1, title: Format.trackTitle(file.name), duration: file.durationSecs,
                                  dimmed: owned && !missingPaths.contains(file.path)) {
                            if owned && !missingPaths.contains(file.path) {
                                Image(systemName: "checkmark.circle")
                                    .font(.system(size: 13))
                                    .foregroundStyle(.qualityLossless)
                            } else if owned {
                                Text("Missing")
                                    .font(.plex(size: 11.5, weight: .medium, relativeTo: .caption))
                                    .foregroundStyle(.qualityHiRes)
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
                            download()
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

    @ViewBuilder
    private var otherFiles: some View {
        if !others.isEmpty {
            Text(others.map { "\($0.name), \(Format.bytes($0.size))" }.joined(separator: "\n"))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.m)
        }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Menu {
                if app.canHunt, let artistName {
                    Button {
                        wish(artist: artistName)
                    } label: {
                        Label(wished ? "On your wishlist" : "Add to wishlist", systemImage: wished ? "checkmark" : "bookmark")
                    }
                    .disabled(wished)
                }
                if model.hidden.contains(candidate.username) {
                    Button {
                        model.setHidden(candidate.username, false)
                    } label: {
                        Label("Show \(candidate.username)'s results again", systemImage: "eye")
                    }
                } else {
                    Button {
                        model.setHidden(candidate.username, true)
                        Haptics.light()
                    } label: {
                        Label("Hide results from \(candidate.username)", systemImage: "eye.slash")
                    }
                }
            } label: {
                Image(systemName: "ellipsis")
            }
            .accessibilityLabel("More")
        }
    }

    private func wish(artist: String) {
        let query = "\(artist) \(albumTitle)"
        let cover = artwork?.cover
        Task {
            do {
                try await app.wishlist.add(query: query, cover: cover)
                wished = true
                Haptics.success()
            } catch {
                Haptics.error()
            }
        }
    }

    // MARK: The action

    @ViewBuilder
    private var actionBar: some View {
        VStack(spacing: Spacing.xs) {
            if let job {
                JobProgressCard(job: job)
            } else if app.canDownload {
                StickyActionButton(
                    title: downloadTitle, systemImage: "arrow.down.to.line", isEnabled: !selected.isEmpty,
                    isWorking: starting
                ) {
                    if fullyOwned && allTicked { confirmingDuplicate = true } else { download() }
                }
                if let problem {
                    Text(problem)
                        .font(.plex(.footnote))
                        .foregroundStyle(.danger)
                        .multilineTextAlignment(.center)
                }
                if !allTicked && !selected.isEmpty {
                    Button("Pick every track again") {
                        withAnimation(.smooth) { selected = Set(audio.map(\.path)) }
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .buttonStyle(.plain)
                    .padding(.vertical, 4)
                } else if let artistName, allTicked {
                    BestCopyButton(artist: artistName, album: albumTitle, cover: artwork?.cover, prominent: false)
                }
            } else {
                RequestAction(candidate: candidate, cover: artwork?.cover)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
    }

    private var fullyOwned: Bool { holding?.owned == true && missing.isEmpty }

    private var downloadTitle: String {
        if selected.isEmpty { return "Pick at least one track" }
        if allTicked { return "Download for review" }
        if selected.count == 1, let file = audio.first(where: { selected.contains($0.path) }) {
            return "Download \u{201C}\(Format.trackTitle(file.name))\u{201D}"
        }
        return "Download \(selected.count) of \(audio.count) tracks"
    }

    private var duplicateMessage: String {
        if audio.count == 1 { return "You already have this track. Download another copy anyway?" }
        return "You already have every track on this album. Download another copy anyway?"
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

/// Without download permission: ask someone who manages delune for it, with an optional note.
private struct RequestAction: View {
    let candidate: Candidate
    /// The album's cover, once the lookup found it.
    var cover: String? = nil
    @Environment(AppModel.self) private var app
    @State private var note = ""
    @State private var sending = false
    @State private var sent = false
    @State private var problem: String?

    var body: some View {
        if !(app.me?.permissions.request ?? false) {
            Text("Downloading isn't turned on for your account.")
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, Spacing.s)
        } else if sent {
            Label("Requested", systemImage: "checkmark")
                .font(.plex(.bodyMedium))
                .foregroundStyle(.qualityLossless)
                .frame(maxWidth: .infinity)
                .padding(.vertical, Spacing.s)
        } else {
            VStack(spacing: Spacing.xs) {
                TextField("Add a note", text: $note)
                    .font(.plex(.body))
                    .padding(.horizontal, Spacing.m)
                    .padding(.vertical, 12)
                    .glassEffect(.regular.interactive(), in: .rect(cornerRadius: Radius.xl))
                StickyActionButton(title: "Request this album", systemImage: "text.bubble", isWorking: sending, action: ask)
                if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
                }
            }
        }
    }

    private func ask() {
        sending = true
        problem = nil
        let request = NewRequest(
            title: Format.albumName(candidate.title), artist: candidate.parent,
            query: [candidate.parent, Format.albumName(candidate.title)].compactMap { $0 }.joined(separator: " "),
            link: nil, download: DownloadJobRequest(candidate: candidate),
            qualityLabel: candidate.qualityLabel, note: note.isEmpty ? nil : String(note.prefix(500)),
            cover: cover)
        Task {
            defer { sending = false }
            do {
                try await app.api { try await $0.createRequest(request) }
                withAnimation(.smooth) { sent = true }
                Haptics.success()
            } catch {
                problem = APIError.message(error)
                Haptics.error()
            }
        }
    }
}

/// A download in flight, where the Download button was: on glass, with a ring for progress.
struct JobProgressCard: View {
    let job: DownloadJob

    var body: some View {
        HStack(spacing: Spacing.s) {
            ZStack {
                Circle().stroke(Color.ink.opacity(0.15), lineWidth: 3)
                Circle()
                    .trim(from: 0, to: job.status == .imported || job.status == .ready ? 1 : max(0.02, job.progress))
                    .stroke(job.status == .failed ? Color.danger : Color.brand, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .animation(.smooth, value: job.progress)
                if job.status == .imported || job.status == .ready {
                    Image(systemName: "checkmark").font(.system(size: 11, weight: .bold)).foregroundStyle(.brand)
                }
            }
            .frame(width: 26, height: 26)
            Text(JobDescription.describe(job))
                .font(.plex(.detail))
                .foregroundStyle(.ink)
                .lineLimit(2)
            Spacer(minLength: Spacing.xs)
            Button(job.status == .ready ? "Review" : (job.status == .imported ? "Done" : "Progress")) {
                if job.status == .ready { Router.shared.openReview(job.id) } else if job.status == .imported {
                    Router.shared.go(.review)
                } else {
                    Router.shared.go(.tab(.downloads))
                }
            }
            .font(.plex(.bodyMedium))
            // Already on glass: no second layer of it.
            .buttonStyle(.borderless)
            .foregroundStyle(.brand)
        }
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, Spacing.s)
        .glassEffect(.regular, in: .rect(cornerRadius: Radius.xxl))
    }
}
