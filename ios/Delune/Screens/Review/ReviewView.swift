import Observation
import SwiftUI

/// Each download's check report, fetched once per review state and shared by the list and the
/// detail screen. While the server is still checking (202) it asks again every two seconds.
@MainActor
@Observable
final class ReviewReports {
    static let shared = ReviewReports()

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
    /// `refreshing: false` leaves the list as it is, for a detail screen to go back first.
    func importRelease(_ job: DownloadJob, refreshing: Bool = true) async -> String? {
        let id = job.id
        do {
            if let check = checks[id], check.faulty {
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

    func discard(_ job: DownloadJob) async {
        await app.downloads.remove(job)
        forget(job.id)
    }
}

/// The Review tab's navigation, so a delete on the detail screen (and demo screenshots) can go
/// back to the list before the row leaves.
@MainActor
@Observable
final class ReviewNavigation {
    static let shared = ReviewNavigation()
    var path: [String] = []

    /// Back to the list, then the download goes (and its row with it, animated).
    func discardFromDetail(_ job: DownloadJob) {
        path.removeAll { $0 == job.id }
        Task {
            try? await Task.sleep(for: Removals.afterTransition)
            await ReviewReports.shared.discard(job)
        }
    }
}

extension ReviewCheck {
    /// The one-line verdict: a blocker, tracks to look at, or a clean bill.
    func verdict(username: String) -> (text: String, icon: String, color: Color) {
        if let blocked = report.blockedReason {
            return (blocked, "exclamationmark.circle", .danger)
        }
        let problems = problemTracks
        if problems > 0 {
            return ("\(Format.plural(problems, "track")) to look at", "exclamationmark.triangle", .qualityHiRes)
        }
        return ("\(Format.plural(report.tracks.count, "track")) from \(username) play cleanly", "checkmark", .statusGood)
    }
}

/// Who may import a job: managers always; others their own, when imports don't need approval.
@MainActor
func canImport(_ job: DownloadJob, app: AppModel) -> Bool {
    guard let me = app.me else { return false }
    let own = job.requestedBy == nil || job.requestedBy == me.username
    return me.permissions.manage || (own && me.canImport)
}

/// Downloads waiting for a yes before they reach the library: cover first, a verdict under each,
/// swipe right to import and left to throw away (web: review page, spec B §2).
struct ReviewListView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @Namespace private var zoom
    @State private var confirmingDiscard: DownloadJob?
    @State private var importing: Set<String> = []
    @State private var problem: String?
    @State private var navigation = ReviewNavigation.shared

    private var reports: ReviewReports { ReviewReports.shared }
    private var ready: [DownloadJob] { app.downloads.readyForReview }
    private var imported: [DownloadJob] {
        Array(app.downloads.jobs.filter { $0.status == .imported }
            .sorted { ($0.importedAt ?? $0.createdAt) > ($1.importedAt ?? $1.createdAt) }.prefix(5))
    }

    var body: some View {
        NavigationStack(path: $navigation.path) {
            List {
                PageTitle("Review").titleRow()
                if let problem {
                    Text(problem).font(.plex(.detail)).foregroundStyle(.danger).titleRow()
                }
                if ready.isEmpty && !app.downloads.loaded {
                    Group {
                        if let error = app.loadFailure(app.downloads.error) {
                            ErrorState(error) {
                                app.connection.reconnect()
                                Task { await app.downloads.refresh() }
                            }
                        } else {
                            LoadingState()
                        }
                    }
                    .titleRow()
                } else if ready.isEmpty {
                    EmptyState("Nothing waiting for review", illumination: 0.5, actionTitle: "Find an album") {
                        router.go(.tab(.search))
                    }
                    .titleRow()
                } else {
                    ForEach(ready) { job in
                        NavigationLink(value: job.id) {
                            ReviewRow(job: job, zoom: zoom, importing: importing.contains(job.id))
                        }
                        .flatListRow()
                        .swipeActions(edge: .leading, allowsFullSwipe: true) {
                            if canImport(job, app: app), reports.check(for: job).map({ $0.report.blockedReason == nil || $0.faulty }) == true {
                                Button { importNow(job) } label: {
                                    Label("Import", systemImage: "tray.and.arrow.down")
                                }
                                .tint(.statusGood)
                            }
                        }
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button(role: .destructive) { confirmingDiscard = job } label: {
                                Label("Delete", systemImage: "trash")
                            }
                        }
                        .contextMenu {
                            // The same rule as the swipe: nothing blocked unless it's only faulty.
                            if canImport(job, app: app), reports.check(for: job).map({ $0.report.blockedReason == nil || $0.faulty }) == true {
                                Button { importNow(job) } label: { Label("Import", systemImage: "tray.and.arrow.down") }
                            }
                            Button { navigation.path.append(job.id) } label: { Label("Check every track", systemImage: "waveform") }
                            Button(role: .destructive) { confirmingDiscard = job } label: {
                                Label("Delete", systemImage: "trash")
                            }
                        }
                        .task(id: job.review) {
                            if job.review == .ready { await reports.load(job, force: true) }
                        }
                    }
                }

                if !imported.isEmpty {
                    Section {
                        ForEach(imported) { job in
                            ImportedRow(job: job)
                                .flatListRow()
                                .contextMenu {
                                    Button { router.search("\(job.parent ?? "") \(Format.albumName(job.title))") } label: {
                                        Label("Find another copy", systemImage: "magnifyingglass")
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
                        SectionHeader("Recently imported")
                    }
                }
                Color.clear.frame(height: Spacing.xxl).titleRow()
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .refreshable {
                Haptics.light()
                await app.downloads.refresh()
            }
            .deluneTopBar("Review")
            .navigationDestination(for: String.self) { id in
                // Always a screen, even once the download is gone: an empty destination is a
                // black page. The detail view keeps what it first saw and goes back by itself.
                ReviewDetailView(jobID: id, initial: app.downloads.job(id: id))
                    .navigationTransition(.zoom(sourceID: id, in: zoom))
            }
            .confirmDeleteDownload($confirmingDiscard) { job in
                Task { await reports.discard(job) }
            }
        }
        .background(TabBadgeTint(count: ready.count).frame(width: 0, height: 0).accessibilityHidden(true))
    }

    private func importNow(_ job: DownloadJob) {
        importing.insert(job.id)
        problem = nil
        Task {
            if reports.check(for: job) == nil { await reports.load(job) }
            let error = await reports.importRelease(job)
            importing.remove(job.id)
            withAnimation(.smooth) { problem = error }
        }
    }
}

/// A download in Review: big cover, album, artist, and the check's verdict.
private struct ReviewRow: View {
    let job: DownloadJob
    let zoom: Namespace.ID
    var importing: Bool
    @Environment(AppModel.self) private var app

    private var check: ReviewCheck? { ReviewReports.shared.check(for: job) }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            cover
                .frame(width: 92, height: 92)
                .shadow(color: .black.opacity(0.35), radius: 12, y: 6)
                .matchedTransitionSource(id: job.id, in: zoom)
            VStack(alignment: .leading, spacing: 3) {
                Text(check?.report.album ?? Format.albumName(job.title))
                    .plexStyle(.headline)
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text(artistLine)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                if let by = job.requestedBy, by != app.me?.username {
                    Text("For \(by.firstName)")
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                }
                Group {
                    if importing {
                        StatusLine(text: "Importing", color: .inkSecondary, spinning: true)
                    } else if let check {
                        let verdict = check.verdict(username: job.username)
                        StatusLine(text: verdict.text, systemImage: verdict.icon, color: verdict.color)
                    } else {
                        StatusLine(text: "Checking every file", systemImage: "waveform", color: .inkSecondary)
                            .symbolEffect(.pulse)
                    }
                }
                .padding(.top, 4)
            }
        }
        .padding(.vertical, 12)
    }

    @ViewBuilder
    private var cover: some View {
        if let address = check?.report.cover {
            CoverArt(address, size: 92, cornerRadius: Radius.xl)
        } else {
            CoverArt.folder(artist: job.parent, album: job.title, size: 92, cornerRadius: Radius.xl)
        }
    }

    private var artistLine: String {
        let artist = check?.report.albumArtist ?? job.parent ?? "Unknown artist"
        return [artist, check?.report.year.map(String.init)].compactMap { $0 }.joined(separator: ", ")
    }
}

/// Imported lately: small cover, a tick.
private struct ImportedRow: View {
    let job: DownloadJob

    var body: some View {
        FlatRow(Format.albumName(job.title), detail: importedLine) {
            CoverArt.folder(artist: job.parent, album: job.title, size: 44)
        } trailing: {
            Image(systemName: "checkmark")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(.statusGood)
                .accessibilityLabel("In your library")
        }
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
                        LoadingState()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .nightSky()
                .detailPage("")
            }
        }
        .onChange(of: live) { _, job in
            if let job { snapshot = job }
        }
        .onChange(of: live == nil) { _, gone in
            if gone, app.downloads.loaded { ReviewNavigation.shared.path.removeAll { $0 == jobID } }
        }
    }
}

private struct ReviewDetail: View {
    let job: DownloadJob

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var importing = false
    @State private var problem: String?
    @State private var confirmingDiscard: DownloadJob?

