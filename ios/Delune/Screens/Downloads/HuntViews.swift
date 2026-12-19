import SwiftUI

extension Hunt {
    /// Gold when it needs you, sea green when it's ready, quiet otherwise (web: hunts-section).
    var tone: Color {
        if freeOffer != nil { return .statusGood }
        return switch status {
        case .review: .statusGood
        case .needsPick: .qualityHiRes
        default: .inkSecondary
        }
    }

    /// Copies that were tried and didn't work out.
    var failedAttempts: [HuntAttempt] { attempts.filter { $0.outcome != .running && $0.outcome != .ready } }

    /// Stopping now throws away the copy downloading for it, so that asks first.
    var stoppingDeletesFiles: Bool { status == .downloading }
}

/// One album delune is getting the best copy of, in the Downloads list.
struct HuntRow: View {
    let hunt: Hunt
    @Environment(AppModel.self) private var app

    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            HuntArtwork(hunt: hunt, size: 64, progress: job?.isRunning == true ? job?.progress : nil)
            VStack(alignment: .leading, spacing: 3) {
                Text(hunt.album)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(detail)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                StatusLine(
                    text: hunt.freeOffer?.label ?? hunt.label,
                    systemImage: hunt.status == .needsPick && hunt.freeOffer == nil ? "hand.point.up.left" : nil,
                    color: hunt.tone, spinning: hunt.isBusy)
                    .padding(.top, 2)
                if let message = hunt.message, hunt.freeOffer == nil {
                    Text(message)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkTertiary)
                        .lineLimit(2)
                }
            }
            Spacer(minLength: Spacing.xs)
            if hunt.status == .needsPick, !hunt.options.isEmpty, hunt.freeOffer == nil {
                Text("\(hunt.options.count)")
                    .font(.plex(size: 13, weight: .semibold, relativeTo: .footnote))
                    .monospacedDigit()
                    .foregroundStyle(.onBrand)
                    .frame(minWidth: 22, minHeight: 22)
                    .background(Color.qualityHiRes, in: Circle())
                    .accessibilityLabel("\(hunt.options.count) copies to pick from")
            }
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
    }

    private var detail: String {
        var parts = [hunt.artist]
        if hunt.requestedBy != app.me?.username { parts.append("for \(hunt.requestedBy.firstName)") }
        return parts.joined(separator: ", ")
    }
}

/// Get on a hunt row with a free copy on offer, or Open for one that's only on Bandcamp.
struct FreeGetButton: View {
    let hunt: Hunt
    let offer: FreeOffer
    var onGot: () -> Void = {}
    @Environment(AppModel.self) private var app
    @State private var getting = false

