import SwiftUI

// Profile › Library: the library's health on one page, with Tidy all at the top (iPhone Storage's
// recommendations), a row per problem with its count, and Recent changes to undo. Every fix runs as
// a job on the server: rows go to Fixing at once, and a toast with Undo says when it's done.

// MARK: - Library

/// The library at a glance: Tidy all, one row per problem with its count, then Recent changes.
struct LibraryHubSettings: View {
    @Environment(AppModel.self) private var app
    @State private var health: LibraryHealthReport?
    @State private var storage: LibraryStorage?
    @State private var confirmingTidy = false
    private var splits: SplitAlbumsModel { .shared }
    private var jobs: LibraryJobs { .shared }
    /// The one Tidy all job, while it runs.
    private static let tidyID = "tidy-all"

    var body: some View {
        SettingsPage("Library") {
            if app.canDelete, !tidyIDs.isEmpty || jobs.isFixing(Self.tidyID) {
                tidyButton.titleRow()
            }
            if app.canApprove {
                link(.upgrades, "Upgrades", "arrow.up.circle", value: nil)
            }
            if app.canDelete {
                link(.duplicates, "Duplicates", "square.on.square", value: Self.count(health) { $0.duplicates.count })
                link(.splitAlbums, "Split albums", "square.split.2x1", value: Self.count(splits.report) { $0.findings.count })
                link(.mixedQuality, "Mixed quality", "waveform", value: Self.count(health) { $0.mixedQuality.count })
                link(.tags, "Tags and covers", "tag", value: nil)
            }
            link(.unplayed, "Never played", "moon.zzz", value: nil)
            if app.canPeople || app.canSettings {
                link(.storage, "Storage", "internaldrive", value: storage?.libraryBytes.map(Format.bytes))
            }
            if app.canDelete, let health {
                RecentChanges(batches: health.trash, ignored: health.ignored ?? 0) { await load() }
            }
        }
        .refreshable { await load() }
        // Each on its own: a slow measure doesn't hold up the counts.
        .task {
            if app.canPeople || app.canSettings {
                storage = try? await app.api { try await $0.libraryStorage() }
            }
        }
        .task { await load() }
        .onTopic(["library"]) { await load() }
        .onChange(of: jobs.ended) { Task { await load() } }
        .confirmationDialog("Tidy \(Format.plural(tidyIDs.count, "album"))?", isPresented: $confirmingTidy,
                            titleVisibility: .visible) {
            Button("Tidy all") { tidy() }
        }
    }

    private func load() async {
        guard app.canDelete else { return }
        if let fresh = try? await app.api({ try await $0.libraryHealth() }) {
            withAnimation(.smooth) { health = fresh }
        }
        await splits.load(app)
    }

    /// What Tidy all fixes: albums and tracks held twice, and split albums. Retagging is for
    /// admins, so others leave tag splits out.
    private var tidyIDs: [String] {
        let duplicates = health?.duplicates.map(\.id) ?? []
        let split = splits.report?.findings.filter { $0.blocked == nil && (app.me?.admin == true || $0.kind != .tags) } ?? []
        return (duplicates + split.map(\.id)).filter { !jobs.isFixing($0) }
    }

    private var tidyButton: some View {
        let running = jobs.isFixing(Self.tidyID)
        return Button { confirmingTidy = true } label: {
            HStack(spacing: Spacing.xs) {
                if running { InlineSpinner(.small, tint: .onBrand) }
                Text(running ? "Tidying" : "Tidy all (\(tidyIDs.count))")
            }
            .font(.plex(.rowTitle, weight: .semibold))
            .foregroundStyle(Color.onBrand)
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(.glassProminent)
        .tint(.brand)
        .controlSize(.large)
        .disabled(running)
        .padding(.vertical, Spacing.xs)
    }

    private func tidy() {
        let ids = tidyIDs
        jobs.run([Self.tidyID] + ids) { try await $0.tidyAll(ids) }
    }

    /// A count once there's a finished check to count; none while the first is running.
    static func count<Value: BackgroundCheck>(_ value: Value?, _ of: (Value) -> Int) -> String? {
        guard let value, value.checkedAt != nil else { return nil }
        return "\(of(value))"
    }

    private func link(_ route: SettingsRoute, _ title: String, _ systemImage: String, value: String?) -> some View {
        NavigationLink(value: route) {
            SettingsLabel(title: title, systemImage: systemImage, value: value)
        }
        .flatListRow()
    }
}

/// The last fixes, each with Undo, and ignored findings to show again.
struct RecentChanges: View {
    var batches: [TrashBatch]
    var ignored: Int
    var reload: () async -> Void
    @Environment(AppModel.self) private var app
    @State private var showingIgnored = false
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        if !batches.isEmpty {
            Section {
                ForEach(batches.prefix(5)) { batch in row(batch).flatListRow() }
            } header: {
                SettingsHeader("Recent changes")
            }
        }
        if ignored > 0 {
            Button {
                showingIgnored = true
                Task {
                    try? await app.api { try await $0.unignoreFindings() }
                    showingIgnored = false
                    await reload()
                }
            } label: {
                SettingsLabel(title: "Show \(Format.plural(ignored, "ignored finding"))", systemImage: "eye")
            }
            .disabled(showingIgnored)
            .flatListRow()
        }
    }

