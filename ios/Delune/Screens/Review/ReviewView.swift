import Observation
import SwiftUI

/// Each download's check report, fetched once per review state and shared by the list and the
/// detail screen. While the server is still checking (202) it asks again every two seconds.
@MainActor
@Observable
final class ReviewReports {
    @OnePerLaunch static var shared = ReviewReports()

    private(set) var checks: [String: ReviewCheck] = [:]
    private(set) var errors: [String: String] = [:]
    @ObservationIgnored private var loading: Set<String> = []

    private var app: AppModel { AppModel.shared }

    func check(for job: DownloadJob) -> ReviewCheck? { checks[job.id] }

    /// Loads the report unless it's already here (or `force`).
    func load(_ job: DownloadJob, force: Bool = false) async {
        let id = job.id
        guard force || checks[id] == nil, !loading.contains(id) else { return }
        loading.insert(id)
        defer { loading.remove(id) }
        for _ in 0..<60 {
            if Task.isCancelled { return }
            do {
                if let found = try await app.api({ try await $0.reviewCheck(id) }) {
                    checks[id] = found
                    errors[id] = nil
                    return
                }
            } catch {
                errors[id] = APIError.message(error)
                return
            }
            try? await Task.sleep(for: .seconds(2))
        }
    }

    func set(_ check: ReviewCheck, for id: String) { checks[id] = check }

    func forget(_ id: String) {
        checks[id] = nil
        errors[id] = nil
    }

    /// Import (accepting faults first when that's what stands in the way). Returns an error to show.
    /// `refreshing: false` leaves the list as it is, for a detail screen to go back first. `join`: into
    /// the library's part of the album these may be the rest of.
    func importRelease(_ job: DownloadJob, join: Bool = false, after: Bool = false, refreshing: Bool = true) async -> String? {
        let id = job.id
        do {
            if join || after {
                let joined = try await app.api { try await $0.joinRest(id, after: after) }
                checks[id] = joined
                if let blocked = joined.report.blockedReason {
                    Haptics.error()
                    return blocked
                }
            } else if let check = checks[id], check.faulty {
                let accepted = try await app.api { try await $0.acceptFaults(id) }
                checks[id] = accepted
                if let blocked = accepted.report.blockedReason {
                    Haptics.error()
                    return blocked
                }
            }
            _ = try await app.api { try await $0.importRelease(id) }
            Haptics.success()
            if refreshing { await app.downloads.refresh() }
            return nil
        } catch {
            Haptics.error()
            return APIError.message(error)
        }
    }

    /// Gone at once, with Undo in a toast (Mail); the server deletes it when the toast goes.
    func discard(_ job: DownloadJob) {
        app.downloads.removeWithUndo(job)
    }
}

/// Review lives in the Downloads stack: opening and closing a download's check pushes and pops
/// there, so a delete on the detail screen (and demo screenshots) can go back first.
@MainActor
enum ReviewNavigation {
    static func open(_ jobID: String) {
        DownloadsNavigation.shared.path.append(DownloadsRoute.review(jobID))
    }

    /// Back to the page under this check, with whatever it pushed (an album) going too. The stack
    /// holds Search's pages as well, so it can't be searched by value: each check notes its depth.
    static func close(_ jobID: String) {
        let navigation = DownloadsNavigation.shared
        let depth = navigation.reviewDepth.removeValue(forKey: jobID) ?? navigation.path.count
        guard depth >= 1, navigation.path.count >= depth else { return }
        navigation.path.removeLast(navigation.path.count - depth + 1)
    }

    /// Back to the list, then the download goes (and its row with it, animated).
    static func discardFromDetail(_ job: DownloadJob) {
        close(job.id)
        Task {
            try? await Task.sleep(for: Removals.afterTransition)
            ReviewReports.shared.discard(job)
        }
    }
}

