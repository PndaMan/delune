import Observation
import SwiftUI
import UniformTypeIdentifiers

/// Screens pushed inside the Downloads tab. Search's pages (an album, its artist) push here too.
enum DownloadsRoute: Hashable, Sendable {
    case requests
    /// Everything ready to check, and what was imported lately.
    case readyToCheck
    /// One download's check, by job id.
    case review(String)
    /// Everything downloaded and requested, from ⋯.
    case history
    /// What delune keeps looking for, from ⋯ and "On your wishlist" toasts.
    case wishlist
    /// Better copies of what the library holds, from ⋯ (people who approve) and better-copy alerts.
    case upgrades
}

/// The Downloads tab's navigation, so links (and demo screenshots) can push into it.
@MainActor
@Observable
final class DownloadsNavigation {
    static let shared = DownloadsNavigation()
    /// Downloads' own pages and Search's (an album opened from a row stays in this tab).
    var path = NavigationPath()
    /// The download whose sheet is open.
    var openJob: DownloadJob?
    /// The hunt whose sheet is open.
    var openHunt: Hunt?
    /// How deep each open check sits, so one can be closed by job id (`ReviewNavigation.close`).
    var reviewDepth: [String: Int] = [:]

    /// Downloads at this page alone.
    func show(_ route: DownloadsRoute) {
        path = NavigationPath([route])
    }

    /// An album's page, pushed here: every album row opens the album, in the tab you're in.
    func openAlbum(title: String, artist: String?) {
        path.append(SearchRoute.album(AlbumHit(title: title, artist: artist ?? "")))
    }
}