    private func row(_ batch: TrashBatch) -> some View {
        HStack(spacing: Spacing.s) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(batch.label ?? "Changes to your library")
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text(When.short(batch.createdAt))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: Spacing.xs)
            if jobs.isFixing(batch.id) {
                InlineSpinner(.small)
            } else {
                Button("Undo", systemImage: "arrow.uturn.backward") { jobs.undo(batch.id) }
                    .labelStyle(.iconOnly)
                    .rowButton()
                    .accessibilityLabel("Undo \(batch.label ?? "")")
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}

// MARK: - Duplicates

struct DuplicatesSettings: View {
    @Environment(AppModel.self) private var app
    @State private var report: LibraryHealthReport?
    @State private var error: String?
    @State private var confirm: Confirm?
    private var jobs: LibraryJobs { .shared }

    private enum Confirm: Identifiable {
        case one(HealthFinding), all([HealthFinding])
        var id: String {
            switch self {
            case .one(let finding): finding.id
            case .all: "all"
            }
        }
    }

    var body: some View {
        SettingsPage("Duplicates") {
            CheckLoad(value: report, error: error, retry: { Task { await load(again: true) } }, partial: { report in
                ForEach(report.partialDuplicates) { finding in group(finding, found: true) }
            }) { report in
                let found = report.duplicates
                if found.isEmpty {
                    EmptyState("No duplicates", illumination: 0.1).titleRow()
                } else {
                    ForEach(found) { finding in group(finding) }
                }
            }
        }
        .toolbar {
            // One action for the screen: keep the best copy of everything, as one job.
            let ready = (report?.duplicates ?? []).filter { !jobs.isFixing($0.id) }
            if ready.count > 1 {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Keep the best") { confirm = .all(ready) }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glassProminent)
                        .tint(.brand)
                }
            }
        }
        .refreshable { await load(again: true) }
        .task { await load() }
        .onTopic(["library"]) { await load() }
        .pollWhileChecking(report?.checking == true) { await load() }
        .confirmationDialog(confirmTitle, isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }),
                            titleVisibility: .visible, presenting: confirm) { choice in
            Button("Move to trash", role: .destructive) {
                switch choice {
                case .one(let finding): fix([finding])
                case .all(let findings): fix(findings)
                }
            }
        }
    }

    private var confirmTitle: String {
        switch confirm {
        case .one(let finding): "Keep the best \(finding.title) and move the rest to the trash?"
        case .all(let findings): "Keep the best copy of \(Format.plural(findings.count, "album")) and move the rest to the trash?"
        case nil: ""
        }
    }

    /// One album held twice (its copies, the kept one first), or one album with tracks in twice.
    /// `found`: from a check still running, shown but not acted on yet.
    @ViewBuilder
    private func group(_ finding: HealthFinding, found: Bool = false) -> some View {
        let fixing = jobs.isFixing(finding.id)
        Section {
            ForEach(Array(finding.copies.enumerated()), id: \.element.id) { index, copy in
                copyRow(copy, kept: index == 0).flatListRow()
            }
            if let why = jobs.reason(finding.id) {
                Text(why).font(.plex(.footnote)).foregroundStyle(.danger).flatListRow()
            }
        } header: {
            HStack(spacing: Spacing.s) {
                AlbumLink(row: finding) {
                    HStack(spacing: Spacing.s) {
                        CoverArt.folder(artist: finding.artist, album: finding.title, size: 56)
                        VStack(alignment: .leading, spacing: Spacing.hair) {
                            Text(finding.title).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                            Text(finding.twiceText.map { "\(finding.artist), \($0)" } ?? finding.artist)
                                .font(.plex(.detail))
                                .foregroundStyle(.inkSecondary)
                                .lineLimit(1)
                        }
                    }
                }
                Spacer(minLength: Spacing.xs)
                if fixing {
                    HStack(spacing: Spacing.xxs) {
                        InlineSpinner(.small)
                        Text("Fixing").font(.plex(.detail)).foregroundStyle(.inkSecondary)
                    }
                } else if !found {
                    RowMoreMenu(subject: finding.title) {
                        Button("Keep the best", systemImage: "checkmark.circle", role: .destructive) {
                            confirm = .one(finding)
                        }
                        Button("Ignore", systemImage: "eye.slash") { ignore(finding) }
                    }
                }
            }
            .opacity(fixing ? 0.6 : 1)
            .padding(.top, Spacing.m)
            .padding(.bottom, Spacing.xs)
            .textCase(nil)
        }
    }

    private func copyRow(_ copy: HealthCopy, kept: Bool) -> some View {
        HStack(spacing: Spacing.s) {
            Image(systemName: kept ? "checkmark.circle.fill" : "circle")
                .font(.glyph(.section))
                .foregroundStyle(kept ? Color.brand : .inkTertiary)
                .frame(width: 26)
                .accessibilityLabel(kept ? "Kept" : "Removed")
            QualityMark(label: copy.qualityLabel ?? "Unknown", tier: copy.tier)
            Text(Format.plural(copy.tracks, "track"))
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
                .lineLimit(1)
            Spacer(minLength: Spacing.xs)
            Text(Format.bytes(copy.bytes)).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
        }
        .opacity(kept ? 1 : 0.6)
        .padding(.vertical, Spacing.xs)
        // The folder is there for anyone who needs it, not on every row.
        .contextMenu {
            Button("Copy folder", systemImage: "doc.on.doc") { UIPasteboard.general.string = copy.folder }
        }
    }

    private func load(again: Bool = false) async {
        do {
            report = try await app.api { try await $0.libraryHealth(again: again) }
            error = nil
        } catch {
            // The screen went away; anything else ends the loading with why.
            if Task.isCancelled { return }
            self.error = APIError.message(error)
        }
    }

    /// One job for all of them, so one Undo puts them all back.
    private func fix(_ findings: [HealthFinding]) {
        let ids = findings.map(\.id)
        let gone: @MainActor (LibraryJob) -> Void = { _ in report?.findings.removeAll { ids.contains($0.id) } }
        if let one = findings.first, findings.count == 1 {
            jobs.run(ids) { try await $0.fixHealth(one.id) } done: { gone($0) }
        } else {
            jobs.run(ids) { try await $0.fixHealthAll(ids) } done: { gone($0) }
        }
    }

    private func ignore(_ finding: HealthFinding) {
        withAnimation(.smooth) { report?.findings.removeAll { $0.id == finding.id } }
        Task {
            do {
                try await app.api { try await $0.ignoreFinding(finding.key) }
            } catch {
                Toasts.shared.error(APIError.message(error))
                await load()
            }
        }
    }
}

