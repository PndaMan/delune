import Observation
import SwiftUI
import UniformTypeIdentifiers

/// Screens pushed inside the Downloads tab.
enum DownloadsRoute: Hashable, Sendable {
    case requests
    /// Everything ready to check, and what was imported lately.
    case readyToCheck
    /// One download's check, by job id.
    case review(String)
}

/// The Downloads tab's navigation, so links (and demo screenshots) can push into it.
@MainActor
@Observable
final class DownloadsNavigation {
    static let shared = DownloadsNavigation()
    var path: [DownloadsRoute] = []
    /// The download whose sheet is open.
    var openJob: DownloadJob?
    /// The hunt whose sheet is open.
    var openHunt: Hunt?
}

/// Ready to check, requests, best copies and every download on the way: covers first, progress
/// as a ring over the cover, speed and place in line as plain words (web: downloads page, spec B
/// §1). Review lives here, at the top, as Ready to check.
struct DownloadsView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var navigation = DownloadsNavigation.shared
    @State private var confirmingRemove: DownloadJob?
    @State private var confirmingStop: Hunt?
    @State private var declining: MusicRequest?
    @State private var picking = false
    @State private var addMusic = AddMusicModel.shared
    @Namespace private var zoom

    private var model: DownloadsModel { app.downloads }
    private var hunts: [Hunt] { app.hunts.active }
    private var requests: RequestsModel { RequestsModel.shared }
    /// Ready ones show under Ready to check instead, failed ones under Failed.
    private var jobs: [DownloadJob] { model.active.filter { $0.status != .ready && $0.status != .failed } }
    private var failed: [DownloadJob] { model.active.filter { $0.status == .failed } }
    @State private var confirmingClearFailed = false

    var body: some View {
        NavigationStack(path: $navigation.path) {
            list
                .nightSky()
                .deluneTopBar("Downloads") { moreMenu }
                .toolbar {
                    if app.canDownload {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Add music", systemImage: "plus") { picking = true }
                        }
                    }
                }
                .navigationDestination(for: DownloadsRoute.self) { route in
                    switch route {
                    case .requests: RequestsView()
                    case .readyToCheck: ReadyToCheckView()
                    case .review(let id):
                        // Always a screen, even once the download is gone: an empty destination is
                        // a black page. The detail view keeps what it first saw and goes back by itself.
                        ReviewDetailView(jobID: id, initial: app.downloads.job(id: id))
                            .navigationTransition(.zoom(sourceID: id, in: zoom))
                    }
                }
        }
        .environment(\.reviewZoom, zoom)
        .reviewDiscardDialog()
        .confirmDeleteDownload($confirmingRemove) { job in
            Task { await model.remove(job) }
        }
        .confirmationDialog(
            "Stop getting \(confirmingStop?.album ?? "it")?",
            isPresented: Binding(get: { confirmingStop != nil }, set: { if !$0 { confirmingStop = nil } }),
            titleVisibility: .visible,
            presenting: confirmingStop
        ) { hunt in
            Button("Stop", role: .destructive) { Task { await app.hunts.stop(hunt) } }
            Button("Keep it", role: .cancel) {}
        } message: { _ in
            Text("The copy downloading now goes too.")
        }
        .glassSheet(item: $navigation.openHunt, detents: [.medium, .large]) { hunt in
            HuntDetailView(huntID: hunt.id, fallback: hunt)
        }
        .glassSheet(item: $navigation.openJob, detents: [.medium, .large]) { job in
            JobSheet(jobID: job.id, fallback: job)
        }
        .modifier(DeclineReasonAlert(request: $declining))
        .fileImporter(isPresented: $picking, allowedContentTypes: AddMusicModel.pickable, allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { addMusic.add(urls) }
        }
        .confirmationDialog(
            "Delete \(Format.plural(model.clearableFailed.count, "failed download"))?",
            isPresented: $confirmingClearFailed, titleVisibility: .visible
        ) {
            Button("Delete", role: .destructive) { Task { await model.clear(model.clearableFailed) } }
        } message: {
            Text("What arrived of them goes too.")
        }
        .task { await requests.refresh() }
        .onChange(of: model.jobs.count) { Task { await requests.refresh() } }
    }

    private var ready: [DownloadJob] { model.readyForReview }

    private func openPendingReview(_ proxy: ScrollViewProxy) {
        guard router.pendingReview else { return }
        let album = router.reviewAlbum.map { Format.albumName($0).lowercased() }
        if let album, let job = ready.first(where: { Format.albumName($0.title).lowercased() == album }) {
            navigation.path = [.review(job.id)]
        } else if ready.count == 1 {
            navigation.path = [.review(ready[0].id)]
        } else if !ready.isEmpty {
            withAnimation { proxy.scrollTo("ready-to-check", anchor: .top) }
        } else if !model.loaded {
            return  // Wait for the list.
        }
        router.reviewOpened()
    }
    private var isEmpty: Bool {
        jobs.isEmpty && failed.isEmpty && hunts.isEmpty && requests.current.isEmpty && ready.isEmpty && addMusic.sending == nil
    }

    private var list: some View {
        ScrollViewReader { proxy in
            List {
                PageTitle("Downloads").titleRow()

                if !model.loaded && model.jobs.isEmpty && hunts.isEmpty {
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
                    .titleRow()
                } else if isEmpty {
                    EmptyState("Nothing downloading", illumination: 0.25, actionTitle: "Find an album") {
                        router.go(.tab(.search))
                    }
                    .titleRow()
                }

                if let problem = ReviewActions.shared.problem {
                    Text(problem).font(.plex(.detail)).foregroundStyle(.danger).titleRow()
                }

                if let sending = addMusic.sending {
                    AddMusicRow(sending: sending).flatListRow()
                }

                if !ready.isEmpty {
                    Section {
                        ReadyToCheckRows(jobs: ready)
                    } header: {
                        SectionHeader("Ready to check") { navigation.path.append(.readyToCheck) }
                            .id("ready-to-check")
                    }
                }

                if !requests.current.isEmpty {
                    Section {
                        ForEach(requests.current) { request in
                            RequestRow(request: request) { declining = $0 }
                                .modifier(RequestActions(request: request) { declining = $0 })
                                .flatListRow()
                        }
                    } header: {
                        SectionHeader(app.canApprove ? "Requests" : "Your requests") {
                            navigation.path.append(.requests)
                        }
                    }
                }

                if !hunts.isEmpty {
                    Section {
                        ForEach(hunts) { hunt in
                            // Get sits beside the row's button, so each takes its own taps.
                            HStack(spacing: Spacing.xs) {
                                Button {
                                    Haptics.light()
                                    navigation.openHunt = hunt
                                } label: {
                                    HuntRow(hunt: hunt)
                                }
                                .buttonStyle(.plain)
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
                        SectionHeader("Best copies")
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
                            .buttonStyle(.plain)
                            .flatListRow()
                            .modifier(JobActions(job: job, confirmRemove: { confirmingRemove = $0 }))
                        }
                    } header: {
                        if !hunts.isEmpty || !requests.current.isEmpty || !ready.isEmpty { SectionHeader("On the way") }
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
                            .buttonStyle(.plain)
                            .flatListRow()
                            .modifier(JobActions(job: job, confirmRemove: { confirmingRemove = $0 }))
                        }
                    } header: {
                        SectionHeader("Failed")
                    }
                }

                if requests.current.isEmpty, !requests.requests.isEmpty {
                    Button { navigation.path.append(.requests) } label: {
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
                Haptics.light()
                await model.refresh()
                await app.hunts.refresh()
                await app.wishlist.refresh()
                await requests.refresh()
            }
            .onChange(of: router.huntsFocus) {
                guard let first = hunts.first else { return }
                withAnimation { proxy.scrollTo(first.id, anchor: .top) }
            }
            // A review link (push, inbox, delune://open/review) opens the check it means, even at
            // a cold launch before the list has loaded.
            .onChange(of: router.reviewFocus, initial: true) { openPendingReview(proxy) }
            .onChange(of: ready.map(\.id)) { openPendingReview(proxy) }
            .onChange(of: model.loaded) { openPendingReview(proxy) }
        }
    }

    /// Wishlist, History and the bulk actions, under ⋯ in the top bar; Add music is its own +.
    @ViewBuilder
    private var moreMenu: some View {
        if app.canDownload {
            Button { router.showingWishlist = true } label: {
                Label("Wishlist", systemImage: "bookmark")
            }
        }
        Button { router.present(.history) } label: {
            Label("History", systemImage: "clock.arrow.circlepath")
        }
        if !model.pausable.isEmpty || !model.clearableFinished.isEmpty || !model.clearableFailed.isEmpty {
            Divider()
            if !model.pausable.isEmpty {
                Button { Task { await model.pauseAll() } } label: { Label("Pause all", systemImage: "pause") }
            }
            if !model.clearableFinished.isEmpty {
                Button { Task { await model.clear(model.clearableFinished) } } label: {
                    Label("Clear finished", systemImage: "checkmark.circle")
                }
            }
            if !model.clearableFailed.isEmpty {
                Button(role: .destructive) { confirmingClearFailed = true } label: {
                    Label("Clear failed", systemImage: "trash")
                }
            }
        }
    }

    @ViewBuilder
    private func huntMenu(_ hunt: Hunt) -> some View {
        if hunt.canRetry {
            Button { Task { try? await app.hunts.retry(hunt) } } label: {
                Label("Search again", systemImage: "arrow.clockwise")
            }
        }
        Button(role: .destructive) { stop(hunt) } label: {
            Label("Stop", systemImage: "xmark")
        }
    }

    /// Asks first only when a copy downloading for it would be thrown away.
    private func stop(_ hunt: Hunt) {
        if hunt.stoppingDeletesFiles {
            confirmingStop = hunt
        } else {
            Task { await app.hunts.stop(hunt) }
        }
    }
}

/// Swipes and the long-press menu on a download.
struct JobActions: ViewModifier {
    let job: DownloadJob
    var confirmRemove: (DownloadJob) -> Void

    @Environment(AppModel.self) private var app
    private var model: DownloadsModel { app.downloads }

    /// The files came from the server itself (no Soulseek folder), so there's no one else to ask.
    private var fetched: Bool { job.folder.isEmpty }

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                Button(role: .destructive) { confirmRemove(job) } label: {
                    Label("Delete", systemImage: "trash")
                }
                if job.isRunning {
                    Button {
                        Haptics.light()
                        Task { await model.stop(job) }
                    } label: {
                        Label("Pause", systemImage: "pause.fill")
                    }
                    // Pausing isn't a warning: a quiet ground, not orange.
                    .tint(.swipeNeutral)
                } else if job.isStopped, !fetched {
                    Button {
                        Haptics.light()
                        Task { await model.resume(job) }
                    } label: {
                        Label("Resume", systemImage: "play.fill")
                    }
                    .tint(.brand)
                }
            }
            .swipeActions(edge: .leading) {
                if job.status == .ready {
                    Button { Router.shared.openReview(job.id) } label: { Label("Review", systemImage: "tray") }
                        .tint(.brand)
                } else if !fetched {
                    Button { model.anotherSource(job) } label: {
                        Label("Try someone else", systemImage: "person.crop.circle.badge.questionmark")
                    }
                    .tint(.swipeNeutral)
                }
            }
            .contextMenu { JobMenu(job: job, confirmRemove: confirmRemove) }
    }
}