/// Ready to check, requests, best copies and every download on the way: covers first, progress
/// as a ring over the cover, speed and place in line as plain words (web: downloads page, spec B
/// §1). Review lives here, at the top, as Ready to check.
struct DownloadsView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var navigation = DownloadsNavigation.shared
    @State private var declining: MusicRequest?
    @State private var addMusic = AddMusicModel.shared
    @Namespace private var zoom

    private var model: DownloadsModel { app.downloads }
    private var requests: RequestsModel { RequestsModel.shared }
    /// One row per album: a hunt's download is its hunt's row, a request folds into what it started.
    private var sections: DownloadsList {
        DownloadsList(active: model.active, ready: model.readyForReview, hunts: app.hunts.active, requests: requests.current)
    }

    var body: some View {
        NavigationStack(path: $navigation.path) {
            list
                .reportScreen("downloads")
                .nightSky()
                .deluneTopBar("Downloads") { moreMenu }
                .toolbar {
                    if app.canDownload {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Add music", systemImage: "plus") { addMusic.picking = true }
                        }
                    }
                }
                .navigationDestination(for: DownloadsRoute.self) { route in
                    Group {
                        switch route {
                        case .requests: RequestsView()
                        case .readyToCheck: ReadyToCheckView()
                        case .review(let id):
                            // Always a screen, even once the download is gone: an empty destination is
                            // a black page. The detail view keeps what it first saw and goes back by itself.
                            ReviewDetailView(jobID: id, initial: app.downloads.job(id: id))
                                .navigationTransition(.zoom(sourceID: id, in: zoom))
                        case .history: HistoryScreen()
                        case .wishlist: WishlistView()
                        case .upgrades: UpgradesView()
                        }
                    }
                    .reportScreen("downloads", route)
                }
                .searchDestinations()
        }
        .environment(\.reviewZoom, zoom)
        .huntSheet($navigation.openHunt) { navigation.path.append(SearchRoute.album($0)) }
        .glassSheet(item: $navigation.openJob, detents: [.medium, .large]) { job in
            JobSheet(jobID: job.id, fallback: job).reportSheet("job")
        }
        .modifier(DeclineReasonAlert(request: $declining))
        .fileImporter(isPresented: $addMusic.picking, allowedContentTypes: AddMusicModel.pickable, allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { addMusic.add(urls) }
        }
        .task { await requests.refresh() }
        .onChange(of: model.jobs.count) { Task { await requests.refresh() } }
    }

    private var ready: [DownloadJob] { model.readyForReview }

    private func openPendingReview(_ proxy: ScrollViewProxy) {
        guard router.pendingReview else { return }
        let album = router.reviewAlbum.map { Format.albumName($0).lowercased() }
        if let album, let job = ready.first(where: { Format.albumName($0.title).lowercased() == album }) {
            navigation.show(.review(job.id))
        } else if ready.count == 1 {
            navigation.show(.review(ready[0].id))
        } else if !ready.isEmpty {
            withAnimation { proxy.scrollTo("ready-to-check", anchor: .top) }
        } else if !model.loaded {
            return  // Wait for the list.
        }
        router.reviewOpened()
    }
    private var list: some View {
        ScrollViewReader { proxy in
            let shown = self.sections
            let hunts = shown.hunts, jobs = shown.onTheWay, failed = shown.failed
            let shownRequests = shown.requests
            List {
                PageTitle("Downloads").titleRow()

                if !model.loaded && model.jobs.isEmpty && app.hunts.active.isEmpty {
                    Group {
                        if app.connection.showsBanner {
                            // Offline: the capsule under the top bar says so, with its Try again.
                            EmptyView()
                        } else if let error = app.loadFailure(model.error) {
                            ErrorState(message: error, retrying: {
                                app.connection.reconnect()
                                await model.refresh()
                            })
                        } else {
                            LoadingState(inList: true)
                        }
                    }
                    .titleRow()
                } else if shown.isEmpty, addMusic.sending == nil {
                    EmptyState("Nothing downloading", illumination: 0.25, actionTitle: "Find an album") {
                        router.go(.tab(.search))
                    }
                    .titleRow()
                }

                if let sending = addMusic.sending {
                    AddMusicRow(sending: sending).flatListRow()
                }

                if !ready.isEmpty {
                    Section {
                        ReadyToCheckRows(jobs: ready)
                    } header: {
                        SectionHeader("Ready to check", inList: true) { navigation.path.append(DownloadsRoute.readyToCheck) }
                            .id("ready-to-check")
                    }
                }

                if !shownRequests.isEmpty {
                    Section {
                        ForEach(shownRequests) { request in
                            RequestRow(request: request) { declining = $0 }
                                .modifier(RequestActions(request: request) { declining = $0 })
                                .flatListRow()
                        }
                    } header: {
                        SectionHeader(app.canApprove ? "Requests" : "Your requests", inList: true) {
                            navigation.path.append(DownloadsRoute.requests)
                        }
                    }
                }

                if !hunts.isEmpty {
                    Section {
                        ForEach(hunts) { hunt in
                            // Get sits beside the row's button, so each takes its own taps.
                            HStack(spacing: Spacing.xs) {
                                Button {
                                    navigation.openHunt = hunt
                                } label: {
                                    HuntRow(hunt: hunt)
                                }
                                .buttonStyle(.row)
                                if let offer = hunt.freeOffer, hunt.mayGetFree(app.me) {
                                    FreeGetButton(hunt: hunt, offer: offer)
                                }
                            }
                            .id(hunt.id)
                            .flatListRow()
                            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                                Button(role: .destructive) { stop(hunt) } label: {
                                    Label("Stop", systemImage: "xmark")
                                }
                            }
                            .contextMenu { huntMenu(hunt) }
                        }
                    } header: {
                        SectionHeader("Best copies", inList: true)
                    }
                }

                if !jobs.isEmpty {
                    Section {
                        ForEach(jobs) { job in
                            Button {
                                navigation.openJob = job
                            } label: {
                                DownloadRow(job: job, speed: model.speeds[job.id])
                            }
                            .buttonStyle(.row)
                            .flatListRow()
                            .modifier(JobActions(job: job))
                        }
                    } header: {
                        if !hunts.isEmpty || !shownRequests.isEmpty || !ready.isEmpty { SectionHeader("On the way", inList: true) }
                    }
                }

                if !failed.isEmpty {
                    Section {
                        ForEach(failed) { job in
                            Button {
                                navigation.openJob = job
                            } label: {
                                DownloadRow(job: job, speed: nil)
                            }
                            .buttonStyle(.row)
                            .flatListRow()
                            .modifier(JobActions(job: job))
                        }
                    } header: {
                        SectionHeader("Failed", inList: true)
                    }
                }

                if shownRequests.isEmpty, !requests.requests.isEmpty {
                    Button { navigation.path.append(DownloadsRoute.requests) } label: {
                        HStack {
                            Text("Requests")
                            Spacer()
                            Text("\(requests.requests.count)").monospacedDigit().foregroundStyle(.inkSecondary)
                            Image(systemName: "chevron.right")
                                .font(.glyph(.footnote, weight: .semibold))
                                .foregroundStyle(.inkTertiary)
                        }
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .padding(.vertical, Spacing.s)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    .padding(.top, Spacing.xs)
                }

                Color.clear.frame(height: Spacing.end).titleRow()
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .refreshable {
                Haptics.impact()
                await model.refresh()
                await app.hunts.refresh()
                await app.wishlist.refresh()
                await requests.refresh()
            }
            .onChange(of: router.huntsFocus) {
                guard let first = shown.hunts.first else { return }
                withAnimation { proxy.scrollTo(first.id, anchor: .top) }
            }
            // A review link (push, inbox, delune://open/review) opens the check it means, even at
            // a cold launch before the list has loaded.
            .onChange(of: router.reviewFocus, initial: true) { openPendingReview(proxy) }
            .onChange(of: ready.map(\.id)) { openPendingReview(proxy) }
            .onChange(of: model.loaded) { openPendingReview(proxy) }
        }
    }

    /// Wishlist, Upgrades and History, each a page here, then the bulk actions, under ⋯ in the top
    /// bar; Add music is its own +.
    @ViewBuilder
    private var moreMenu: some View {
        if app.canDownload {
            Button { navigation.path.append(DownloadsRoute.wishlist) } label: {
                Label("Wishlist", systemImage: "bookmark")
            }
        }
        if app.canApprove {
            Button { navigation.path.append(DownloadsRoute.upgrades) } label: {
                Label("Upgrades", systemImage: "arrow.up.circle")
            }
        }
        Button { navigation.path.append(DownloadsRoute.history) } label: {
            Label("History", systemImage: "clock.arrow.circlepath")
        }
        if !model.pausable.isEmpty || !model.clearableFinished.isEmpty || !model.clearableFailed.isEmpty {
            Divider()
            if !model.pausable.isEmpty {
                Button { Task { await model.pauseAll() } } label: { Label("Pause all", systemImage: "pause.fill") }
            }
            if !model.clearableFinished.isEmpty {
                Button { model.hideFinished(model.clearableFinished) } label: {
                    Label("Clear finished", systemImage: "checkmark.circle")
                }
            }
            if !model.clearableFailed.isEmpty {
                Button(role: .destructive) { model.clearWithUndo(model.clearableFailed) } label: {
                    Label("Clear failed", systemImage: "trash")
                }
            }
        }
    }

    @ViewBuilder
    private func huntMenu(_ hunt: Hunt) -> some View {
        if hunt.controls(for: app.me).retry {
            Button { Task { try? await app.hunts.retry(hunt) } } label: {
                Label("Search again", systemImage: "arrow.clockwise")
            }
            Divider()
        }
        Button(role: .destructive) { stop(hunt) } label: {
            Label("Stop", systemImage: "xmark")
        }
    }

    /// At once, with Undo: the server only hears (and a copy downloading goes) when the toast does.
    private func stop(_ hunt: Hunt) {
        app.hunts.stopWithUndo(hunt)
    }
}