    private var reports: ReviewReports { ReviewReports.shared }
    private var check: ReviewCheck? { reports.check(for: job) }
    private var allowed: Bool { canImport(job, app: app) }
    private var own: Bool { job.requestedBy == nil || job.requestedBy == app.me?.username }

    var body: some View {
        List {
            header.titleRow()

            if let problem {
                Label(problem, systemImage: "exclamationmark.circle")
                    .font(.plex(.detail))
                    .foregroundStyle(.danger)
                    .titleRow()
            }

            if let check {
                issues(check).titleRow()
                Section {
                    let multiDisc = Set(check.report.tracks.map(\.disc)).count > 1
                    ForEach(check.report.tracks, id: \.file) { track in
                        ReviewTrackRow(track: track, multiDisc: multiDisc).flatListRow()
                    }
                } header: {
                    SectionHeader(Format.plural(check.report.tracks.count, "track"))
                }
            } else if let error = reports.errors[job.id] {
                VStack(alignment: .leading, spacing: Spacing.s) {
                    Text("Couldn't load the check: \(error)").font(.plex(.detail)).foregroundStyle(.danger)
                    Button("Try again") { Task { await reports.load(job, force: true) } }
                        .buttonStyle(.glass)
                }
                .titleRow()
            } else {
                HStack(spacing: Spacing.s) {
                    Image(systemName: "waveform").symbolEffect(.variableColor.iterative)
                    Text("Playing every file through")
                }
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
                .padding(.vertical, Spacing.m)
                .titleRow()
            }
            Color.clear.frame(height: 96).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage(check?.report.album ?? Format.albumName(job.title))
        .safeAreaInset(edge: .bottom, spacing: 0) { actionBar }
        .task(id: job.review) { await reports.load(job, force: check == nil) }
        .confirmDeleteDownload($confirmingDiscard) { job in
            ReviewNavigation.shared.discardFromDetail(job)
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            Group {
                if let address = check?.report.cover {
                    CoverArt(address, cornerRadius: Radius.xxl)
                } else {
                    CoverArt.folder(artist: job.parent, album: job.title, cornerRadius: Radius.xxl)
                }
            }
            .frame(maxWidth: 260)
            .shadow(color: .black.opacity(0.45), radius: 28, y: 16)
            .frame(maxWidth: .infinity)
            .padding(.top, Spacing.m)
            .padding(.bottom, Spacing.l)

            Text(check?.report.album ?? Format.albumName(job.title))
                .plexStyle(.title)
                .foregroundStyle(.ink)
                .lineLimit(3)
            Text([check?.report.albumArtist ?? job.parent ?? "Unknown artist", check?.report.year.map(String.init)]
                .compactMap { $0 }.joined(separator: ", "))
                .font(.plex(size: 17, weight: .regular, relativeTo: .title3))
                .foregroundStyle(.inkSecondary)
            if let requester = job.requestedBy, !own {
                Text("Requested by \(requester.firstName)")
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
            }
            if let check {
                let verdict = check.verdict(username: job.username)
                StatusLine(text: verdict.text, systemImage: verdict.icon, color: verdict.color, lineLimit: 3)
                    .font(.plex(.detail))
                    .padding(.top, Spacing.xxs)
            }
        }
    }

    private func issues(_ check: ReviewCheck) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(check.faults, id: \.self) { fault in
                issue(fault, icon: "exclamationmark.circle", color: .danger, text: .ink)
            }
            ForEach(check.report.warnings, id: \.self) { warning in
                issue(warning, icon: "exclamationmark.triangle", color: .qualityHiRes, text: .inkSecondary)
            }
            ForEach(check.report.conflicts.prefix(3), id: \.self) { conflict in
                issue("Already in your library: \(conflict)", icon: "exclamationmark.circle", color: .danger, text: .danger)
            }
            if let destination = destination(check) {
                (Text("Saves to ").foregroundStyle(.inkSecondary)
                    + Text(destination).foregroundStyle(.ink)
                    + Text(check.report.libraryDir.map { " in \($0)" } ?? "").foregroundStyle(.inkTertiary)
                    + Text(check.report.cover != nil ? ", with cover art" : "").foregroundStyle(.inkSecondary))
                    .font(.plex(.footnote))
                    .padding(.top, Spacing.xs)
            }
        }
        .padding(.top, Spacing.s)
    }

