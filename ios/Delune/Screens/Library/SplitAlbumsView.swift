import SwiftUI

// Profile › Library › Split albums (web: split-albums-panel.tsx): albums Navidrome shows as
// several because their tracks disagree on album tags. Anyone who may tidy the library sees them
// and each fix as a dry run; only an admin can apply one. A fix rewrites only the listed tags,
// keeps the old ones in the trash first, and never moves or deletes a file.

/// What Split albums shows, shared by the list and an album's page so a fix shows on both.
@MainActor
@Observable
final class SplitAlbumsModel {
    static let shared = SplitAlbumsModel()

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

    /// Fix one album: the row shows it fixing at once; on failure it stays with one line saying why.
    func fix(_ finding: SplitFinding, _ app: AppModel) {
        Starts.shared.run(finding.id, show: {}) {
            try await app.api { try await $0.fixSplit(finding.id) }
        } done: { _ in
            Haptics.success()
            self.report?.findings.removeAll { $0.id == finding.id }
        }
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
    private var model: SplitAlbumsModel { .shared }

    var body: some View {
        SettingsPage("Split albums") {
            CheckLoad(value: model.report, error: model.error, retry: { Task { await model.load(app, again: true) } }) { report in
                if report.findings.isEmpty {
                    EmptyState("No split albums", illumination: 0.1).titleRow()
                } else {
                    ForEach(report.findings) { finding in
                        NavigationLink(value: SettingsRoute.splitAlbum(finding.id)) {
                            SplitAlbumRow(finding: finding)
                        }
                        .flatListRow()
                    }
                }
            }
        }
        .refreshable { await model.load(app, again: true) }
        .task { await model.load(app) }
        .onTopic(["library"]) { await model.load(app) }
        .pollWhileChecking(model.report?.checking == true) { await model.load(app) }
    }
}

/// Cover, album and artist, how many albums it shows as, and which tags disagree.
struct SplitAlbumRow: View {
    let finding: SplitFinding
    private var starts: Starts { .shared }

    var body: some View {
        HStack(spacing: Spacing.s) {
            CoverArt.folder(artist: finding.artist, album: finding.album, size: 52)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(finding.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text("\(finding.artist), shows as \(finding.pieces)")
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                if let reason = starts.reason(finding.id) {
                    Text(reason).font(.plex(.footnote)).foregroundStyle(.danger).lineLimit(1)
                } else {
                    Text(finding.differsText).font(.plex(.footnote)).foregroundStyle(.qualityHiRes).lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            if starts.isStarting(finding.id) {
                ProgressView().controlSize(.small)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}

/// One split album: every track the fix changes, each tag from what it says to what it will say.
struct SplitAlbumView: View {
    let id: String
    @Environment(AppModel.self) private var app
    @State private var confirming = false
    private var model: SplitAlbumsModel { .shared }
    private var starts: Starts { .shared }

    var body: some View {
        let finding = model.finding(id)
        SettingsPage(finding?.album ?? "Split album") {
            if let finding {
                header(finding).titleRow()
                if let blocked = finding.blocked {
                    Text(blocked.reason).font(.plex(.footnote)).foregroundStyle(.inkSecondary).titleRow()
                }
                if let reason = starts.reason(finding.id) {
                    Text(reason).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
                ForEach(finding.changes) { file in
                    Section {
                        ForEach(file.changes) { change in changeRow(change).flatListRow() }
                    } header: {
                        SettingsHeader(file.name)
                    }
                }
            } else {
                EmptyState("One album again", illumination: 0.1).titleRow()
            }
        }
        .task { if model.report == nil { await model.load(app) } }
        .confirmationDialog(
            "Retag \(Format.plural(finding?.changes.count ?? 0, "track"))?",
            isPresented: $confirming, titleVisibility: .visible
        ) {
            Button("Make it one album") {
                if let finding { model.fix(finding, app) }
            }
        }
    }

    private func header(_ finding: SplitFinding) -> some View {
        HStack(spacing: Spacing.s) {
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
                Button(starts.isStarting(finding.id) ? "Fixing" : "Fix") { confirming = true }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glassProminent)
                    .disabled(starts.isStarting(finding.id))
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