/// Swipes and the long-press menu on a download. Delete goes at once with Undo (Mail).
struct JobActions: ViewModifier {
    let job: DownloadJob

    @Environment(AppModel.self) private var app
    private var model: DownloadsModel { app.downloads }
    private var controls: JobControls { job.controls }

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                Button(role: .destructive) { model.removeWithUndo(job) } label: {
                    Label("Delete", systemImage: "trash")
                }
                if controls.pause {
                    Button {
                        Haptics.impact()
                        Task { await model.stop(job) }
                    } label: {
                        Label("Pause", systemImage: "pause.fill")
                    }
                    // Pausing isn't a warning: a quiet ground, not orange.
                    .tint(.swipeNeutral)
                } else if controls.resume || controls.tryAgain {
                    Button {
                        Haptics.impact()
                        Task { await model.resume(job) }
                    } label: {
                        controls.resume ? Label("Resume", systemImage: "play.fill") : Label("Try again", systemImage: "arrow.clockwise")
                    }
                    .tint(.brand)
                }
            }
            .swipeActions(edge: .leading) {
                if job.status == .ready {
                    Button { Router.shared.openReview(job.id) } label: { Label("Review", systemImage: "tray") }
                        .tint(.brand)
                } else if controls.anotherSource {
                    Button { model.anotherSource(job) } label: {
                        Label("Try someone else", systemImage: "person.crop.circle.badge.questionmark")
                    }
                    .tint(.swipeNeutral)
                }
            }
            .contextMenu { JobMenu(job: job) }
    }
}