    private func issue(_ message: String, icon: String, color: Color, text: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            Image(systemName: icon).font(.system(size: 13, weight: .semibold)).foregroundStyle(color)
            Text(message).font(.plex(.detail)).foregroundStyle(text)
        }
    }

    /// The album folder: the first track's destination without its file name.
    private func destination(_ check: ReviewCheck) -> String? {
        guard let first = check.report.tracks.first?.destination else { return nil }
        let folder = (first as NSString).deletingLastPathComponent
        return folder.isEmpty ? nil : folder
    }

    private var importTitle: String {
        if !allowed { return "Waiting for an admin" }
        if check?.faulty == true { return "Import anyway" }
        if !own { return "Approve and import" }
        return "Import into library"
    }

    private var importEnabled: Bool {
        guard allowed, let check, !importing else { return false }
        return check.report.blockedReason == nil || check.faulty
    }

    private var actionBar: some View {
        GlassEffectContainer(spacing: Spacing.s) {
            HStack(spacing: Spacing.s) {
                Button { confirmingDiscard = job } label: {
                    Image(systemName: "trash")
                        .font(.system(size: 18, weight: .medium))
                        .frame(width: 30, height: 30)
                }
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .controlSize(.large)
                .disabled(importing)
                .accessibilityLabel("Delete")

                Button(action: importRelease) {
                    HStack(spacing: Spacing.xs) {
                        if importing {
                            ProgressView().tint(.onBrand)
                        } else {
                            Image(systemName: "tray.and.arrow.down")
                        }
                        Text(importTitle)
                    }
                    .font(.plex(size: 17, weight: .semibold, relativeTo: .headline))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                }
                .buttonStyle(.glassProminent)
                .tint(check?.faulty == true ? Color.qualityHiRes : .brand)
                .controlSize(.large)
                .disabled(!importEnabled)
            }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.bottom, Spacing.xs)
    }

    private func importRelease() {
        importing = true
        problem = nil
        Task {
            let error = await reports.importRelease(job, refreshing: false)
            importing = false
            if let error {
                withAnimation(.smooth) { problem = error }
            } else {
                // Back to the list while the row is still there, then it moves to Imported.
                dismiss()
                try? await Task.sleep(for: Removals.afterTransition)
                await app.downloads.refresh()
            }
        }
    }
}

