import SwiftUI

// Profile › Library (spec round 4, items 6 to 8): albums held twice, tags and covers to fix, and
// what the library takes on disk. Flat rows on the night sky; every change asks first and goes
// through the library's trash, so the web's Recent changes can undo it.

// MARK: - Library

/// The library's health at a glance: one row each, with the count or size beside it.
struct LibraryHubSettings: View {
    @Environment(AppModel.self) private var app
    @State private var health: LibraryHealthReport?
    @State private var storage: LibraryStorage?
    private var splits: SplitAlbumsModel { .shared }

    var body: some View {
        SettingsPage("Library") {
            if app.canApprove {
                link(.upgrades, "Upgrades", "arrow.up.circle", value: nil)
            }
            if app.canDelete {
                link(.duplicates, "Duplicates", "square.on.square", value: Self.count(health) { $0.duplicates.count })
                link(.mixedQuality, "Mixed quality", "waveform", value: Self.count(health) { $0.mixedQuality.count })
                link(.tags, "Tags and covers", "tag", value: nil)
                link(.splitAlbums, "Split albums", "square.split.2x1", value: Self.count(splits.report) { $0.findings.count })
                link(.libraryCheck, "Library check", "checkmark.seal", value: nil)
            }
            if app.canPeople || app.canSettings {
                link(.storage, "Storage", "internaldrive", value: storage?.libraryBytes.map(Format.bytes))
            }
            link(.unplayed, "Never played", "moon.zzz", value: nil)
        }
        // Each on its own: a slow measure doesn't hold up the counts.
        .task {
            if app.canPeople || app.canSettings {
                storage = try? await app.api { try await $0.libraryStorage() }
            }
        }
        .task {
            if app.canDelete { health = try? await app.api { try await $0.libraryHealth() } }
        }
        .task {
            if app.canDelete { await splits.load(app) }
        }
        .onTopic(["library"]) {
            guard app.canDelete else { return }
            health = try? await app.api { try await $0.libraryHealth() }
            await splits.load(app)
        }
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

// MARK: - Duplicates

struct DuplicatesSettings: View {
    @Environment(AppModel.self) private var app
    @State private var report: LibraryHealthReport?
    @State private var error: String?
    @State private var busy: Set<String> = []
    @State private var confirm: Confirm?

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
            CheckLoad(value: report, error: error, retry: { Task { await load(again: true) } }) { report in
                let found = report.duplicates
                if found.isEmpty {
                    EmptyState("No duplicates", illumination: 0.1).titleRow()
                } else {
                    ForEach(found) { finding in group(finding) }
                }
            }
        }
        .toolbar {
            // One action for the screen: keep the best copy of everything.
            if let found = report?.duplicates, found.count > 1 {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Keep best") { confirm = .all(found) }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glassProminent)
                        .tint(.brand)
                        .disabled(!busy.isEmpty)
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
                case .one(let finding): Task { await remove([finding]) }
                case .all(let findings): Task { await remove(findings) }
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

    @ViewBuilder
    private func group(_ finding: HealthFinding) -> some View {
        Section {
            ForEach(Array(finding.copies.enumerated()), id: \.element.id) { index, copy in
                copyRow(copy, kept: index == 0).flatListRow()
            }
        } header: {
            HStack(spacing: Spacing.s) {
                AlbumLink(row: finding) {
                    HStack(spacing: Spacing.s) {
                        CoverArt.folder(artist: finding.artist, album: finding.title, size: 56)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(finding.title).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                            Text(finding.artist).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                        }
                    }
                }
                Spacer(minLength: Spacing.xs)
                if busy.contains(finding.id) {
                    ProgressView().controlSize(.small)
                } else {
                    Menu {
                        Button("Keep the best", systemImage: "checkmark.circle", role: .destructive) {
                            confirm = .one(finding)
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(.ink)
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel("More for \(finding.title)")
                }
            }
            .padding(.top, Spacing.m)
            .padding(.bottom, Spacing.xs)
            .textCase(nil)
        }
    }

    private func copyRow(_ copy: HealthCopy, kept: Bool) -> some View {
        HStack(spacing: Spacing.s) {
            Image(systemName: kept ? "checkmark.circle.fill" : "circle")
                .font(.system(size: 20))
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
        .padding(.vertical, 8)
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

    private func remove(_ findings: [HealthFinding]) async {
        busy.formUnion(findings.map(\.id))
        defer { busy.subtract(findings.map(\.id)) }
        var failed: String?
        for finding in findings {
            do {
                _ = try await app.api { try await $0.fixHealth(finding.id) }
            } catch {
                failed = APIError.message(error)
                break
            }
        }
        if let failed {
            Haptics.error()
            error = failed
        } else {
            Haptics.success()
        }
        await load()
    }
}

// MARK: - Tags and covers

struct TagsSettings: View {
    @Environment(AppModel.self) private var app
    @State private var tags: LibraryTags?
    @State private var error: String?
    @State private var busy: Set<String> = []
    @State private var confirmingAll = false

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
            if let found = tags?.findings, found.count > 1 {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Fix all") { confirmingAll = true }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glassProminent)
                        .tint(.brand)
                        .disabled(!busy.isEmpty)
                }
            }
        }
        .refreshable { await load(again: true) }
        .task { await load() }
        .onTopic(["library"]) { await load() }
        .pollWhileChecking(tags?.checking == true) { await load() }
        .confirmationDialog("Fix \(Format.plural(tags?.findings.count ?? 0, "album"))?", isPresented: $confirmingAll,
                            titleVisibility: .visible) {
            Button("Fix all") { Task { await fix(tags?.findings ?? []) } }
        }
    }

    private func row(_ finding: TagFinding) -> some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            AlbumLink(row: finding) { tagAlbum(finding) }
            Spacer(minLength: Spacing.xs)
            if busy.contains(finding.id) {
                ProgressView().controlSize(.small).frame(width: 44, height: 44)
            } else {
                Menu {
                    Button("Fix", systemImage: "checkmark.circle") { Task { await fix([finding]) } }
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(.ink)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("More for \(finding.album)")
                .disabled(!busy.isEmpty)
            }
        }
        .opacity(busy.contains(finding.id) ? 0.6 : 1)
        .padding(.vertical, 10)
        .swipeActions(edge: .trailing) {
            Button("Fix", systemImage: "checkmark.circle") { Task { await fix([finding]) } }
                .tint(.brand)
                .disabled(!busy.isEmpty)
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
                        .font(.system(size: 18))
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(.white, Color.brand)
                        .offset(x: 5, y: 5)
                        .accessibilityLabel("New cover")
                }
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(finding.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text(finding.artist).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                if finding.coverProblem == .small {
                    Text("Bigger cover").font(.plex(.footnote)).foregroundStyle(.qualityLossless)
                }
                ForEach(finding.changes) { change in changeLine(change) }
            }
            .padding(.top, 2)
        }
    }

    private func changeLine(_ change: TagChange) -> some View {
        HStack(spacing: 5) {
            if !change.field.label.isEmpty {
                Text(change.field.label).foregroundStyle(.inkSecondary)
            }
            if let from = change.from {
                Text(from).strikethrough().foregroundStyle(.inkSecondary).lineLimit(1)
                Image(systemName: "arrow.right").font(.system(size: 9, weight: .semibold)).foregroundStyle(.inkSecondary)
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

    private func fix(_ findings: [TagFinding]) async {
        error = nil
        busy.formUnion(findings.map(\.id))
        defer { busy.subtract(findings.map(\.id)) }
        var failed: String?
        var done: Set<String> = []
        for finding in findings {
            do {
                _ = try await app.api { try await $0.fixTags(finding.id) }
                done.insert(finding.id)
            } catch {
                failed = APIError.message(error)
                break
            }
        }
        withAnimation(.smooth) { tags?.findings.removeAll { done.contains($0.id) } }
        if let failed {
            Haptics.error()
            error = failed
        } else {
            Haptics.success()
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
                            .font(.plex(size: 44, weight: .bold, relativeTo: .largeTitle))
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
                        VStack(alignment: .trailing, spacing: 6) {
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
                        VStack(spacing: 6) {
                            HStack {
                                Text(person?.firstName ?? row.username.firstName).font(.plex(.rowTitle)).foregroundStyle(.ink)
                                Spacer()
                                Text(Format.bytes(row.bytes)).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                            }
                            StorageBar(whole: library, parts: [(row.bytes, .brand)])
                        }
                    }
                    .padding(.vertical, 8)
                    .flatListRow()
                }
                if !storage.biggest.isEmpty {
                    Section {
                        ForEach(storage.biggest) { album in
                            AlbumLink(row: album) {
                                HStack(spacing: Spacing.s) {
                                    CoverArt.folder(artist: album.artist, album: album.album, size: 44)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(album.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                                        Text(album.artist).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                                    }
                                    Spacer()
                                    Text(Format.bytes(album.bytes)).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                                }
                            }
                            .padding(.vertical, 6)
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
        HStack(spacing: 14) {
            Text("LB")
                .font(.plex(size: 12, weight: .semibold, relativeTo: .caption))
                .foregroundStyle(.white)
                .frame(width: 30, height: 30)
                .background(Color.listenBrainz, in: Circle())
            VStack(alignment: .leading, spacing: 2) {
                Text("ListenBrainz").font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let name = account?.username {
                    Text(name).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                } else if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
                }
            }
            Spacer()
            if account?.username != nil {
                Button("Disconnect") { Task { await unlink() } }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .disabled(busy)
            } else if account != nil {
                Button("Connect") { asking = true }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glassProminent)
                    .controlSize(.small)
                    .disabled(busy)
            }
        }
        .padding(.vertical, 8)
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
