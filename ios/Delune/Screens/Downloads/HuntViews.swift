import SwiftUI

extension Hunt {
    /// Orange when it needs you, sea green when it's ready, quiet otherwise (web: hunts-section).
    /// A pick someone else makes for you is quiet.
    func tone(for me: Me?) -> Color {
        if freeOffer != nil { return .statusGood }
        return switch status {
        case .review: .statusGood
        case .needsPick: Hunt.mayPickCopies(me) ? .warning : .inkSecondary
        default: .inkSecondary
        }
    }

    /// Copies that were tried and didn't work out.
    var failedAttempts: [HuntAttempt] { attempts.filter { $0.outcome != .running && $0.outcome != .ready } }

    /// Why the downloader's fetch missed ("spotty: No results", or "Not found with <downloader>"):
    /// the picks are back on offer. The status line says Pick a copy, so this is the line under it.
    var missedLine: String? {
        guard status == .needsPick, let message else { return nil }
        return missedReason ?? (message.hasPrefix("Not found with") ? message : nil)
    }
}

/// One album delune is getting the best copy of, in the Downloads list: the album, then its artist and
/// where the hunt is in its colour, like a download. The server's note is on the hunt's sheet.
struct HuntRow: View {
    let hunt: Hunt
    @Environment(AppModel.self) private var app

    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            HuntArtwork(hunt: hunt, size: CoverSize.row, progress: job?.isRunning == true ? job?.progress : nil)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(hunt.album)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                detailLine
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                if let reason = hunt.reason ?? hunt.missedLine {
                    ReasonLine(reason: reason)
                }
            }
            Spacer(minLength: Spacing.xs)
            if hunt.controls(for: app.me).pick, hunt.freeOffer == nil {
                Text("\(hunt.options.count)")
                    .font(.plex(.caption, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(.onBrand)
                    .frame(minWidth: 22, minHeight: 22)
                    .background(Color.warning, in: Circle())
                    .accessibilityLabel("\(hunt.options.count) copies to pick from")
            } else if hunt.isBusy, hunt.freeOffer == nil {
                InlineSpinner(.small, tint: .inkSecondary)
            }
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
    }

    /// "Caroline Polachek, for Maya, pick a copy", the state in its colour.
    private var detailLine: Text {
        var who = hunt.artist
        if hunt.requestedBy != app.me?.username { who += ", for \(hunt.requestedBy.firstName)" }
        let state = (hunt.freeOffer?.label ?? hunt.label(for: app.me)).lowercasedFirst
        return Text("\(who), \(Text(state).foregroundStyle(hunt.tone(for: app.me)))")
    }
}

/// Get on a hunt row with a free copy on offer, or Open for one that's only on Bandcamp.
struct FreeGetButton: View {
    let hunt: Hunt
    let offer: FreeOffer
    var onGot: () -> Void = {}
    @Environment(AppModel.self) private var app

    var body: some View {
        Group {
            if Starts.shared.isStarting(hunt.id) {
                StartingMark()
            } else if offer.fetchable {
                // Starts at once: the hunt shows as downloading, or comes back with why not.
                Button {
                    let hunt = hunt
                    Task { try? await app.hunts.getFree(hunt) }
                    onGot()
                } label: {
                    Text("Get")
                        .font(.plex(.body, weight: .semibold))
                }
                .buttonStyle(.glass)
                .tint(.brand)
            } else if let url = URL(string: offer.url) {
                Link("Open", destination: url)
                    .font(.plex(.body, weight: .semibold))
                    .buttonStyle(.glass)
            }
        }
        .controlSize(.small)
    }
}

/// The hunt's cover when it has one, else the cover the server finds for the album.
struct HuntArtwork: View {
    let hunt: Hunt
    var size: CGFloat? = nil
    var progress: Double? = nil

    var body: some View {
        if let cover = hunt.cover {
            CoverArt(cover, size: size, progress: progress)
        } else {
            CoverArt.folder(artist: hunt.artist, album: hunt.album, size: size, progress: progress)
        }
    }
}

/// A download's cover: its hunt's, when a hunt started it (that's the album's own), else the
/// server's lookup for the album its tags name (once checked) or its folder.
struct JobArtwork: View {
    let job: DownloadJob
    /// The check's report: its tags name the album better than the folder does.
    var report: ReviewReport? = nil
    var size: CGFloat? = nil
    var cornerRadius: CGFloat? = nil
    var progress: Double? = nil
    @Environment(AppModel.self) private var app