extension ReviewCheck {
    /// The verdict when something stands in the way: a blocker or tracks to look at. Nil when clean.
    var trouble: (text: String, icon: String, color: Color)? {
        if let blocked = report.blockedReason {
            return (blocked, "exclamationmark.circle", .danger)
        }
        let problems = problemTracks
        if problems > 0 {
            return ("\(Format.plural(problems, "track")) to look at", "exclamationmark.triangle", .warning)
        }
        return nil
    }
}

extension ReviewReport {
    /// The quality most tracks share (skipped ones aside), for one line per release.
    var mainQuality: (label: String, tier: QualityTier)? {
        let rated = tracks.filter { !$0.skipped }.compactMap { track in
            track.qualityLabel.map { (label: $0, tier: QualityTier(track.quality)) }
        }
        let groups = Dictionary(grouping: rated, by: \.label)
        guard let top = groups.max(by: { a, b in
            a.value.count == b.value.count ? a.key > b.key : a.value.count < b.value.count
        }) else { return nil }
        return (top.key, top.value[0].tier)
    }

    var runtime: Double { tracks.compactMap(\.durationSecs).reduce(0, +) }
}

/// The release in a line: a tick when it plays cleanly, its quality, the track count and length;
/// then what stands in the way, if anything. In a list row (`details: false`) just one of the two.
struct ReleaseQualityLine: View {
    let check: ReviewCheck
    var details = true

    var body: some View {
        let trouble = check.trouble
        if let trouble, !details {
            StatusLine(text: trouble.text, systemImage: trouble.icon, color: trouble.color, role: .detail)
        } else {
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                    if trouble == nil {
                        Image(systemName: "checkmark")
                            .font(.glyph(.caption, weight: .bold))
                            .foregroundStyle(.statusGood)
                            .accessibilityLabel("Plays cleanly")
                    }
                    if let quality = check.report.mainQuality {
                        Text(quality.label).foregroundStyle(quality.tier.color)
                    }
                    if details {
                        Text(summary).foregroundStyle(.inkSecondary)
                    }
                }
                .monospacedDigit()
                .lineLimit(1)
                if let trouble {
                    StatusLine(text: trouble.text, systemImage: trouble.icon, color: trouble.color, lineLimit: 3)
                }
            }
            // A row's line is the detail size, like every download row's; the sheet's facts are footnotes.
            .font(.plex(details ? .footnote : .detail))
        }
    }

    private var summary: String {
        let runtime = check.report.runtime
        let count = Format.plural(check.report.tracks.count, "track")
        return runtime > 0 ? "\(count), \(Format.runtime(runtime))" : count
    }
}

/// Who may import a job: managers always; others their own, when imports don't need approval.
@MainActor
func canImport(_ job: DownloadJob, app: AppModel) -> Bool {
    app.me?.mayImport(job) ?? false
}

extension EnvironmentValues {
    /// Where review covers zoom from, set by the Downloads stack.
    @Entry var reviewZoom: Namespace.ID? = nil
}

/// Importing and throwing away from the Ready to check rows, wherever they show.
@MainActor
@Observable
final class ReviewActions {
    @OnePerLaunch static var shared = ReviewActions()
    private(set) var importing: Set<String> = []

    func importNow(_ job: DownloadJob, join: Bool = false, after: Bool = false) {
        let reports = ReviewReports.shared
        importing.insert(job.id)
        Task {
            if reports.check(for: job) == nil { await reports.load(job) }
            let error = await reports.importRelease(job, join: join, after: after)
            importing.remove(job.id)
            Self.say(error)
        }
    }

    /// A failed import says why once, in a toast (audit D10): no line left behind on two lists.
    /// `importRelease` has buzzed already.
    static func say(_ error: String?) {
        guard let error else { return }
        Toasts.shared.show(error, tone: .error)
    }

    func discard(_ job: DownloadJob) {
        ReviewReports.shared.discard(job)
    }
}

/// Downloads waiting for a yes before they reach the library, as rows for a list: cover first, a
/// verdict under each, swipe right to import and left to throw away (web: review page, spec B §2).
struct ReadyToCheckRows: View {
    var jobs: [DownloadJob]

