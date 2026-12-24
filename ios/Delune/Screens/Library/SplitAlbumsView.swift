import SwiftUI

// Profile › Library › Split albums (web: split-albums-panel.tsx): albums Navidrome shows as
// several because their tracks disagree on album tags. Anyone who may tidy the library sees them
// and each fix as a dry run; only an admin can apply one. A fix rewrites only the listed tags,
// keeps the old ones in the trash first, and never moves or deletes a file.

/// What Split albums shows, shared by the list and an album's page so a fix shows on both.
@MainActor
@Observable
final class SplitAlbumsModel {
    @OnePerLaunch static var shared = SplitAlbumsModel()

    private(set) var report: LibrarySplits?
    private(set) var error: String?
    /// The server is checking again (pull to refresh, or its own result was old).
    private(set) var checking = false

    func load(_ app: AppModel, again: Bool = false) async {
        if again { checking = true }
        do {
            let fresh = try await app.api { try await $0.librarySplits(again: again) }
            withAnimation(.smooth) {
                report = fresh
                checking = fresh.checking == true
            }
            error = nil
        } catch {
            checking = false
            // The screen went away; anything else ends the loading with why.
            if Task.isCancelled { return }
            self.error = APIError.message(error)
        }
    }

    func finding(_ id: String) -> SplitFinding? { report?.findings.first { $0.id == id } }

    /// Fix one album: the row shows Fixing at once and the toast offers Undo. If it changed since
    /// the check, that album alone is checked again and leaves the list when it's already fixed.
    func fix(_ finding: SplitFinding, _ app: AppModel) {
        LibraryJobs.shared.run([finding.id]) { try await $0.fixSplit(finding.id) } done: { _ in
            self.report?.findings.removeAll { $0.id == finding.id }
        } failed: { error in
            if error.code == "changed" { Task { await self.recheck(finding.id, app) } }
        }
    }

    /// Admins: every album listed, as one job with one Undo.
    func fixAll(_ findings: [SplitFinding], _ app: AppModel) {
        let ids = findings.map(\.id)
        LibraryJobs.shared.run(ids) { try await $0.fixSplitsAll(ids) } done: { _ in
            self.report?.findings.removeAll { ids.contains($0.id) }
        }
    }

    /// Checks one album again, so a stale row goes or shows what it is now.
    func recheck(_ id: String, _ app: AppModel) async {
        guard let fresh = try? await app.api({ try await $0.recheckSplit(id) }) else { return }
        withAnimation(.smooth) { report = fresh }
        if fresh.findings.contains(where: { $0.id == id }) == false { LibraryJobs.shared.clear(id) }
    }

    /// The split to show after `id` is fixed: the next one down the list not already fixing, else
    /// the one above, else none (back to the list). Mail's "show next message" after a delete.
    static func next(after id: String, in findings: [SplitFinding], skipping: (String) -> Bool = { _ in false }) -> SplitFinding? {
        guard let index = findings.firstIndex(where: { $0.id == id }) else { return nil }
        let ready = findings.map { $0.blocked == nil && !skipping($0.id) }
        let after = findings.indices[(index + 1)...].first { ready[$0] }
        return (after ?? findings.indices[..<index].last { ready[$0] }).map { findings[$0] }
    }

    /// Demo screens start from their fixture without a request.
    func reset() {
        report = nil
        error = nil
        checking = false
    }
}

struct SplitAlbumsView: View {
    @Environment(AppModel.self) private var app
    @State private var confirmingAll = false
    private var model: SplitAlbumsModel { .shared }
    private var jobs: LibraryJobs { .shared }
    private var admin: Bool { app.me?.admin == true }

    var body: some View {
        SettingsPage("Split albums") {
            CheckLoad(value: model.report, error: model.error, retry: { Task { await model.load(app, again: true) } }) { report in
                if report.findings.isEmpty {
                    EmptyState("No split albums", illumination: 0.1).titleRow()
                } else {
                    ForEach(report.findings) { finding in
                        // Only an admin can fix one, so only an admin gets the page to.
                        if admin {
                            NavigationLink(value: SettingsRoute.splitAlbum(finding.id)) {
                                SplitAlbumRow(finding: finding)
                            }
                            .flatListRow()
                        } else {
                            SplitAlbumRow(finding: finding).flatListRow()
                        }
                    }
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                CheckAgainButton(checking: model.report?.checking == true) { Task { await model.load(app, again: true) } }
            }
            if admin, ready.count > 1 {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Fix all") { confirmingAll = true }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glassProminent)
                        .tint(.brand)
                }
            }
        }
        .task { await model.load(app) }
        .onTopic(["library"]) { await model.load(app) }
        .pollWhileChecking(model.report?.checking == true) { await model.load(app) }
        .confirmationDialog("Make \(Format.plural(ready.count, "album")) one album each?", isPresented: $confirmingAll,
                            titleVisibility: .visible) {
            Button("Fix all") { model.fixAll(ready, app) }
        }
    }