// MARK: - Tags and covers

struct TagsSettings: View {
    @Environment(AppModel.self) private var app
    @State private var tags: LibraryTags?
    @State private var error: String?
    @State private var confirmingAll = false
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        SettingsPage("Tags and covers") {
            CheckLoad(value: tags, error: error, retry: { Task { await load(again: true) } }) { tags in
                if tags.findings.isEmpty {
                    EmptyState("Nothing to fix", illumination: 0.1).titleRow()
                } else {
                    ForEach(tags.findings) { finding in row(finding).flatListRow() }
                }
            }
        }
        .toolbar {
            // One action for the screen: fix everything listed.
            let ready = (tags?.findings ?? []).filter { !jobs.isFixing($0.id) }
            if ready.count > 1 {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Fix all") { confirmingAll = true }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glassProminent)
                        .tint(.brand)
                }
            }
        }
        .refreshable { await load(again: true) }
        .task { await load() }
        .onTopic(["library"]) { await load() }
        .pollWhileChecking(tags?.checking == true) { await load() }
        .confirmationDialog("Fix \(Format.plural(tags?.findings.count ?? 0, "album"))?", isPresented: $confirmingAll,
                            titleVisibility: .visible) {
            Button("Fix all") { fix((tags?.findings ?? []).filter { !jobs.isFixing($0.id) }) }
        }
    }

    private func row(_ finding: TagFinding) -> some View {
        let fixing = jobs.isFixing(finding.id)
        return HStack(alignment: .top, spacing: Spacing.s) {
            AlbumLink(row: finding) { tagAlbum(finding) }
            Spacer(minLength: Spacing.xs)
            if fixing {
                InlineSpinner(.small).frame(width: 44, height: 44)
            } else {
                RowMoreMenu(subject: finding.album) {
                    Button("Fix", systemImage: "checkmark.circle") { fix([finding]) }
                }
            }
        }
        .opacity(fixing ? 0.6 : 1)
        .padding(.vertical, Spacing.s)
        .swipeActions(edge: .leading) {
            Button("Fix", systemImage: "checkmark.circle") { fix([finding]) }
                .tint(.brand)
                .disabled(fixing)
        }
    }

    /// Cover, titles and what the fix changes: the part of a row that opens the album.
    private func tagAlbum(_ finding: TagFinding) -> some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            ZStack(alignment: .bottomTrailing) {
                CoverArt.album(finding.cover, artist: finding.artist, album: finding.album, size: 64)
                if finding.coverProblem == .missing {
                    // The cover it's getting, marked as new.
                    Image(systemName: "plus.circle.fill")
                        .font(.glyph(.headline))
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(.white, Color.brand)
                        .offset(x: 5, y: 5)
                        .accessibilityLabel("New cover")
                }
            }
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(finding.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text(finding.artist).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                if let why = jobs.reason(finding.id) {
                    Text(why).font(.plex(.footnote)).foregroundStyle(.danger).lineLimit(2)
                } else if finding.coverProblem == .small {
                    Text("Bigger cover").font(.plex(.footnote)).foregroundStyle(.qualityLossless)
                }
                ForEach(finding.changes) { change in changeLine(change) }
            }
            .padding(.top, Spacing.hair)
        }
    }

    private func changeLine(_ change: TagChange) -> some View {
        HStack(spacing: Spacing.xxs) {
            if !change.field.label.isEmpty {
                Text(change.field.label).foregroundStyle(.inkSecondary)
            }
            if let from = change.from {
                Text(from).strikethrough().foregroundStyle(.inkSecondary).lineLimit(1)
                Image(systemName: "arrow.right").font(.glyph(.caption, weight: .semibold)).foregroundStyle(.inkSecondary)
            }
            Text(change.to).foregroundStyle(.qualityLossless).lineLimit(1)
        }
        .font(.plex(.footnote))
    }

    private func load(again: Bool = false) async {
        do {
            tags = try await app.api { try await $0.libraryTags(again: again) }
            error = nil
        } catch {
            // The screen went away; anything else ends the loading with why.
            if Task.isCancelled { return }
            self.error = APIError.message(error)
        }
    }

    /// Each album is a job of its own (its cover comes from Deezer); the server runs them in turn.
    private func fix(_ findings: [TagFinding]) {
        for finding in findings {
            jobs.run([finding.id], toast: findings.count == 1) { try await $0.fixTags(finding.id) } done: { _ in
                tags?.findings.removeAll { $0.id == finding.id }
            }
        }
    }
}