    @Environment(AppModel.self) private var app
    @Environment(\.reviewZoom) private var zoom
    private var reports: ReviewReports { ReviewReports.shared }
    private var actions: ReviewActions { ReviewActions.shared }

    var body: some View {
        ForEach(jobs) { job in
            NavigationLink(value: DownloadsRoute.review(job.id)) {
                ReviewRow(job: job, zoom: zoom, importing: actions.importing.contains(job.id) || job.importQueued == true)
            }
            .flatListRow()
            .swipeActions(edge: .leading, allowsFullSwipe: true) {
                if importable(job) {
                    Button { actions.importNow(job) } label: {
                        Label("Import", systemImage: "tray.and.arrow.down")
                    }
                    .tint(.brand)
                }
            }
            // A full swipe deletes, as in Mail: the toast's Undo is the way back.
            .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                Button(role: .destructive) { actions.discard(job) } label: {
                    Label("Delete", systemImage: "trash")
                }
            }
            .contextMenu {
                if importable(job) {
                    Button { actions.importNow(job) } label: { Label("Import", systemImage: "tray.and.arrow.down") }
                }
                Button { ReviewNavigation.open(job.id) } label: { Label("Check every track", systemImage: "waveform") }
                Divider()
                Button(role: .destructive) { actions.discard(job) } label: {
                    Label("Delete", systemImage: "trash")
                }
            }
            .task(id: job.review) {
                if job.review == .ready { await reports.load(job, force: true) }
            }
        }
    }

    /// The same rule as the swipe: nothing blocked unless it's only faulty.
    private func importable(_ job: DownloadJob) -> Bool {
        job.importQueued != true && canImport(job, app: app) && reports.check(for: job).map({ $0.report.blockedReason == nil || $0.faulty }) == true
    }
}

/// Everything ready to check, and what was imported lately: pushed from Downloads' header.
struct ReadyToCheckView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    private var ready: [DownloadJob] { app.downloads.readyForReview }
    private var imported: [DownloadJob] {
        Array(app.downloads.recentlyImported
            .sorted { ($0.importedAt ?? $0.createdAt) > ($1.importedAt ?? $1.createdAt) }.prefix(5))
    }

    var body: some View {
        List {
            PageTitle("Ready to check").titleRow()
            ImportAllCleanButton().titleRow()
            if ready.isEmpty && !app.downloads.loaded {
                LoadingState(inList: true).titleRow()
            } else if ready.isEmpty {
                EmptyState("Nothing to check", illumination: 0.5, actionTitle: "Find an album") {
                    router.go(.tab(.search))
                }
                .titleRow()
            } else {
                ReadyToCheckRows(jobs: ready)
            }

            if !imported.isEmpty {
                Section {
                    ForEach(imported) { job in
                        ImportedRow(job: job)
                            .flatListRow()
                            .contextMenu {
                                if app.canSearch {
                                    // The results push here, in Downloads, and Search keeps its own.
                                    Button {
                                        DownloadsNavigation.shared.path.append(
                                            SearchRoute.find("\(job.parent ?? "") \(Format.albumName(job.title))"))
                                    } label: {
                                        Label("Find another copy", systemImage: "magnifyingglass")
                                    }
                                    Divider()
                                }
                                Button(role: .destructive) { Task { await app.downloads.remove(job) } } label: {
                                    Label("Remove", systemImage: "minus.circle")
                                }
                            }
                            .swipeActions(edge: .trailing) {
                                Button(role: .destructive) { Task { await app.downloads.remove(job) } } label: {
                                    Label("Remove", systemImage: "minus.circle")
                                }
                            }
                    }
                } header: {
                    SectionHeader("Recently imported", inList: true)
                }
            }
            Color.clear.frame(height: Spacing.xxl).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .refreshable {
            Haptics.impact()
            await app.downloads.refresh()
        }
        .detailPage("Ready to check")
    }
}

