import SwiftUI

// Profile › Library › Split albums (web: split-albums-panel.tsx): albums Navidrome shows as
// several because their tracks disagree on album tags. Anyone who may tidy the library sees them
// and each fix as a dry run; only an admin can apply one. A fix rewrites only the listed tags,
// keeps the old ones in the trash first, and never moves or deletes a file.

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
        (model.report?.findings ?? []).filter { $0.blocked == nil && !$0.asks && !jobs.isFixing($0.id) }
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
    /// Spelt two ways: which name to keep is asked first, and only then is its fix shown.
    @State private var choosing = false
    @State private var picked: String?
    /// Crowded: which piece goes after the other is asked first, and only then is its fix shown.
    @State private var ordering = false
    /// The order picked, by its id: which piece goes after, under which name.
    @State private var after: String?
    @State private var demoOpened = false
    private var model: SplitAlbumsModel { .shared }
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        let finding = model.finding(id)
        let plan = finding?.plan(picked)
        let order = finding?.order(after)
        SettingsPage(finding?.title(picked: picked) ?? "Split album") {
            if let finding {
                header(finding).titleRow()
                if let blocked = finding.blocked {
                    HStack {
                        Text(order?.title ?? blocked.reason).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                        Spacer(minLength: Spacing.xs)
                        if order != nil {
                            Button("Change") { ordering = true }
                                .font(.plex(.footnote, weight: .semibold))
                                .foregroundStyle(.brand)
                        }
                    }
                    .titleRow()
                } else if finding.asks {
                    HStack {
                        Text(finding.spellings.isEmpty ? "Maybe two albums of one name" : "Spelt two ways")
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                        Spacer(minLength: Spacing.xs)
                        // A name picked: it can be picked again before the fix.
                        if plan != nil {
                            Button("Change") { choosing = true }
                                .font(.plex(.footnote, weight: .semibold))
                                .foregroundStyle(.brand)
                        }
                    }
                    .titleRow()
                }
                if let reason = jobs.reason(finding.id) {
                    Text(reason).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
                if let plan, let into = plan.into {
                    Section {
                        SettingsLabel(title: into, systemImage: "folder").flatListRow()
                    } header: {
                        SettingsHeader(plan.spelling)
                    }
                }
                if finding.kind == .tags {
                    // Spelt two ways: nothing until a name is picked, then exactly that name's fix.
                    ForEach(changes(finding, plan, order)) { file in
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
        // Nothing tells which spelling is right: just the two names.
        .confirmationDialog("", isPresented: $choosing, titleVisibility: .hidden) {
            ForEach(finding?.spellings ?? [], id: \.self) { name in
                Button(name) { picked = name }
            }
        }
        .confirmationDialog("", isPresented: $ordering, titleVisibility: .hidden) {
            ForEach(finding?.orders ?? [], id: \.id) { order in
                Button(order.title) { after = order.id }
            }
        }
        .confirmationDialog(confirmTitle(finding, plan, order), isPresented: $confirming, titleVisibility: .visible) {
            Button("Make it one album") {
                if let finding { fix(finding, keep: order?.keep ?? plan?.spelling, after: order?.after) }
            }
        }
        .onChange(of: finding?.id, initial: true) {
            guard !demoOpened, finding?.spellings.isEmpty == false else { return }
            demoOpened = true
            if DemoMode.screen == .librarySplitSpelt { choosing = true }
            if DemoMode.screen == .librarySplitSpeltPicked { picked = finding?.spellings.last }
        }
    }

    /// The fix shown: spelt two ways or crowded, nothing until a name or an order is picked.
    private func changes(_ finding: SplitFinding, _ plan: SplitPlan?, _ order: SplitOrder?) -> [SplitFileChange] {
        if !finding.orders.isEmpty { return order?.changes ?? [] }
        return finding.spellings.isEmpty ? finding.changes : plan?.changes ?? []
    }

    private func confirmTitle(_ finding: SplitFinding?, _ plan: SplitPlan?, _ order: SplitOrder?) -> String {
        guard let finding else { return "" }
        let count = changes(finding, plan, order).count
        return finding.kind == .tags
            ? "Retag \(Format.plural(count, "track"))?"
            : "Move \(Format.plural(finding.tracks, "track")) into one folder?"
    }

    /// Starts the fix, then shows the next split in this page's place, or goes back when it was
    /// the last one.
    private func fix(_ finding: SplitFinding, keep: String? = nil, after: String? = nil) {
        let next = SplitAlbumsModel.next(after: finding.id, in: model.report?.findings ?? [], skipping: jobs.isFixing)
        model.fix(finding, keep: keep, after: after, app)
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
            if app.me?.admin == true && (finding.blocked == nil || !finding.orders.isEmpty) {
                Button(fixing ? "Fixing" : "Fix") {
                    if !finding.orders.isEmpty {
                        if finding.order(after) != nil { confirming = true } else { ordering = true }
                    } else if finding.spellings.isEmpty || finding.plan(picked) != nil {
                        confirming = true
                    } else {
                        choosing = true
                    }
                }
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