/// Everything you can do to a download, for menus.
struct JobMenu: View {
    let job: DownloadJob
    @Environment(AppModel.self) private var app
    private var model: DownloadsModel { app.downloads }

    var body: some View {
        let controls = job.controls
        if job.status == .ready {
            Button { Router.shared.openReview(job.id) } label: { Label("Review", systemImage: "tray") }
        }
        if controls.pause {
            Button { Task { await model.stop(job) } } label: {
                Label("Pause", systemImage: "pause.fill")
            }
        }
        if controls.startNext {
            Button { Task { await model.prioritise(job) } } label: {
                Label("Start next", systemImage: "arrow.up.to.line")
            }
        }
        if controls.resume {
            Button { Task { await model.resume(job) } } label: { Label("Resume", systemImage: "play.fill") }
        } else if controls.tryAgain {
            Button { Task { await model.resume(job) } } label: { Label("Try again", systemImage: "arrow.clockwise") }
        }
        if controls.anotherSource {
            Button { model.anotherSource(job) } label: {
                Label("Try someone else", systemImage: "person.crop.circle.badge.questionmark")
            }
        }
        if controls.findAnother {
            // The results push here, in Downloads, as the hunt sheet's Find does.
            Button { DownloadsNavigation.shared.path.append(SearchRoute.find(JobSheet.findQuery(job))) } label: {
                Label("Find another copy", systemImage: "magnifyingglass")
            }
        }
        Divider()
        Button(role: .destructive) { model.removeWithUndo(job) } label: {
            Label("Delete", systemImage: "trash")
        }
    }
}

/// One download: the cover (with a ring filling as files arrive), the album, then its artist and where
/// it's at in its colour. Two lines, as on History, the wishlist and the web.
struct DownloadRow: View {
    let job: DownloadJob
    let speed: Double?
    @Environment(AppModel.self) private var app

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            JobArtwork(job: job, size: CoverSize.row, progress: job.isRunning ? job.progress : nil)
                .opacity(job.isStopped ? 0.55 : 1)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(Format.albumName(job.title))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                detailLine
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    // Why it failed is worth reading whole.
                    .lineLimit(job.status == .failed ? 2 : 1)
                // Try someone else, on its way or turned down.
                if !job.isPlaceholder {
                    StartStatus(id: job.id) { app.downloads.anotherSource(job) }
                }
            }
            Spacer(minLength: Spacing.xs)
            trailing
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private var trailing: some View {
        if job.status == .ready {
            // A row's button, not the screen's: one filled action per screen.
            Button("Review") { Router.shared.openReview(job.id) }
                .rowButton()
                .tint(.brand)
        } else if job.isPlaceholder, job.status != .failed {
            StartingMark()
        } else if job.status == .failed, job.isPlaceholder || job.controls.tryAgain {
            // Apple Music and the App Store: an inline retry on a failed download.
            RowIconButton("Try again", systemImage: "arrow.clockwise") { retry() }
        } else if job.controls.resume {
            // ▶ only ever resumes a pause; it never means play the album.
            RowIconButton("Resume", systemImage: "play.fill") { retry() }
        } else if job.isRunning {
            // The figure and the speed on the detail size: the row keeps three sizes.
            VStack(alignment: .trailing, spacing: Spacing.hair) {
                Text("\(Int((job.progress * 100).rounded()))%")
                    .font(.plex(.detail, weight: .medium))
                    .foregroundStyle(job.status == .downloading ? Color.ink : .inkSecondary)
                if job.status == .downloading, let speed, speed >= 1 {
                    Text(Format.speed(speed))
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                }
            }
            .monospacedDigit()
        }
    }

    private func retry() {
        Haptics.impact()
        Task { await app.downloads.resume(job) }
    }

    /// "Radiohead, for Maya, track 7 of 10 from vinylghost", the state in its colour.
    private var detailLine: Text {
        var who = job.parent ?? job.username
        if let by = job.requestedBy, by != app.me?.username { who += ", for \(by.firstName)" }
        let state = JobDescription.describe(job)
        guard !state.isEmpty else { return Text(who) }
        // Errors and Soulseek names keep their case.
        let shown = job.status == .failed || state.hasPrefix(job.username) ? state : state.lowercasedFirst
        let mark = tone.icon.map { Text("\(Image(systemName: $0)) ") } ?? Text("")
        return Text("\(who), \(Text("\(mark)\(shown)").foregroundStyle(tone.color))")
    }

    private var tone: (icon: String?, color: Color) {
        switch job.status {
        case .ready: ("checkmark.circle", .statusGood)
        case .failed: ("exclamationmark.circle", .danger)
        case .downloading: (nil, .ink)
        default: (nil, .inkSecondary)
        }
    }
}

