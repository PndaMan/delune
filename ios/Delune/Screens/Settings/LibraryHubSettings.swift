import SwiftUI

/// Profile › Library: every check with its own light, Fix all once they're done, then the library's facts and
/// Recent changes. No page has to be opened to find out.
struct LibraryHubSettings: View {
    @Environment(AppModel.self) private var app
    @State private var confirming = false
    @State private var options: LibraryOptions?
    @State private var optionsError: String?
    @State private var failedOptions: LibraryOptions?
    private var model: LibraryChecksModel { .shared }
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        let checks = model.checks
        SettingsPage("Library") {
            if app.canDelete {
                if !model.fixable.isEmpty || jobs.isFixing(LibraryChecksModel.fixAllID) {
                    fixAll.titleRow()
                }
                row(.duplicates, "Duplicates", "square.on.square", \.duplicates)
                row(.splitAlbums, "Split albums", "square.split.2x1", \.splitAlbums)
                row(.mixedQuality, "Mixed quality", "waveform", \.mixedQuality)
                row(.tags, "Tags and covers", "tag", \.tags)
            }
            if app.canSettings, let options {
                SettingsToggle(
                    title: "Fix on its own",
                    isOn: Binding(get: { self.options?.autoFix ?? options.autoFix }, set: { on in
                        save(LibraryOptions(autoFix: on))
                    })
                )
                .flatListRow()
                if let optionsError {
                    SaveErrorRow(message: optionsError, retry: failedOptions.map { next -> () -> Void in { save(next) } })
                        .titleRow()
                }
            }
            Section {
                fact(.unplayed, "Never played", "moon.zzz", value: checks?.unplayed?.formatted())
                if app.canApprove {
                    fact(.upgrades, "Upgrades", "arrow.up.circle", value: checks?.upgrades?.formatted())
                }
                if app.canPeople || app.canSettings {
                    fact(.storage, "Storage", "internaldrive", value: checks?.libraryBytes.map(Format.bytes))
                }
            } header: {
                if let albums = checks?.albums {
                    SettingsHeader("\(albums.formatted()) \(albums == 1 ? "album" : "albums")")
                }
            }
            if app.canDelete, let checks {
                RecentChanges(changes: checks.changes, ignored: checks.ignored ?? 0) { await model.load() }
            }
        }
        .toolbar {
            if app.canDelete, !model.outdated {
                ToolbarItem(placement: .topBarTrailing) {
                    CheckAgainButton(checking: !model.unanswered && checks?.checking == true) {
                        Task { await model.load(again: true) }
                    }
                }
            }
        }
        .task {
            if app.canSettings {
                options = try? await app.api { try await $0.libraryOptions() }
            }
        }
        .task { await model.load() }
        .onTopic(["library"]) { await model.load() }
        .onChange(of: jobs.ended) { Task { await model.load() } }
        .pollWhileChecking(checks?.checking == true) { await model.load() }
        .reloadOnReconnect(failed: model.unanswered) { Task { await model.load() } }
        .confirmationDialog("Fix \(Format.plural(model.asking.count, "album"))?", isPresented: $confirming,
                            titleVisibility: .visible) {
            Button(model.asking.count == 1 ? "Fix" : "Fix all", action: fix)
        }
    }

    // MARK: Checks

    private func row(_ route: SettingsRoute, _ title: String, _ systemImage: String,
                     _ check: KeyPath<LibraryChecks, LibraryCheck?>) -> some View {
        let light = model.light(check)
        return NavigationLink(value: route) {
            HStack(spacing: Spacing.s) {
                SettingsGlyph(systemImage: systemImage)
                AdaptiveRow(alignment: .center, spacing: Spacing.xs) {
                    Text(title)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    CheckLightMark(light: light)
                }
            }
            .padding(.vertical, Spacing.s)
            .contentShape(Rectangle())
        }
        .accessibilityLabel([title, light.spoken].compactMap { $0 }.joined(separator: ", "))
        .flatListRow()
    }

    private func fact(_ route: SettingsRoute, _ title: String, _ systemImage: String, value: String?) -> some View {
        NavigationLink(value: route) {
            SettingsLabel(title: title, systemImage: systemImage, value: value)
        }
        .flatListRow()
    }

    private var fixAll: some View {
        let running = jobs.isFixing(LibraryChecksModel.fixAllID)
        let fixing = jobs.progress(LibraryChecksModel.fixAllID).map { "Fixing \($0.done.formatted()) of \($0.total.formatted())" }
        let count = model.fixable.count
        return Button {
            model.ask()
            confirming = true
        } label: {
            HStack(spacing: Spacing.xs) {
                if running { InlineSpinner(.small, tint: .onBrand) }
                Text(running ? fixing ?? "Fixing" : count == 1 ? "Fix 1 album" : "Fix all \(count.formatted())")
                    .monospacedDigit()
            }
            .font(.plex(.rowTitle, weight: .semibold))
            .foregroundStyle(Color.onBrand)
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(.glassProminent)
        .tint(.brand)
        .controlSize(.large)
        // Not `disabled`: grey on grey can't be read.
        .allowsHitTesting(!running)
        .padding(.vertical, Spacing.xs)
    }

    /// Exactly the ones asked about, as one job with one Undo.
    private func fix() {
        let ids = model.asking
        jobs.run([LibraryChecksModel.fixAllID] + ids) { try await $0.fixLibrary(ids) } failed: { error in
            Toasts.shared.error(APIError.message(error))
        }
    }

    /// Live save: the switch moves now, and snaps back with the reason under it if it didn't go.
    private func save(_ next: LibraryOptions) {
        let before = options
        options = next
        optionsError = nil
        Task {
            do {
                options = try await app.api { try await $0.setLibraryOptions(next) }
                failedOptions = nil
            } catch {
                Haptics.error()
                options = before
                optionsError = APIError.message(error)
                failedOptions = next
            }
        }
    }
}