private struct ReviewTrackRow: View {
    let track: ReviewTrack
    let multiDisc: Bool

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
            Text(multiDisc ? "\(track.disc)-\(track.track)" : "\(track.track)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(minWidth: 24, alignment: .trailing)
            VStack(alignment: .leading, spacing: 2) {
                Text(track.title)
                    .font(.plex(size: 15, weight: .regular, relativeTo: .body))
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text((track.destination as NSString).lastPathComponent)
                    .font(.plex(.caption))
                    .foregroundStyle(.inkTertiary)
                    .lineLimit(1)
                if track.skipped {
                    Text("Already in library")
                        .font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                } else if let replaces = track.replaces {
                    Text("Replaces your \(replaces) copy")
                        .font(.plex(.footnote)).foregroundStyle(.statusGood)
                } else if let problem = track.problem {
                    Label(problem, systemImage: track.suspectTranscode ? "waveform.badge.exclamationmark" : "exclamationmark.triangle")
                        .font(.plex(.footnote))
                        .foregroundStyle(track.suspectTranscode ? Color.qualityHiRes : .danger)
                }
            }
            Spacer(minLength: Spacing.xs)
            VStack(alignment: .trailing, spacing: 2) {
                if let label = track.qualityLabel {
                    QualityMark(label: label, tier: QualityTier(track.quality))
                }
                Text(timing)
                    .font(.plex(.caption))
                    .monospacedDigit()
                    .foregroundStyle(.inkTertiary)
            }
        }
        .padding(.vertical, 8)
        .opacity(track.skipped ? 0.55 : 1)
    }

    /// "up to 16 kHz, 4:21": where the sound stops (a tell for lossy sources), and the length.
    private var timing: String {
        let time = Format.trackTime(track.durationSecs)
        guard let cutoff = track.cutoffHz else { return time }
        let khz = "up to \(Int((Double(cutoff) / 1000).rounded())) kHz"
        return time.isEmpty ? khz : "\(khz), \(time)"
    }
}
