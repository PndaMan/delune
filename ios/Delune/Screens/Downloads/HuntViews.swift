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

    /// Why the downloader's fetch missed, in plain words ("spotty couldn't find it"): the picks are
    /// back on offer. The status line says Pick a copy, so this is the line under it.
    var missedLine: String? {
        guard status == .needsPick, let message else { return nil }
        if fallbackMissed != nil { return plainMissed }
        return message.hasPrefix("Not found with") ? PlainReason.line(message) : nil
    }

    /// The status line's mark, from the state alone (a spinner while it's busy).
    var statusSymbol: String? {
        if freeOffer != nil { return "gift" }
        if didntStart { return "exclamationmark.circle" }
        switch status {
        case .review, .done: return "checkmark.circle.fill"
        case .needsPick: return "hand.point.up.left"
        case .watching: return fallbackMissed != nil ? "nosign" : "clock"
        case .cancelled: return "stop.circle"
        default: return nil
        }
    }
}

/// One album delune is getting the best copy of, in the Downloads list: the album, then its artist and
/// where the hunt is in its colour, like a download. Why it missed is on the hunt's sheet.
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
                if let reason = hunt.reason.flatMap({ PlainReason.line($0, downloader: hunt.fallbackMissed) }) ?? hunt.missedLine {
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

/// Everything about one hunt, the App Store way: the album, one status line and at most one reason
/// line, one big button chosen by its state (`HuntSheetPlan`), everything else under ⋯ in the bar,
/// the copies to pick from when that's the next step, and the copies it tried, folded away.
struct HuntDetailView: View {
    let huntID: String
    let fallback: Hunt
    /// Pushes the album in the stack behind the sheet (Downloads, or Profile for a playlist's).
    var openAlbum: ((AlbumHit) -> Void)? = nil
    /// Find on Soulseek: the sheet closes and the page behind pushes the results. Without it the
    /// Search tab looks.
    var find: ((String) -> Void)? = nil
    /// Pushed in a sheet's own stack (`huntSheet` inside a sheet) instead of a sheet of its own.
    var asPage = false

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    /// "Get a lossy copy": the copies, in place.
    @State private var showingLossy = false
    @State private var showingTried = false
    /// The last thing tapped here: Try again repeats it when it failed for a reason trying again fixes.
    @State private var lastTap: (() -> Void)?
    /// Find on Soulseek on a pushed page: the results push in the same stack.
    @State private var finding: String?

    private var hunt: Hunt { app.hunts.hunt(id: huntID) ?? fallback }
    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }
    /// Only what the server would take from this person: someone who may only ask sees where it is.
    private var controls: HuntControls { hunt.controls(for: app.me) }
    private var plan: HuntSheetPlan {
        HuntSheetPlan(hunt: hunt, me: app.me, fetchWith: app.getting.fetchWith, canOpenAlbum: openAlbum != nil)
    }

    var body: some View {
        if asPage {
            content
                .detailPage(hunt.album)
                .findDestination($finding)
        } else {
            NavigationStack {
                content.sheetCloseButton()
            }
        }
    }

    private var content: some View {
        let plan = plan
        return List {
            header(plan).titleRow()

            primaryButton(plan)

            if controls.pick || (controls.anyway && showingLossy) {
                // The copies are the list: each has its own small Get.
                ForEach(hunt.options) { option in
                    optionRow(option).flatListRow()
                }
            }

            if plan.triedCount > 0 {
                DisclosureGroup(isExpanded: $showingTried) {
                    ForEach(Array(plan.tried.enumerated()), id: \.offset) { _, group in
                        triedRow(group).flatListRow()
                    }
                } label: {
                    Text("Tried \(Format.plural(plan.triedCount, "copy", "copies"))")
                        .font(.plex(.body))
                        .foregroundStyle(.inkSecondary)
                        .padding(.vertical, Spacing.xs)
                }
                .flatListRow()
            }

            Color.clear.frame(height: Spacing.end).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .toolbar {
            if !plan.menu.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    MoreMenu { menu(plan.menu) }
                }
            }
        }
        .onChange(of: app.hunts.hunt(id: huntID) == nil) { _, gone in
            // Stopped somewhere else: nothing left to show.
            if gone, app.hunts.loaded { dismiss() }
        }
        // Fresh when it opens; live updates keep it so.
        .task { await app.hunts.refresh() }
    }

    // MARK: Header

    /// The cover and title open the album, pushed behind the sheet (every album row opens the album).
    @ViewBuilder
    private func header(_ plan: HuntSheetPlan) -> some View {
        if openAlbum != nil {
            Button(action: openTheAlbum) {
                headerContent(plan).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint("Opens the album")
        } else {
            headerContent(plan)
        }
    }

    private func headerContent(_ plan: HuntSheetPlan) -> some View {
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
                StatusLine(text: plan.status, systemImage: hunt.statusSymbol, color: hunt.tone(for: app.me),
                           spinning: hunt.isBusy, role: .body)
                if hunt.status == .downloading, let job, job.isRunning {
                    Text(JobDescription.describe(job))
                        .font(.plex(.footnote))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                } else if let reason = plan.reason {
                    if reason.failed {
                        ReasonLine(reason: reason.text, retry: tryAgain)
                    } else {
                        Text(reason.text)
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(2)
                    }
                }
            }
        }
        .padding(.top, Spacing.l)
    }

    /// Try again repeats what failed, only when trying again could help.
    private var tryAgain: (() -> Void)? {
        guard Starts.shared.isTransient(hunt.id) else { return nil }
        return lastTap ?? (controls.retry ? { retry() } : nil)
    }

    // MARK: Actions

    @ViewBuilder
    private func primaryButton(_ plan: HuntSheetPlan) -> some View {
        switch plan.primary {
        case .none:
            EmptyView()
        case .review:
            primary("Review", "tray") {
                dismiss()
                if let id = hunt.downloadId { Router.shared.openReview(id) } else { Router.shared.go(.review) }
            }
        case .getFree:
            primary("Get", "arrow.down.to.line") { getFree() }
        case .openBandcamp:
            if let url = hunt.freeOffer.flatMap({ URL(string: $0.url) }) {
                Link(destination: url) {
                    Label("Open in Bandcamp", systemImage: "arrow.up.right")
                        .font(.plex(.bodyMedium))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .controlSize(.large)
                .titleRow()
            }
        case .fetch(let name):
            primary("Fetch with \(name)", "square.and.arrow.down") { fetch() }
        case .searchAgain:
            primary("Search again", "arrow.clockwise") { retry() }
        case .getLossy:
            if !showingLossy {
                primary("Get a lossy copy", "arrow.down.to.line") { showLossy() }
            }
        }
    }

    /// The sheet's one big button.
    private func primary(_ title: String, _ systemImage: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: systemImage)
                .font(.plex(.bodyMedium))
                .lineLimit(1)
                .frame(maxWidth: .infinity)
        }
        .buttonStyle(.glassProminent)
        .tint(.brand)
        .controlSize(.large)
        .titleRow()
    }

    /// ⋯: only what applies, Stop last.
    @ViewBuilder
    private func menu(_ items: [HuntSheetPlan.MenuItem]) -> some View {
        ForEach(Array(items.enumerated()), id: \.offset) { _, item in
            switch item {
            case .searchAgain:
                Button(action: retry) { Label("Search again", systemImage: "arrow.clockwise") }
            case .fetch(let name):
                Button(action: fetch) { Label("Fetch with \(name)", systemImage: "square.and.arrow.down") }
            case .fetchAgain(let name):
                Button(action: fetch) { Label("Try \(name) again", systemImage: "square.and.arrow.down") }
            case .findOnSoulseek:
                Button(action: findByHand) { Label("Find on Soulseek", systemImage: "magnifyingglass") }
            case .getLossy:
                Button(action: showLossy) { Label("Get a lossy copy", systemImage: "arrow.down.to.line") }
            case .openAlbum:
                Button(action: openTheAlbum) { Label("Open album", systemImage: "square.stack") }
            case .notNow:
                Button(action: declineFree) { Label("Not now", systemImage: "hand.raised.slash") }
            case .stop:
                if items.count > 1 { Divider() }
                Button(role: .destructive, action: stop) { Label("Stop", systemImage: "xmark") }
            }
        }
    }

    /// Starts at once: the hunt shows the change, or comes back with the reason on it.
    private func act(_ work: @escaping @MainActor (Hunt) async throws -> Void) {
        let hunt = hunt
        Task { try? await work(hunt) }
    }

    private func getFree() {
        lastTap = { getFree() }
        act { try await app.hunts.getFree($0) }
    }

    private func declineFree() {
        lastTap = { declineFree() }
        act { try await app.hunts.declineFree($0) }
    }

    /// The downloader gets it now, through the hunt: it shows as downloading at once, its picks kept.
    private func fetch() {
        Haptics.impact()
        lastTap = { fetch() }
        let hunt = hunt
        app.hunts.fetchWith(artist: hunt.artist, album: hunt.album, year: hunt.year, cover: hunt.cover)
    }

    /// Looking again at once; a refusal puts it back with the reason.
    private func retry() {
        lastTap = { retry() }
        act { try await app.hunts.retry($0) }
    }

    private func showLossy() {
        withAnimation(.smooth(duration: 0.25)) { showingLossy = true }
    }

    /// Search Soulseek by hand: the sheet closes and the results push on the page behind it, so
    /// a search never runs inside a half-height sheet. A pushed page pushes them in its own stack.
    private func findByHand() {
        let words = "\(hunt.artist) \(hunt.album)"
        if asPage {
            finding = words
            return
        }
        dismiss()
        if let find { find(words) } else { Router.shared.search(words) }
    }

    private func openTheAlbum() {
        guard let openAlbum else { return }
        let album = AlbumHit(title: hunt.album, artist: hunt.artist, year: hunt.year)
        dismiss()
        openAlbum(album)
    }

    /// The sheet closes and the row goes at once, with Undo on the list behind it; the copy
    /// downloading for it goes only when the toast does.
    private func stop() {
        let hunt = hunt
        dismiss()
        app.hunts.stopWithUndo(hunt)
    }

    // MARK: Rows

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
                Text("Get")
                    .font(.plex(.detail, weight: .semibold))
            }
            .buttonStyle(.glass)
            .tint(.brand)
            .controlSize(.small)
            .disabled(Starts.shared.isStarting(hunt.id))
            .accessibilityLabel("Get \(candidate.username)'s copy")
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

    /// Who, then the one reason they share ("anna, bob, carl", "offline").
    private func triedRow(_ group: HuntSheetPlan.Tried) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
            Text(group.names.joined(separator: ", "))
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .lineLimit(2)
            Spacer(minLength: Spacing.s)
            Text(group.why)
                .font(.plex(.footnote))
                .foregroundStyle(.inkSecondary)
                .multilineTextAlignment(.trailing)
                .lineLimit(2)
        }
        .padding(.vertical, Spacing.xs)
    }
}