/// A download in Review: big cover, album, artist, and the check's verdict.
private struct ReviewRow: View {
    let job: DownloadJob
    let zoom: Namespace.ID?
    var importing: Bool
    @Environment(AppModel.self) private var app

    private var check: ReviewCheck? { ReviewReports.shared.check(for: job) }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            cover
                .frame(width: 92, height: 92)
                .shadow(color: .black.opacity(0.35), radius: 12, y: 6)
                .modifier(ZoomSource(id: job.id, zoom: zoom))
            VStack(alignment: .leading, spacing: Spacing.hair) {
                // Row title and detail sizes, as every row in Downloads: the big cover is what stands out.
                Text(check?.report.album ?? Format.albumName(job.title))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(artistLine)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                Group {
                    if importing {
                        StatusLine(text: "Importing", color: .inkSecondary, spinning: true, role: .detail)
                    } else if let error = job.importError {
                        StatusLine(text: error, systemImage: "exclamationmark.circle", color: .danger, role: .detail)
                    } else if let check {
                        ReleaseQualityLine(check: check, details: false)
                    } else {
                        StatusLine(text: "Checking", systemImage: "waveform", color: .inkSecondary, role: .detail)
                            .symbolEffect(.pulse)
                    }
                }
                .padding(.top, Spacing.xxs)
            }
        }
        .padding(.vertical, Spacing.s)
    }

    // `report.cover` is where the folder's cover file will go, not an image address.
    private var cover: some View {
        JobArtwork(job: job, report: check?.report, size: 92, cornerRadius: Radius.xl)
    }

    /// "Mitski, 2018", or "Mitski, for Maya" when it's someone else's.
    private var artistLine: String {
        let artist = check?.report.albumArtist ?? job.parent ?? "Unknown artist"
        if let by = job.requestedBy, by != app.me?.username { return "\(artist), for \(by.firstName)" }
        return [artist, check?.report.year.map(String.init)].compactMap { $0 }.joined(separator: ", ")
    }
}

/// Imported lately: small cover, a tick.
private struct ImportedRow: View {
    let job: DownloadJob