    private var ready: [SplitFinding] {
        (model.report?.findings ?? []).filter { $0.blocked == nil && !jobs.isFixing($0.id) }
    }
}

/// Cover, album and artist, how many albums it shows as, and which tags disagree.
struct SplitAlbumRow: View {
    let finding: SplitFinding
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        let fixing = jobs.isFixing(finding.id)
        HStack(spacing: Spacing.s) {
            CoverArt.folder(artist: finding.artist, album: finding.album, size: 52)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(finding.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text("\(finding.artist), shows as \(finding.pieces)")
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                if let reason = jobs.reason(finding.id) {
                    Text(reason).font(.plex(.footnote)).foregroundStyle(.danger).lineLimit(1)
                } else {
                    Text(finding.differsText).font(.plex(.footnote)).foregroundStyle(.qualityHiRes).lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            if fixing {
                HStack(spacing: Spacing.xxs) {
                    InlineSpinner(.small)
                    Text("Fixing").font(.plex(.detail)).foregroundStyle(.inkSecondary)
                }
            }
        }
        .opacity(fixing ? 0.6 : 1)
        .padding(.vertical, Spacing.xs)
    }
}

/// One split album: every track the fix changes, each tag from what it says to what it will say;
/// for split folders, the folders that become one. After Fix it moves on to the next split.
struct SplitAlbumView: View {
    let id: String
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var confirming = false
    private var model: SplitAlbumsModel { .shared }
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        let finding = model.finding(id)
        SettingsPage(finding?.album ?? "Split album") {
            if let finding {
                header(finding).titleRow()
                if let blocked = finding.blocked {
                    Text(blocked.reason).font(.plex(.footnote)).foregroundStyle(.inkSecondary).titleRow()
                }
                if let reason = jobs.reason(finding.id) {
                    Text(reason).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
                if finding.kind == .tags {
                    ForEach(finding.changes) { file in
                        Section {
                            ForEach(file.changes) { change in changeRow(change).flatListRow() }
                        } header: {
                            SettingsHeader(file.name)
                        }
                    }
                } else {
                    Section {
                        ForEach(finding.folders, id: \.self) { folder in
                            SettingsLabel(title: folder, systemImage: "folder").flatListRow()
                        }
                    } header: {
                        SettingsHeader(finding.differsText)
                    }
                }
            }
        }
        .task { if model.report == nil { await model.load(app) } }
        // Fixed somewhere else, or gone after a check: back to the list rather than a dead end.
        .onChange(of: finding == nil) { _, gone in if gone, model.report != nil { dismiss() } }
        .confirmationDialog(confirmTitle(finding), isPresented: $confirming, titleVisibility: .visible) {
            Button("Make it one album") {
                if let finding { fix(finding) }
            }
        }
    }

    private func confirmTitle(_ finding: SplitFinding?) -> String {
        guard let finding else { return "" }
        return finding.kind == .tags
            ? "Retag \(Format.plural(finding.changes.count, "track"))?"
            : "Move \(Format.plural(finding.tracks, "track")) into one folder?"
    }

    /// Starts the fix, then shows the next split in this page's place, or goes back when it was
    /// the last one.
    private func fix(_ finding: SplitFinding) {
        let next = SplitAlbumsModel.next(after: finding.id, in: model.report?.findings ?? [], skipping: jobs.isFixing)
        model.fix(finding, app)
        let path = SettingsNavigation.shared
        if let next, !path.path.isEmpty {
            path.path.removeLast()
            path.path.append(SettingsRoute.splitAlbum(next.id))
        } else {
            dismiss()
        }
    }

    private func header(_ finding: SplitFinding) -> some View {
        let fixing = jobs.isFixing(finding.id)
        return HStack(spacing: Spacing.s) {
            AlbumLink(row: finding) {
                HStack(spacing: Spacing.s) {
                    CoverArt.folder(artist: finding.artist, album: finding.album, size: 72)
                    VStack(alignment: .leading, spacing: Spacing.hair) {
                        Text(finding.artist).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                        Text("Shows as \(finding.pieces) in Navidrome").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                    }
                }
            }
            Spacer(minLength: Spacing.xs)
            if app.me?.admin == true && finding.blocked == nil {
                Button(fixing ? "Fixing" : "Fix") { confirming = true }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glassProminent)
                    .disabled(fixing)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
    private func changeRow(_ change: SplitTagChange) -> some View {
        HStack(spacing: Spacing.xxs) {
            Text(change.tag.label).foregroundStyle(.inkSecondary)
            Text(change.from.isEmpty ? "none" : change.from.joined(separator: "; "))
                .strikethrough()
                .foregroundStyle(.inkSecondary)
                .lineLimit(1)
            Image(systemName: "arrow.right").font(.glyph(.caption, weight: .semibold)).foregroundStyle(.inkSecondary)
            Text(change.to.isEmpty ? "none" : change.to.joined(separator: "; "))
                .foregroundStyle(.qualityLossless)
                .lineLimit(1)
        }
        .font(.plex(.footnote))
        .padding(.vertical, Spacing.xs)
    }
}