/// A check's light: a ring while it reads, then how many it found, or a tick.
struct CheckLightMark: View {
    var light: CheckLight

    var body: some View {
        HStack(spacing: Spacing.xs) {
            switch light {
            case .off:
                EmptyView()
            case .reading(let found, let progress):
                if found > 0 {
                    count(found)
                } else if let progress {
                    Text(progress.percent).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                }
                CheckRing(fraction: progress?.fraction ?? 0)
            case .found(let found):
                count(found)
                mark("exclamationmark.circle.fill", .warning)
            case .clear:
                mark("checkmark.circle.fill", .statusGood)
            case .failed(let found):
                if found > 0 {
                    count(found)
                } else {
                    Text("Failed").font(.plex(.detail)).foregroundStyle(.danger)
                }
                mark("xmark.circle.fill", .danger)
            }
        }
        .fixedSize()
        .contentTransition(.numericText())
    }

    private func count(_ found: Int) -> some View {
        Text(found.formatted())
            .font(.plex(.rowTitle, weight: .semibold))
            .monospacedDigit()
            .foregroundStyle(.warning)
    }

    private func mark(_ systemImage: String, _ color: Color) -> some View {
        Image(systemName: systemImage).font(.glyph(.rowTitle)).foregroundStyle(color)
    }
}

/// How far a check has read, the size of the mark that takes its place.
private struct CheckRing: View {
    var fraction: Double
    @ScaledMetric(relativeTo: .body) private var size: CGFloat = 18

    var body: some View {
        let line = size * 0.14
        ZStack {
            Circle().stroke(Color.ink.opacity(0.15), lineWidth: line)
            if fraction > 0 {
                Circle()
                    .trim(from: 0, to: max(0.03, fraction))
                    .stroke(Color.brand, style: StrokeStyle(lineWidth: line, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
        }
        .padding(1) // spacing: the stroke's half width
        .frame(width: size, height: size)
        .animation(.smooth, value: fraction)
    }
}

/// The last fixes, each with Undo, and ignored findings to show again.
struct RecentChanges: View {
    var changes: [RecentChange]
    var ignored: Int
    var reload: () async -> Void
    @Environment(AppModel.self) private var app
    @State private var showingIgnored = false
    private var jobs: LibraryJobs { .shared }

    var body: some View {
        if !changes.isEmpty {
            Section {
                ForEach(changes.prefix(5)) { change in row(change).flatListRow() }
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

    private func row(_ change: RecentChange) -> some View {
        HStack(spacing: Spacing.s) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(change.label ?? "Changes to your library")
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text(Self.when(change.createdAt))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: Spacing.xs)
            if jobs.isFixing(change.id) {
                InlineSpinner(.small)
            } else if change.mayUndo != false {
                Button("Undo", systemImage: "arrow.uturn.backward") { jobs.undo(change.id) }
                    .labelStyle(.iconOnly)
                    .rowButton()
                    .accessibilityLabel("Undo \(change.label ?? "")")
            }
        }
        .padding(.vertical, Spacing.xs)
    }

    /// "Just now", "3 h ago": it starts the line.
    private static func when(_ unix: Int64) -> String {
        let text = When.short(unix)
        return text.prefix(1).uppercased() + text.dropFirst()
    }
}