    var body: some View {
        // Like every album in the app, it opens the album.
        Button(action: open) {
            FlatRow(Format.albumName(job.title), detail: importedLine) {
                JobArtwork(job: job, size: 44)
            } trailing: {
                Image(systemName: "checkmark")
                    .font(.glyph(.detail, weight: .semibold))
                    .foregroundStyle(.statusGood)
                    .accessibilityLabel("In your library")
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// Pushed here in Downloads, not in the Search tab: inside the app, a page opens in the stack
    /// you're in.
    private func open() {
        DownloadsNavigation.shared.openAlbum(title: Format.albumName(job.title), artist: job.parent)
    }

    private var importedLine: String {
        let artist = job.parent ?? job.username
        guard let at = job.importedAt else { return artist }
        return "\(artist), \(When.short(at))"
    }
}

/// One download up close: every track's check, where it will be filed, then import or delete.
///
/// It keeps the download it first saw, so it never renders empty (a black page) when the download
/// leaves the list; if that happens while it's open (deleted on another device), it goes back.
struct ReviewDetailView: View {
    let jobID: String
    @State private var snapshot: DownloadJob?

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss

    init(jobID: String, initial: DownloadJob?) {
        self.jobID = jobID
        _snapshot = State(initialValue: initial)
    }

    private var live: DownloadJob? { app.downloads.job(id: jobID) }

    var body: some View {
        Group {
            if let job = live ?? snapshot {
                ReviewDetail(job: job)
            } else {
                Group {
                    if app.downloads.loaded {
                        EmptyState("Already gone", illumination: 0.1, actionTitle: "Back") { dismiss() }
                    } else {
                        LoadingState(.header)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .nightSky()
                .detailPage("")
            }
        }
        .onChange(of: live) { _, job in
            if let job { snapshot = job }
        }
        .onChange(of: live == nil) { _, gone in
            if gone, app.downloads.loaded { ReviewNavigation.close(jobID) }
        }
        // On top whenever it shows, so this is how deep it sits.
        .onAppear { DownloadsNavigation.shared.reviewDepth[jobID] = DownloadsNavigation.shared.path.count }
    }
}

private struct ReviewDetail: View {
    let job: DownloadJob

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @Environment(\.dismiss) private var dismiss
    @State private var importing = false
    @State private var problem: String?
    @State private var player = ReviewPlayer.shared

    private var reports: ReviewReports { ReviewReports.shared }
    private var check: ReviewCheck? { reports.check(for: job) }
    private var allowed: Bool { canImport(job, app: app) }
    private var own: Bool { job.requestedBy == nil || job.requestedBy == app.me?.username }
    private var album: String { check?.report.album ?? Format.albumName(job.title) }
    /// Tapped here, or waiting behind a library fix to go in.
    private var waiting: Bool { importing || job.importQueued == true }

    var body: some View {
        List {
            header.titleRow()

            if let problem = problem ?? (waiting ? nil : job.importError) {
                Label(problem, systemImage: "exclamationmark.circle")
                    .font(.plex(.detail))
                    .foregroundStyle(.danger)
                    .titleRow()
            }

            if let check {
                if hasIssues(check) { issues(check).titleRow() }
                let multiDisc = Set(check.report.tracks.map(\.disc)).count > 1
                let main = check.report.mainQuality?.label
                ForEach(check.report.tracks, id: \.file) { track in
                    ReviewTrackRow(jobID: job.id, track: track, multiDisc: multiDisc, mainQuality: main)
                        .flatListRow()
                }
            } else if let error = reports.errors[job.id] {
                ErrorState(error) { Task { await reports.load(job, force: true) } }
                    .titleRow()
            } else {
                StatusLine(text: "Checking every file", systemImage: "waveform", color: .inkSecondary)
                    .symbolEffect(.variableColor.iterative)
                    .padding(.top, Spacing.m)
                    .titleRow()
                // The tracklist's shape while each file is checked, so nothing jumps when it lands.
                SkeletonRows(count: 6, art: .number, inset: false).titleRow()
            }
            Color.clear.frame(height: 96).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage(album)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) { moreMenu }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { actionBar }
        .task(id: job.review) { await reports.load(job, force: check == nil) }
        .glassSheet(item: $player.spectrogram, detents: [.medium]) { target in
            SpectrogramSheet(target: target).reportSheet("spectrogram")
        }
        .onDisappear { if player.current?.jobID == job.id { player.stop() } }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            JobArtwork(job: job, report: check?.report, cornerRadius: Radius.xxl)
                .frame(maxWidth: 240)
                .shadow(color: .black.opacity(0.45), radius: 28, y: 16)
                // One leading edge for the cover, the title and the tracks.
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, Spacing.s)
                .padding(.bottom, Spacing.group)

            Text(album)
                .plexStyle(.title)
                .foregroundStyle(.ink)
                .lineLimit(3)
            Text(artistLine)
                .font(.plex(.headline, weight: .regular))
                .foregroundStyle(.inkSecondary)
                .lineLimit(2)
            if let check {
                ReleaseQualityLine(check: check)
                    .padding(.top, Spacing.xxs)
            }
        }
        .padding(.bottom, Spacing.s)
    }

    /// "Phoebe Bridgers, 2020", and who asked for it when it isn't yours.
    private var artistLine: String {
        var parts = [check?.report.albumArtist ?? job.parent ?? "Unknown artist"]
        if let year = check?.report.year { parts.append(String(year)) }
        if let requester = job.requestedBy, !own { parts.append("for \(requester.firstName)") }
        return parts.joined(separator: ", ")
    }

    private func hasIssues(_ check: ReviewCheck) -> Bool {
        !check.faults.isEmpty || !check.report.warnings.isEmpty || !check.report.conflicts.isEmpty
    }

    private func issues(_ check: ReviewCheck) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            ForEach(check.faults, id: \.self) { fault in
                issue(fault, icon: "exclamationmark.circle", color: .danger, text: .ink)
            }
            ForEach(check.report.warnings, id: \.self) { warning in
                issue(warning, icon: "exclamationmark.triangle", color: .warning, text: .inkSecondary)
            }
            ForEach(check.report.conflicts.prefix(3), id: \.self) { conflict in
                issue("Already in your library: \(conflict)", icon: "exclamationmark.circle", color: .danger, text: .danger)
            }
        }
        .padding(.bottom, Spacing.s)
    }

    private func issue(_ message: String, icon: String, color: Color, text: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            Image(systemName: icon).font(.glyph(.footnote, weight: .semibold)).foregroundStyle(color)
            Text(message).font(.plex(.body)).foregroundStyle(text)
        }
    }