// MARK: - Storage

struct StorageSettings: View {
    @Environment(AppModel.self) private var app
    @State private var storage: LibraryStorage?
    @State private var people: People?
    @State private var error: String?

    var body: some View {
        SettingsPage("Storage") {
            SettingsLoad(value: storage, error: error, retry: { Task { await load() } }) { storage in
                if let total = storage.libraryBytes {
                    HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                        Text(Format.bytes(total))
                            .font(.plex(.display, weight: .bold))
                            .tracking(-1)
                            .monospacedDigit()
                            .foregroundStyle(.ink)
                        if let disk = storage.diskBytes {
                            Text("of \(Format.bytes(disk))").font(.plex(.body)).foregroundStyle(.inkSecondary)
                        }
                    }
                    .padding(.vertical, Spacing.xs)
                    .titleRow()
                    if let disk = storage.diskBytes, let free = storage.diskFreeBytes {
                        VStack(alignment: .trailing, spacing: Spacing.xxs) {
                            StorageBar(whole: disk, parts: [
                                (total, .brand),
                                (max(0, disk - free - total), .inkSecondary.opacity(0.45)),
                            ])
                            Text("\(Format.bytes(free)) free")
                                .font(.plex(.detail))
                                .monospacedDigit()
                                .foregroundStyle(.inkSecondary)
                        }
                        .padding(.bottom, Spacing.s)
                        .titleRow()
                    }
                }
                let library = storage.libraryBytes ?? storage.people.map(\.bytes).max() ?? 0
                ForEach(storage.people) { row in
                    let person = people?.people.first { $0.username == row.username }
                    HStack(spacing: Spacing.s) {
                        AvatarView(username: row.username, version: person?.avatar, size: 30)
                        VStack(spacing: Spacing.xxs) {
                            HStack {
                                Text(person?.firstName ?? row.username.firstName).font(.plex(.rowTitle)).foregroundStyle(.ink)
                                Spacer()
                                Text(Format.bytes(row.bytes)).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                            }
                            StorageBar(whole: library, parts: [(row.bytes, .brand)])
                        }
                    }
                    .padding(.vertical, Spacing.xs)
                    .flatListRow()
                }
                if !storage.biggest.isEmpty {
                    Section {
                        ForEach(storage.biggest) { album in
                            AlbumLink(row: album) {
                                HStack(spacing: Spacing.s) {
                                    CoverArt.folder(artist: album.artist, album: album.album, size: 44)
                                    VStack(alignment: .leading, spacing: Spacing.hair) {
                                        Text(album.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                                        Text(album.artist).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                                    }
                                    Spacer()
                                    Text(Format.bytes(album.bytes)).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                                }
                            }
                            .padding(.vertical, Spacing.xs)
                            .flatListRow()
                        }
                    } header: {
                        SettingsHeader("Biggest")
                    }
                }
            }
        }
        .refreshable { await load() }
        .task { await load() }
    }