    var body: some View {
        CoverArt.album(
            job.huntId.flatMap { app.hunts.hunt(id: $0)?.cover },
            artist: report?.albumArtist ?? job.parent, album: report?.album ?? job.title,
            size: size, cornerRadius: cornerRadius, progress: progress)
    }
}

/// Everything about one hunt: where it is, the closest copies to pick from when there's no
/// perfect one, and the copies that didn't work out.
struct HuntDetailView: View {
    let huntID: String
    let fallback: Hunt
    /// Pushes the album in the stack behind the sheet (Downloads, or Profile for a playlist's).
    var openAlbum: ((AlbumHit) -> Void)? = nil

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var showingTried: Bool?
    @State private var gettingAnyway = false
    /// Find on Soulseek: the results push in this sheet's stack, over the hunt (as pages do since #176).
    @State private var finding: String?

    private var hunt: Hunt { app.hunts.hunt(id: huntID) ?? fallback }
    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }
    /// Only what the server would take from this person: someone who may only ask sees where it is.
    private var controls: HuntControls { hunt.controls(for: app.me) }

    var body: some View {
        NavigationStack {
            List {
                header.titleRow()

                if let offer = hunt.freeOffer, hunt.mayGetFree(app.me) {
                    freeActions(offer).titleRow()
                }

                if hunt.status == .review, controls.review {
                    Button {
                        dismiss()
                        if let id = hunt.downloadId { Router.shared.openReview(id) } else { Router.shared.go(.review) }
                    } label: {
                        Label("Review", systemImage: "tray")
                            .font(.plex(.bodyMedium))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                    .controlSize(.large)
                    .titleRow()
                }

                if controls.pick {
                    Section {
                        ForEach(hunt.options) { option in
                            optionRow(option).flatListRow()
                        }
                    } header: {
                        SectionHeader("Pick a copy", inList: true)
                    }
                }

                if fetchLeads {
                    // Soulseek has nothing: the downloader is the sheet's one main button.
                    FetchWithButton(artist: hunt.artist, album: hunt.album, year: hunt.year, cover: hunt.cover)
                        .titleRow()
                }

                if controls.findByHand || (fetchWith != nil && !fetchLeads) {
                    // Nothing to pick yet: look by hand, have the outside downloader fetch it, or
                    // leave it to keep looking.
                    GlassEffectContainer(spacing: Spacing.s) {
                        HStack(spacing: Spacing.s) {
                            if controls.findByHand {
                                Button(action: findByHand) {
                                    Label("Find on Soulseek", systemImage: "magnifyingglass")
                                        .font(.plex(.bodyMedium))
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.glass)
                            }
                            if let fetchWith, !fetchLeads {
                                Button(action: fetch) {
                                    Label("Fetch with \(fetchWith)", systemImage: "square.and.arrow.down")
                                        .font(.plex(.bodyMedium))
                                        .lineLimit(1)
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.glass)
                            }
                        }
                        .controlSize(.large)
                    }
                    .titleRow()
                    // A hand-over the server refused: the hunt went back, and this says why.
                    if fetchWith != nil, !fetchLeads { StartStatus(id: hunt.id).titleRow() }
                }

                if controls.anyway {
                    if gettingAnyway {
                        Section {
                            ForEach(hunt.options) { option in
                                optionRow(option).flatListRow()
                            }
                        } header: {
                            SectionHeader("Get anyway", inList: true)
                        }
                    } else {
                        Button {
                            withAnimation(.smooth(duration: 0.25)) { gettingAnyway = true }
                        } label: {
                            Label("Get anyway", systemImage: "arrow.down.to.line")
                                .font(.plex(.bodyMedium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                        .titleRow()
                    }
                }

                let tried = Hunt.mayPickCopies(app.me) ? hunt.failedAttempts : []
                if !tried.isEmpty {
                    Section {
                        Button {
                            withAnimation(.smooth) { showingTried = !(showingTried ?? defaultOpen) }
                        } label: {
                            HStack {
                                Text("\(Format.plural(tried.count, "copy", "copies")) didn't work out")
                                Spacer()
                                Image(systemName: "chevron.down")
                                    .rotationEffect(.degrees(triedOpen ? 180 : 0))
                            }
                            .font(.plex(.body))
                            .foregroundStyle(.inkSecondary)
                            .padding(.vertical, Spacing.s)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .flatListRow()
                        if triedOpen {
                            ForEach(Array(tried.enumerated()), id: \.offset) { _, attempt in
                                AttemptRow(attempt: attempt).flatListRow()
                            }
                        }
                    }
                }

                Color.clear.frame(height: 80).titleRow()
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .sheetCloseButton()
            .findDestination($finding)
            .searchDestinations()
            .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar }
            .onChange(of: app.hunts.hunt(id: huntID) == nil) { _, gone in
                // Stopped somewhere else: nothing left to show.
                if gone, app.hunts.loaded { dismiss() }
            }
            // Fresh when it opens; live updates keep it so.
            .task { await app.hunts.refresh() }
        }
    }

    /// A free copy to get or an album to review: that's the sheet's main button.
    private var hasPrimary: Bool {
        (hunt.freeOffer != nil && hunt.mayGetFree(app.me)) || (hunt.status == .review && controls.review) || fetchLeads
    }

    /// "Fetch with <name>" for people who may, while the hunt waits on Soulseek and the downloader
    /// hasn't had its one try.
    private var fetchWith: String? {
        GetAbilities.canFetch(hunt) ? app.getting.fetchWith : nil
    }

    /// Fetch with leads when the hunt waits with nothing to pick (`GetAbilities.fetchLeads`).
    private var fetchLeads: Bool {
        fetchWith != nil && GetAbilities.fetchLeads(hunt, soulseekEmpty: false)
    }

    /// The downloader gets it now, through the hunt: it shows as downloading at once, its picks kept.
    private func fetch() {
        Haptics.impact()
        let hunt = hunt
        app.hunts.fetchWith(artist: hunt.artist, album: hunt.album, year: hunt.year, cover: hunt.cover)
    }

    /// Open by default when you need to pick, like the web.
    private var defaultOpen: Bool { controls.waitsOnYou }
    private var triedOpen: Bool { showingTried ?? defaultOpen }

    @ViewBuilder
    private var bottomBar: some View {
        // Search again shows for stopped hunts too (the old sheet hid it with the bar).
        if hunt.isActive || controls.retry {
            GlassEffectContainer(spacing: Spacing.s) {
                HStack(spacing: Spacing.s) {
                    if hunt.isActive {
                        Button(role: .destructive, action: stop) {
                            Label("Stop", systemImage: "xmark")
                                .font(.plex(.bodyMedium))
                                .padding(.horizontal, Spacing.xs)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                    }
                    if controls.retry {
                        let retryButton = Button(action: retry) {
                            Label("Search again", systemImage: "arrow.clockwise")
                                .font(.plex(.bodyMedium))
                                .frame(maxWidth: .infinity)
                        }
                        .controlSize(.large)
                        // One primary per sheet: Get or Review wins when it's there.
                        if hasPrimary {
                            retryButton.buttonStyle(.glass)
                        } else {
                            retryButton.buttonStyle(.glassProminent).tint(.brand)
                        }
                    }
                }
            }
            .padding(.horizontal, Spacing.page)
            .padding(.bottom, Spacing.xs)
        }
    }

    /// The cover and title open the album, pushed in Downloads behind the sheet (every album row
    /// opens the album).
    @ViewBuilder
    private var header: some View {
        if let openAlbum {
            Button {
                let album = AlbumHit(title: hunt.album, artist: hunt.artist, year: hunt.year)
                dismiss()
                openAlbum(album)
            } label: {
                headerContent.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint("Opens the album")
        } else {
            headerContent
        }
    }

    private var headerContent: some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            HuntArtwork(hunt: hunt, size: 112, progress: job?.isRunning == true ? job?.progress : nil)
                .shadow(color: .black.opacity(0.35), radius: 18, y: 10)
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                // A sheet's title is 28, as on Release; the lines under it at the tracklist's size.
                Text(hunt.album)
                    .plexStyle(.title)
                    .foregroundStyle(.ink)
                    .lineLimit(3)
                Text([hunt.artist, hunt.year.map(String.init)].compactMap { $0 }.joined(separator: ", "))
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                StatusLine(text: hunt.freeOffer?.label ?? hunt.label(for: app.me), color: hunt.tone(for: app.me),
                           spinning: hunt.isBusy, role: .body)
                if hunt.status == .downloading, let job, job.isRunning {
                    Text(JobDescription.describe(job))
                        .font(.plex(.footnote))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(2)
                }
                if let reason = hunt.reason, controls.retry {
                    ReasonLine(reason: reason) { retry() }
                } else if let reason = hunt.reason ?? hunt.missedLine {
                    ReasonLine(reason: reason)
                } else if let message = hunt.message, hunt.freeOffer == nil {
                    Text(message)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(3)
                }
            }
        }
        .padding(.top, Spacing.l)
    }

    /// Get (or open in Bandcamp) and Not now, for a free copy.
    private func freeActions(_ offer: FreeOffer) -> some View {
        GlassEffectContainer(spacing: Spacing.s) {
            HStack(spacing: Spacing.s) {
                if offer.fetchable {
                    Button {
                        act { try await app.hunts.getFree($0) }
                    } label: {
                        Label("Get", systemImage: "arrow.down.to.line")
                            .font(.plex(.bodyMedium))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                } else if let url = URL(string: offer.url) {
                    Link(destination: url) {
                        Label("Open in Bandcamp", systemImage: "arrow.up.right")
                            .font(.plex(.bodyMedium))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                }
                Button {
                    act { try await app.hunts.declineFree($0) }
                } label: {
                    Text("Not now")
                        .font(.plex(.bodyMedium))
                        .padding(.horizontal, Spacing.xs)
                }
                .buttonStyle(.glass)
            }
            .controlSize(.large)
        }
    }

    /// Starts at once: the hunt shows the change, or comes back with the reason on it.
    private func act(_ work: @escaping @MainActor (Hunt) async throws -> Void) {
        let hunt = hunt
        Task { try? await work(hunt) }
    }

    private func optionRow(_ option: HuntOption) -> some View {
        let candidate = option.candidate
        return HStack(alignment: .center, spacing: Spacing.s) {
            SharerDot(username: candidate.username)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                // Two lines, as on the web: the copy, then whose it is and what's wrong with it.
                (Text(candidate.qualityText).foregroundStyle(candidate.tier.color).fontWeight(.semibold)
                    + Text(", \(option.matched) of \(Format.plural(option.expected, "track"))")
                    .foregroundStyle(.inkSecondary))
                    .font(.plex(.body))
                    .monospacedDigit()
                    .lineLimit(1)
                (Text(candidate.username)
                    + Text(option.problems.isEmpty ? "" : ", \(option.problems.joined(separator: ". ").lowercasedFirst)")
                    .foregroundStyle(.warning))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            Button {
                pick(option)
            } label: {
                Text("Get this one")
                    .font(.plex(.detail, weight: .semibold))
            }
            .buttonStyle(.glass)
            .tint(.brand)
            .controlSize(.small)
            .disabled(Starts.shared.isStarting(hunt.id))
        }
        .padding(.vertical, Spacing.s)
    }

    /// The sheet closes and the hunt shows as downloading at once; a refusal puts it back
    /// with the reason on its row.
    private func pick(_ option: HuntOption) {
        Haptics.impact()
        act { try await app.hunts.pick(option, for: $0) }
        dismiss()
    }

    /// Search by hand for it, pushed here; the Search tab keeps its own search.
    private func findByHand() {
        finding = "\(hunt.artist) \(hunt.album)"
    }

    /// Looking again at once; a refusal puts it back with the reason.
    private func retry() {
        act { try await app.hunts.retry($0) }
    }

    /// The sheet closes and the row goes at once, with Undo on the list behind it; the copy
    /// downloading for it goes only when the toast does.
    private func stop() {
        let hunt = hunt
        dismiss()
        app.hunts.stopWithUndo(hunt)
    }
}

/// One copy a hunt tried: whose, what quality, and why it didn't work out.
private struct AttemptRow: View {
    let attempt: HuntAttempt

    var body: some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            SharerDot(username: attempt.username.isEmpty ? "?" : attempt.username, size: 20)
                .padding(.top, Spacing.hair)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                (Text(attempt.username.isEmpty ? "Nobody" : attempt.username).fontWeight(.medium).foregroundStyle(.ink)
                    + Text(attempt.qualityLabel.map { ", \($0)" } ?? "").foregroundStyle(.inkSecondary))
                    .font(.plex(.body))
                Text(attempt.reason ?? attempt.outcome.label)
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(3)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}