    private var moreMenu: some View {
        MoreMenu {
            if app.canSearch {
                Button {
                    DownloadsNavigation.shared.path.append(SearchRoute.find("\(check?.report.albumArtist ?? job.parent ?? "") \(album)"))
                } label: {
                    Label("Find another copy", systemImage: "magnifyingglass")
                }
                Divider()
            }
            Button(role: .destructive) { ReviewNavigation.discardFromDetail(job) } label: {
                Label("Delete", systemImage: "trash")
            }
            .disabled(waiting)
        }
    }

    /// Maybe the rest of an album the library has part of: joining it is someone's call.
    private var restOf: String? {
        guard allowed, let check, check.faulty else { return nil }
        return check.report.maybeRestOf
    }

    private var importTitle: String {
        if !allowed { return "Waiting for approval" }
        if restOf != nil { return "Import as its own album" }
        if check?.faulty == true { return "Import anyway" }
        return own ? "Import" : "Approve"
    }

    /// Joined as they are, two songs would share a track: they can go after the album instead.
    private var putAfter: PutAfter? {
        guard allowed else { return nil }
        return check?.report.putAfter
    }

    private var importEnabled: Bool {
        guard allowed, let check, !waiting else { return false }
        return check.report.blockedReason == nil || check.faulty
    }

    private var actionBar: some View {
        VStack(spacing: Spacing.xs) {
            if let putAfter {
                Button { importRelease(after: true) } label: {
                    HStack(spacing: Spacing.xs) {
                        Image(systemName: "rectangle.stack.badge.plus")
                        Text("Put after \(putAfter.folder.split(separator: "/").last.map(String.init) ?? putAfter.folder) as \(putAfter.first)–\(putAfter.last)")
                            .lineLimit(1)
                    }
                    .font(.plex(.headline))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, Spacing.xs)
                }
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .controlSize(.large)
                .disabled(waiting)
            } else if let restOf {
                Button { importRelease(join: true) } label: {
                    HStack(spacing: Spacing.xs) {
                        Image(systemName: "rectangle.stack.badge.plus")
                        Text("Join it to \(restOf.split(separator: "/").last.map(String.init) ?? restOf)")
                            .lineLimit(1)
                    }
                    .font(.plex(.headline))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, Spacing.xs)
                }
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .controlSize(.large)
                .disabled(waiting)
            }
            importButton
        }
        .padding(.horizontal, Spacing.page)
        .padding(.bottom, Spacing.xs)
    }

    private var importButton: some View {
        Button { importRelease() } label: {
            HStack(spacing: Spacing.xs) {
                if waiting {
                    InlineSpinner(tint: .onBrand)
                } else if allowed {
                    Image(systemName: own ? "tray.and.arrow.down" : "checkmark")
                }
                Text(importTitle)
            }
            .font(.plex(.headline))
            .frame(maxWidth: .infinity)
            .padding(.vertical, Spacing.xs)
        }
        .buttonStyle(.glassProminent)
        .tint(check?.faulty == true ? Color.warning : .brand)
        .controlSize(.large)
        .disabled(!importEnabled)
    }

    /// Back to the list at once; the import carries on there. Its row says Importing, and if it
    /// doesn't go, a toast says why.
    private func importRelease(join: Bool = false, after: Bool = false) {
        importing = true
        problem = nil
        ReviewActions.shared.importNow(job, join: join, after: after)
        dismiss()
    }
}