extension String {
    /// "Track 3 of 10" after a comma: "Radiohead, track 3 of 10".
    var lowercasedFirst: String { prefix(1).lowercased() + dropFirst() }
}

/// One download up close: its files one by one, and every action as a button.
struct JobSheet: View {
    let jobID: String
    let fallback: DownloadJob
    /// Pushed in the stack that opened it (a release's progress row) instead of a sheet of its own,
    /// so it never opens over another sheet (simplicity audit S23).
    var asPage = false

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    /// Find another copy, on the page: the results push over it.
    @State private var finding: String?
    private var job: DownloadJob { app.downloads.job(id: jobID) ?? fallback }
    private var model: DownloadsModel { app.downloads }
    private var controls: JobControls { job.controls }

    /// What Find another copy searches for.
    static func findQuery(_ job: DownloadJob) -> String {
        "\(job.parent ?? "") \(Format.albumName(job.title))".trimmingCharacters(in: .whitespaces)
    }

    var body: some View {
        if asPage {
            content
                .detailPage(Format.albumName(job.title))
                .findDestination($finding)
        } else {
            NavigationStack { content.sheetCloseButton() }
        }
    }

    private var content: some View {
        List {
            header.titleRow()
            actions.titleRow()
            Section {
                ForEach(Array(job.files.enumerated()), id: \.element.path) { index, file in
                    fileRow(file, number: index + 1).flatListRow()
                }
            } header: {
                SectionHeader(Format.plural(job.files.count, "file"), inList: true)
            }
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .onChange(of: app.downloads.job(id: jobID) == nil) { _, gone in
            // Deleted somewhere else: nothing left to show.
            if gone, app.downloads.loaded { dismiss() }
        }
        // Fresh when it opens; live updates keep it so.
        .task { await app.downloads.refresh() }
    }

    /// The cover and title open the album, pushed in Downloads behind the sheet (every album row
    /// opens the album). On a page it came from the album already.
    @ViewBuilder
    private var header: some View {
        if asPage {
            headerContent
        } else {
            headerButton
        }
    }

    private var headerButton: some View {
        Button {
            let job = job
            dismiss()
            DownloadsNavigation.shared.openAlbum(title: Format.albumName(job.title), artist: job.parent)
        } label: {
            headerContent.contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityHint("Opens the album")
    }

    private var headerContent: some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            JobArtwork(job: job, size: 104, progress: job.isRunning ? job.progress : nil)
                .shadow(color: .black.opacity(0.35), radius: 16, y: 8)
            // A sheet's title is 28, as on Release and Album; then two lines at the tracklist's size.
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                Text(Format.albumName(job.title))
                    .plexStyle(.title)
                    .foregroundStyle(.ink)
                    .lineLimit(3)
                Text(job.parent ?? job.username)
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                Text(JobDescription.describe(job))
                    .font(.plex(.body))
                    .foregroundStyle(job.status == .failed ? Color.danger : job.status == .ready ? .statusGood : .inkSecondary)
                    .lineLimit(3)
                // The reason alone: Try again is the button below (audit D7).
                if !job.isPlaceholder {
                    StartStatus(id: job.id)
                }
                if job.totalBytes > 0 {
                    Text("\(Format.bytes(job.bytes)) of \(Format.bytes(job.totalBytes))")
                        .font(.plex(.footnote))
                        .monospacedDigit()
                        .foregroundStyle(.inkTertiary)
                }
            }
        }
        .padding(.top, Spacing.l)
    }

    /// One button for the next step; everything else under ⋯.
    private var actions: some View {
        GlassEffectContainer(spacing: Spacing.xs) {
            HStack(spacing: Spacing.xs) {
                if job.status == .ready {
                    action("Review", "tray", prominent: true) {
                        dismiss()
                        Router.shared.openReview(job.id)
                    }
                } else if controls.pause {
                    action("Pause", "pause.fill") { Task { await model.stop(job) } }
                } else if controls.resume || controls.tryAgain || (job.isPlaceholder && job.status == .failed) {
                    // ▶ resumes a pause; a failed one gets ↻, never a play mark.
                    action(controls.resume ? "Resume" : "Try again", controls.resume ? "play.fill" : "arrow.clockwise", prominent: true) {
                        // A download starting again under the finger.
                        Haptics.impact()
                        Task { await model.resume(job) }
                    }
                }
                Menu {
                    if controls.startNext {
                        Button { Task { await model.prioritise(job) } } label: {
                            Label("Start next", systemImage: "arrow.up.to.line")
                        }
                    }
                    if controls.anotherSource {
                        Button { model.anotherSource(job) } label: {
                            Label("Try someone else", systemImage: "person.crop.circle.badge.questionmark")
                        }
                    }
                    if controls.findAnother {
                        Button {
                            // Pushed where you are: behind the sheet in Downloads, or over this page.
                            let query = Self.findQuery(job)
                            if asPage {
                                finding = query
                            } else {
                                dismiss()
                                DownloadsNavigation.shared.path.append(SearchRoute.find(query))
                            }
                        } label: {
                            Label("Find another copy", systemImage: "magnifyingglass")
                        }
                    }
                    Divider()
                    Button(role: .destructive) {
                        // The sheet closes and the row goes with Undo on the list behind it.
                        let job = job
                        dismiss()
                        model.removeWithUndo(job)
                    } label: {
                        Label("Delete", systemImage: "trash")
                    }
                } label: {
                    Image(systemName: "ellipsis").frame(width: 22, height: 22)
                }
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .controlSize(.large)
                .accessibilityLabel("More")
                Spacer(minLength: 0)
            }
            .padding(.vertical, Spacing.xxs)
        }
    }

    @ViewBuilder
    private func action(_ title: String, _ systemImage: String, prominent: Bool = false, _ run: @escaping () -> Void) -> some View {
        if prominent {
            Button(action: run) {
                Label(title, systemImage: systemImage)
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .controlSize(.large)
            .font(.plex(.bodyMedium))
        } else {
            Button(action: run) {
                Label(title, systemImage: systemImage)
            }
            .buttonStyle(.glass)
            .controlSize(.large)
            .font(.plex(.bodyMedium))
        }
    }

    private func fileRow(_ file: JobFile, number: Int) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
            Text("\(number)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(width: 24, alignment: .trailing)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(Format.trackTitle(file.name))
                    .font(.plex(.body))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                // Only a reason the header doesn't already give (audit D6).
                if let reason = JobDescription.fileReason(file, in: job) {
                    Text(reason).font(.plex(.footnote)).foregroundStyle(.danger).lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            Text(fileStatus(file))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(file.status == .done ? Color.statusGood : file.status == .failed ? .danger : .inkSecondary)
        }
        .padding(.vertical, Spacing.xs)
    }

    private func fileStatus(_ file: JobFile) -> String {
        switch file.status {
        case .transferring: file.size > 0 ? "\(Int(Double(file.bytes) / Double(file.size) * 100))%" : "Downloading"
        case .waiting: "Waiting"
        case .connecting: "Connecting"
        case .queued: file.placeInQueue.map { "In queue, #\($0)" } ?? "In queue"
        case .starting: "Starting"
        case .done: "Done"
        case .failed: "Failed"
        case .cancelled: "Paused"
        case .unknown: ""
        }
    }
}

/// A row's one trailing action as a round glass icon (↻ for a failed download, ▶ for a paused one).
struct RowIconButton: View {
    let title: String
    let systemImage: String
    let action: () -> Void

    init(_ title: String, systemImage: String, action: @escaping () -> Void) {
        self.title = title
        self.systemImage = systemImage
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Image(systemName: systemImage)
                .font(.glyph(.footnote, weight: .semibold))
                .frame(width: 18, height: 18)
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .tint(.brand)
        .controlSize(.small)
        .accessibilityLabel(title)
    }
}
