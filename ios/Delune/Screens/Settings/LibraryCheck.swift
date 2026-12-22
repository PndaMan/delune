import SwiftUI

/// Albums split over folders or showing up twice, tracks in an album twice, and the changes that
/// can be undone (web: library-health-panel). For people who may delete from the library.
struct LibraryCheckSettings: View {
    @Environment(AppModel.self) private var app
    @State private var health: LibraryCheckReport?
    @State private var error: String?
    @State private var problem: String?
    @State private var checking = false
    @State private var working: Set<String> = []
    @State private var confirming: CheckFinding?

    /// A fix that touches more files than this asks first.
    private static let confirmOver = 20

    var body: some View {
        SettingsPage("Library check") {
            CheckLoad(value: health, error: error, retry: { Task { await load(again: true) } }) { health in
                header(health).titleRow()
                if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
                ForEach(health.fixable) { finding in
                    findingRow(finding).flatListRow()
                }
                if health.ignored > 0 {
                    HStack {
                        Text("\(Format.plural(health.ignored, "ignored finding")) hidden")
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                        Spacer()
                        Button("Show again") { run("ignored") { try await $0.unignoreFindings() } }
                            .font(.plex(.bodyMedium))
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(working.contains("ignored"))
                    }
                    .padding(.vertical, Spacing.s)
                    .flatListRow()
                }
                if !health.trash.isEmpty {
                    Section {
                        ForEach(health.trash) { batch in batchRow(batch).flatListRow() }
                    } header: {
                        SettingsHeader("Recent changes")
                    }
                }
            }
        }
        .refreshable { await load(again: true) }
        .task { await load() }
        .onTopic(["library"]) { await load() }
        .pollWhileChecking(health?.checking == true) { await load() }
        .confirmationDialog(
            "Change \(confirming.map { Format.plural($0.files, "file") } ?? "")?",
            isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } }),
            titleVisibility: .visible, presenting: confirming
        ) { finding in
            Button(finding.wording.action) { fix(finding) }
        }
    }

    private func load(again: Bool = false) async {
        checking = true
        do {
            let fresh = try await app.api { try await $0.libraryCheckReport(again: again) }
            // The server checks in the background: the arrow keeps turning until `library` arrives.
            checking = fresh.checking == true
            withAnimation(.smooth) { health = fresh }
            error = nil
        } catch {
            checking = false
            // The screen went away; anything else ends the loading with why.
            if Task.isCancelled { return }
            self.error = APIError.message(error)
        }
    }

    private func header(_ health: LibraryCheckReport) -> some View {
        let tidy = health.fixable.isEmpty
        return HStack(spacing: Spacing.s) {
            Image(systemName: tidy ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                .font(.glyph(.headline))
                .foregroundStyle(tidy ? Color.statusGood : .qualityHiRes)
            Text(tidy ? "Looks tidy" : "\(Format.plural(health.fixable.count, "thing")) to tidy")
                .plexStyle(.headline)
                .foregroundStyle(.ink)
            Spacer()
            Button { Task { await load(again: true) } } label: {
                Image(systemName: "arrow.clockwise").symbolEffect(.rotate, isActive: checking)
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .disabled(checking)
            .accessibilityLabel("Check again")
        }
        .padding(.vertical, Spacing.xs)
    }

    private func findingRow(_ finding: CheckFinding) -> some View {
        let words = finding.wording
        let busy = working.contains(finding.id)
        return VStack(alignment: .leading, spacing: Spacing.xs) {
            AlbumLink(row: finding) {
                VStack(alignment: .leading, spacing: Spacing.xs) {
                    Text(words.title)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .fixedSize(horizontal: false, vertical: true)
                    VStack(alignment: .leading, spacing: Spacing.hair) {
                        ForEach(lines(finding), id: \.self) { line in
                            Text(line).lineLimit(1).truncationMode(.middle)
                        }
                    }
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: Spacing.xs) {
                Button {
                    if finding.files > Self.confirmOver { confirming = finding } else { fix(finding) }
                } label: {
                    HStack(spacing: Spacing.xs) {
                        if busy { InlineSpinner(.mini, tint: .onBrand) }
                        Text(words.action)
                    }
                }
                .buttonStyle(.glassProminent)
                .tint(.brand)
                Button("Ignore") { run(finding.id) { try await $0.ignoreFinding(finding.key) } }
                    .buttonStyle(.glass)
            }
            .font(.plex(.bodyMedium))
            .controlSize(.small)
            .disabled(busy)
            .padding(.top, Spacing.hair)
        }
        .padding(.vertical, Spacing.s)
    }

    /// The folders or files a finding is about, one per line.
    private func lines(_ finding: CheckFinding) -> [String] {
        switch finding.kind {
        case "split-album", "mixed-album":
            return finding.folders + finding.strays.map { ($0 as NSString).lastPathComponent }
        default:
            return finding.duplicates.map { copies in
                copies.map { ($0 as NSString).lastPathComponent }.joined(separator: ", ")
            }
        }
    }

    private func batchRow(_ batch: TrashBatch) -> some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(batch.label ?? "Changes to your library")
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text("\(When.short(batch.createdAt)), \(batch.counts)")
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            Button {
                run(batch.id) { api in _ = try await api.restoreTrash(batch.id) }
            } label: {
                Label("Undo", systemImage: "arrow.uturn.backward")
            }
            .font(.plex(.bodyMedium))
            .buttonStyle(.glass)
            .controlSize(.small)
            .disabled(working.contains(batch.id))
        }
        .padding(.vertical, Spacing.s)
    }

    private func fix(_ finding: CheckFinding) {
        run(finding.id) { api in _ = try await api.fixFinding(finding.id) }
    }

    /// One change, then the check again.
    private func run(_ id: String, _ op: @escaping @Sendable (any DeluneAPI) async throws -> Void) {
        working.insert(id)
        problem = nil
        Task {
            do {
                try await app.api { try await op($0) }
                Haptics.success()
            } catch {
                Haptics.error()
                problem = APIError.message(error)
            }
            await load()
            working.remove(id)
        }
    }
}