/// Everything you can do to a download, for menus.
struct JobMenu: View {
    let job: DownloadJob
    var confirmRemove: (DownloadJob) -> Void
    @Environment(AppModel.self) private var app
    private var model: DownloadsModel { app.downloads }
    private var fetched: Bool { job.folder.isEmpty }

    var body: some View {
        if job.status == .ready {
            Button { Router.shared.openReview(job.id) } label: { Label("Review", systemImage: "tray") }
        }
        if job.isRunning {
            Button { Task { await model.stop(job) } } label: {
                Label("Pause", systemImage: "pause.fill")
            }
            if let place = job.waitingForSlot, place > 1 {
                Button { Task { await model.prioritise(job) } } label: {
                    Label("Start next", systemImage: "arrow.up.to.line")
                }
            }
        } else if job.isStopped, !fetched {
            Button { Task { await model.resume(job) } } label: { Label("Resume", systemImage: "play.fill") }
            Button { model.anotherSource(job) } label: {
                Label("Try someone else", systemImage: "person.crop.circle.badge.questionmark")
            }
        }
        if job.isStopped {
            Button { Router.shared.search("\(job.parent ?? "") \(Format.albumName(job.title))") } label: {
                Label("Find another copy", systemImage: "magnifyingglass")
            }
        }
        Divider()
        Button(role: .destructive) { confirmRemove(job) } label: {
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
                .font(.plex(.detail, weight: .semibold))
                .buttonStyle(.glass)
                .tint(.brand)
                .controlSize(.small)
        } else if job.isPlaceholder, job.status != .failed {
            StartingMark()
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

/// Asks before a download's files are deleted, the same words everywhere (web: DELETE_DOWNLOAD).
extension View {
    func confirmDeleteDownload(_ job: Binding<DownloadJob?>, delete: @escaping (DownloadJob) -> Void) -> some View {
        confirmationDialog(
            "Delete this download and its files?",
            isPresented: Binding(get: { job.wrappedValue != nil }, set: { if !$0 { job.wrappedValue = nil } }),
            titleVisibility: .visible,
            presenting: job.wrappedValue
        ) { job in
            Button("Delete", role: .destructive) { delete(job) }
            Button("Keep it", role: .cancel) {}
        }
    }
}

/// One download up close: its files one by one, and every action as a button.
struct JobSheet: View {
    let jobID: String
    let fallback: DownloadJob

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var confirmingDelete: DownloadJob?
    private var job: DownloadJob { app.downloads.job(id: jobID) ?? fallback }
    private var model: DownloadsModel { app.downloads }
    private var fetched: Bool { job.folder.isEmpty }

    var body: some View {
        NavigationStack {
            List {
                header.titleRow()
                actions.titleRow()
                Section {
                    ForEach(Array(job.files.enumerated()), id: \.element.path) { index, file in
                        fileRow(file, number: index + 1).flatListRow()
                    }
                } header: {
                    SectionHeader(Format.plural(job.files.count, "file"))
                }
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
            }
        }
        .confirmDeleteDownload($confirmingDelete) { job in
            // Close first, then the row leaves the list behind.
            dismiss()
            model.removeAfterTransition(job)
        }
        .onChange(of: app.downloads.job(id: jobID) == nil) { _, gone in
            // Deleted somewhere else: nothing left to show.
            if gone, app.downloads.loaded { dismiss() }
        }
        // Fresh when it opens; live updates keep it so.
        .task { await app.downloads.refresh() }
    }

    private var header: some View {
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
                if !job.isPlaceholder {
                    StartStatus(id: job.id) { model.anotherSource(job) }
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
                } else if job.isRunning {
                    action("Pause", "pause.fill") { Task { await model.stop(job) } }
                } else if job.isStopped, !fetched {
                    action("Resume", "play.fill", prominent: true) { Task { await model.resume(job) } }
                }
                Menu {
                    if job.isRunning, let place = job.waitingForSlot, place > 1 {
                        Button { Task { await model.prioritise(job) } } label: {
                            Label("Start next", systemImage: "arrow.up.to.line")
                        }
                    }
                    if job.isStopped, !fetched {
                        Button { model.anotherSource(job) } label: {
                            Label("Try someone else", systemImage: "person.crop.circle.badge.questionmark")
                        }
                    }
                    if job.isStopped {
                        Button {
                            dismiss()
                            Router.shared.search("\(job.parent ?? "") \(Format.albumName(job.title))")
                        } label: {
                            Label("Find another copy", systemImage: "magnifyingglass")
                        }
                    }
                    Divider()
                    Button(role: .destructive) { confirmingDelete = job } label: {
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
            Button {
                Haptics.light()
                run()
            } label: {
                Label(title, systemImage: systemImage)
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .controlSize(.large)
            .font(.plex(.bodyMedium))
        } else {
            Button {
                Haptics.light()
                run()
            } label: {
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
                if let error = file.error {
                    Text(error).font(.plex(.footnote)).foregroundStyle(.danger).lineLimit(2)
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
        case .cancelled: "Stopped"
        case .unknown: ""
        }
    }
}