    var body: some View {
        Group {
            if offer.fetchable {
                Button {
                    getting = true
                    Task {
                        defer { getting = false }
                        if (try? await app.hunts.getFree(hunt)) != nil { onGot() }
                    }
                } label: {
                    Group {
                        if getting { ProgressView().tint(.onBrand) } else { Text("Get") }
                    }
                    .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
                }
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .disabled(getting)
            } else if let url = URL(string: offer.url) {
                Link("Open", destination: url)
                    .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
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

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var picking: String?
    @State private var working = false
    @State private var problem: String?
    @State private var confirmingStop = false
    @State private var showingTried: Bool?
    @State private var gettingAnyway = false

    private var hunt: Hunt { app.hunts.hunt(id: huntID) ?? fallback }
    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        NavigationStack {
            List {
                header.titleRow()

                if let problem {
                    Text(problem).font(.plex(.detail)).foregroundStyle(.danger).titleRow()
                }

                if let offer = hunt.freeOffer, hunt.mayGetFree(app.me) {
                    freeActions(offer).titleRow()
                }

                if hunt.status == .review {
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

                if hunt.status == .needsPick, !hunt.options.isEmpty {
                    Section {
                        ForEach(hunt.options) { option in
                            optionRow(option).flatListRow()
                        }
                    } header: {
                        SectionHeader("Pick a copy")
                    }
                }

                if hunt.offersLossy {
                    if gettingAnyway {
                        Section {
                            ForEach(hunt.options) { option in
                                optionRow(option).flatListRow()
                            }
                        } header: {
                            SectionHeader("Get anyway")
                        }
                    } else {
                        Button {
                            Haptics.light()
                            withAnimation(.smooth) { gettingAnyway = true }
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

                let tried = hunt.failedAttempts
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
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                            .padding(.vertical, 12)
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
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar }
            .confirmationDialog("Stop getting \(hunt.album)?", isPresented: $confirmingStop, titleVisibility: .visible) {
                Button("Stop", role: .destructive, action: stop)
                Button("Keep it", role: .cancel) {}
            } message: {
                Text("The copy downloading now goes too.")
            }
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
        (hunt.freeOffer != nil && hunt.mayGetFree(app.me)) || hunt.status == .review
    }

    /// Open by default when you need to pick, like the web.
    private var defaultOpen: Bool { hunt.status == .needsPick }
    private var triedOpen: Bool { showingTried ?? defaultOpen }

    @ViewBuilder
    private var bottomBar: some View {
        // Search again shows for stopped hunts too (the old sheet hid it with the bar).
        if hunt.isActive || hunt.canRetry {
            GlassEffectContainer(spacing: Spacing.s) {
                HStack(spacing: Spacing.s) {
                    if hunt.isActive {
                        Button(role: .destructive) {
                            if hunt.stoppingDeletesFiles { confirmingStop = true } else { stop() }
                        } label: {
                            Label("Stop", systemImage: "xmark")
                                .font(.plex(.bodyMedium))
                                .padding(.horizontal, Spacing.xs)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                        .disabled(working)
                    }
                    if hunt.canRetry {
                        let retryButton = Button(action: retry) {
                            Group {
                                if working { ProgressView() } else { Label("Search again", systemImage: "arrow.clockwise") }
                            }
                            .font(.plex(.bodyMedium))
                            .frame(maxWidth: .infinity)
                        }
                        .controlSize(.large)
                        .disabled(working)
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

    private var header: some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            HuntArtwork(hunt: hunt, size: 112, progress: job?.isRunning == true ? job?.progress : nil)
                .shadow(color: .black.opacity(0.35), radius: 18, y: 10)
            VStack(alignment: .leading, spacing: 4) {
                Text(hunt.album)
                    .plexStyle(.headline)
                    .foregroundStyle(.ink)
                    .lineLimit(3)
                Text([hunt.artist, hunt.year.map(String.init)].compactMap { $0 }.joined(separator: ", "))
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                StatusLine(text: hunt.freeOffer?.label ?? hunt.label, color: hunt.tone, spinning: hunt.isBusy)
                    .padding(.top, 4)
                if hunt.status == .downloading, let job, job.isRunning {
                    Text(JobDescription.describe(job))
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(2)
                }
                if let message = hunt.message, hunt.freeOffer == nil {
                    Text(message)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkTertiary)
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
                        act { try await app.hunts.getFree(hunt) }
                    } label: {
                        Label("Get", systemImage: "arrow.down")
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
                    act { try await app.hunts.declineFree(hunt) }
                } label: {
                    Text("Not now")
                        .font(.plex(.bodyMedium))
                        .padding(.horizontal, Spacing.xs)
                }
                .buttonStyle(.glass)
            }
            .controlSize(.large)
            .disabled(working)
        }
    }

    private func act(_ work: @escaping () async throws -> Void) {
        working = true
        problem = nil
        Task {
            defer { working = false }
            do { try await work() } catch { problem = APIError.from(error).localizedDescription }
        }
    }

    private func optionRow(_ option: HuntOption) -> some View {
        let candidate = option.candidate
        return HStack(alignment: .center, spacing: Spacing.s) {
            SharerDot(username: candidate.username)
            VStack(alignment: .leading, spacing: 3) {
                (Text(candidate.qualityText).foregroundStyle(candidate.tier.color).fontWeight(.semibold)
                    + Text(", \(option.matched) of \(Format.plural(option.expected, "track")), from \(candidate.username)")
                    .foregroundStyle(.inkSecondary))
                    .font(.plex(.detail))
                    .lineLimit(2)
                if !option.problems.isEmpty {
                    Text(option.problems.joined(separator: ". "))
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkTertiary)
                        .lineLimit(3)
                }
            }
            Spacer(minLength: Spacing.xs)
            Button {
                pick(option)
            } label: {
                Group {
                    if picking == option.id { ProgressView().tint(.onBrand) } else { Text("Get this one") }
                }
                .font(.plex(size: 14, weight: .semibold, relativeTo: .subheadline))
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .controlSize(.small)
            .disabled(picking != nil || working)
        }
        .padding(.vertical, 10)
    }

    private func pick(_ option: HuntOption) {
        picking = option.id
        problem = nil
        let hunt = hunt
        Task {
            defer { picking = nil }
            do {
                try await app.hunts.pick(option, for: hunt)
            } catch {
                problem = APIError.message(error)
            }
        }
    }

    private func retry() {
        working = true
        problem = nil
        let hunt = hunt
        Task {
            defer { working = false }
            do {
                try await app.hunts.retry(hunt)
                Haptics.success()
            } catch {
                problem = APIError.message(error)
            }
        }
    }

    /// Close first, then the row leaves the list behind.
    private func stop() {
        let hunt = hunt
        dismiss()
        app.hunts.stopAfterTransition(hunt)
    }
}

/// One copy a hunt tried: whose, what quality, and why it didn't work out.
private struct AttemptRow: View {
    let attempt: HuntAttempt

    var body: some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            SharerDot(username: attempt.username.isEmpty ? "?" : attempt.username, size: 20)
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 2) {
                (Text(attempt.username.isEmpty ? "Nobody" : attempt.username).fontWeight(.medium).foregroundStyle(.ink)
                    + Text(attempt.qualityLabel.map { ", \($0)" } ?? "").foregroundStyle(.inkSecondary))
                    .font(.plex(.detail))
                Text(attempt.reason ?? attempt.outcome.label)
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(3)
            }
        }
        .padding(.vertical, 6)
    }
}