/// One track: tap to play. Its quality shows only when it differs from the release's, the cutoff
/// only when it gives a lossy source away; the spectrogram is a swipe or a long press away.
private struct ReviewTrackRow: View {
    let jobID: String
    let track: ReviewTrack
    let multiDisc: Bool
    let mainQuality: String?
    @State private var player = ReviewPlayer.shared

    private var mine: Bool { player.isCurrent(jobID, track.file) }

    var body: some View {
        Button(action: play) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
                leading
                    .frame(width: 26, alignment: .trailing)
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(track.title)
                        .font(.plex(.body))
                        .foregroundStyle(mine ? Color.brand : .ink)
                        .lineLimit(2)
                    if let note {
                        Label(note.text, systemImage: note.icon)
                            .labelStyle(.titleAndIcon)
                            .font(.plex(.footnote))
                            .foregroundStyle(note.color)
                    }
                }
                Spacer(minLength: Spacing.xs)
                VStack(alignment: .trailing, spacing: Spacing.hair) {
                    Text(Format.trackTime(track.durationSecs))
                        .font(.plex(.footnote))
                        .monospacedDigit()
                        .foregroundStyle(.inkTertiary)
                    if let label = track.qualityLabel, label != mainQuality {
                        QualityMark(label: label, tier: QualityTier(track.quality))
                    }
                }
            }
            .padding(.vertical, Spacing.s)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(track.skipped)
        .opacity(track.skipped ? 0.55 : 1)
        .accessibilityLabel(mine && player.playing ? "Pause \(track.title)" : "Play \(track.title)")
        .swipeActions(edge: .trailing) {
            Button(action: showSpectrogram) { Label("Spectrogram", systemImage: "waveform") }
                .tint(.swipeNeutral)
        }
        .contextMenu {
            if !track.skipped {
                Button(action: play) { Label(mine && player.playing ? "Pause" : "Play", systemImage: mine && player.playing ? "pause.fill" : "play.fill") }
            }
            Button(action: showSpectrogram) { Label("Spectrogram", systemImage: "waveform") }
        }
    }

    /// The track number, or what's playing.
    @ViewBuilder private var leading: some View {
        if mine && player.loading {
            InlineSpinner(.mini, tint: .brand)
        } else if mine {
            Image(systemName: player.playing ? "waveform" : "pause.fill")
                .font(.glyph(.footnote, weight: .semibold))
                .foregroundStyle(Color.brand)
                .symbolEffect(.variableColor.iterative, isActive: player.playing)
        } else {
            Text(multiDisc ? "\(track.disc)-\(track.track)" : "\(track.track)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
        }
    }

    /// What to know about this track, if anything.
    private var note: (text: String, icon: String, color: Color)? {
        if track.skipped { return ("Already in library", "checkmark", .inkSecondary) }
        if let replaces = track.replaces { return ("Replaces your \(replaces)", "arrow.up.circle", .statusGood) }
        guard let problem = track.problem else { return nil }
        if track.suspectTranscode {
            let cutoff = track.cutoffHz.map { ", stops at \(Int((Double($0) / 1000).rounded())) kHz" } ?? ""
            return (problem + cutoff, "waveform.badge.exclamationmark", .warning)
        }
        return (problem, "exclamationmark.triangle", .danger)
    }

    private func play() { player.toggle(jobID: jobID, file: track.file) }

    private func showSpectrogram() {
        player.spectrogram = SpectrogramTarget(jobID: jobID, file: track.file, title: track.title, cutoffHz: track.cutoffHz)
    }
}

/// The zoom source for a review cover, when the stack has a namespace for it.
private struct ZoomSource: ViewModifier {
    let id: String
    let zoom: Namespace.ID?

    func body(content: Content) -> some View {
        if let zoom { content.matchedTransitionSource(id: id, in: zoom) } else { content }
    }
}