    private func load() async {
        do {
            storage = try await app.api { try await $0.libraryStorage() }
            error = nil
        } catch {
            // The screen went away; anything else ends the loading with why.
            if Task.isCancelled { return }
            self.error = APIError.message(error)
        }
        if app.canPeople { people = try? await app.api { try await $0.people() } }
    }
}

/// A plain bar: `parts` side by side, out of `whole`.
struct StorageBar: View {
    let whole: Int64
    let parts: [(bytes: Int64, color: Color)]

    var body: some View {
        GeometryReader { geometry in
            HStack(spacing: 0) {
                ForEach(parts.indices, id: \.self) { index in
                    Rectangle()
                        .fill(parts[index].color)
                        .frame(width: geometry.size.width * Self.fraction(parts[index].bytes, of: whole))
                }
                Spacer(minLength: 0)
            }
        }
        .frame(height: 6)
        .background(Color.inkTertiary.opacity(0.25))
        .clipShape(Capsule())
        .accessibilityHidden(true)
    }

    static func fraction(_ part: Int64, of whole: Int64) -> CGFloat {
        guard whole > 0 else { return 0 }
        return CGFloat(min(1, max(0, Double(part) / Double(whole))))
    }
}

/// One person's share of the library, for their page in People.
struct PersonStorageRow: View {
    let username: String
    @Environment(AppModel.self) private var app
    @State private var row: PersonStorage?

    var body: some View {
        Group {
            if let row {
                SettingsValue(title: "Storage", value: row.bytes > 0 ? Format.bytes(row.bytes) : "Nothing yet")
            }
        }
        .task {
            let storage = try? await app.api { try await $0.libraryStorage() }
            row = storage?.people.first { $0.username == username } ?? storage.map { _ in
                PersonStorage(username: username, bytes: 0, albums: 0)
            }
        }
    }
}

// MARK: - ListenBrainz

/// ListenBrainz on one row: linked shows the account and Unlink, else Connect asks for the token.
struct ListenBrainzRow: View {
    @Environment(AppModel.self) private var app
    @State private var account: ListenBrainzAccount?
    @State private var asking = false
    @State private var token = ""
    @State private var problem: String?
    @State private var busy = false

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("LB")
                .font(.plex(.caption, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 30, height: 30)
                .background(Color.listenBrainz, in: Circle())
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text("ListenBrainz").font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let name = account?.username {
                    Text(name).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                } else if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
                }
            }
            Spacer()
            if account?.username != nil {
                Button("Unlink") { Task { await unlink() } }
                    .rowButton()
                    .disabled(busy)
            } else if account != nil {
                Button("Connect") { asking = true }
                    .rowButton(prominent: true)
                    .disabled(busy)
            }
        }
        .padding(.vertical, Spacing.xs)
        .alert("ListenBrainz user token", isPresented: $asking) {
            SecureField("Token", text: $token)
            Button("Connect") { Task { await link() } }
            Button("Cancel", role: .cancel) { token = "" }
        } message: {
            Text("listenbrainz.org/settings")
        }
        .task { account = try? await app.api { try await $0.listenBrainz() } }
    }

    private func link() async {
        let value = token.trimmingCharacters(in: .whitespacesAndNewlines)
        token = ""
        guard !value.isEmpty else { return }
        busy = true
        defer { busy = false }
        do {
            account = try await app.api { try await $0.linkListenBrainz(value) }
            problem = nil
            Haptics.success()
        } catch {
            problem = APIError.message(error)
            Haptics.error()
        }
    }

    private func unlink() async {
        busy = true
        defer { busy = false }
        account = (try? await app.api { try await $0.unlinkListenBrainz() }) ?? account
    }
}
