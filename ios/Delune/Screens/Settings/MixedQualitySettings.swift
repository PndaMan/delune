import SwiftUI

// Profile › Library › Mixed quality: albums whose tracks aren't all one quality (web:
// library-health-panel.tsx). Only flagged: the one action looks for a better copy, which goes
// through Review like any other, so nothing in the library changes from here.

struct MixedQualitySettings: View {
    @Environment(AppModel.self) private var app
    @State private var report: LibraryHealthReport?
    @State private var error: String?

    var body: some View {
        SettingsPage("Mixed quality") {
            CheckLoad(value: report, error: error, retry: { Task { await load(again: true) } }) { report in
                let found = report.mixedQuality
                if found.isEmpty {
                    EmptyState("Every album is one quality", illumination: 0.1).titleRow()
                } else {
                    ForEach(found) { finding in
                        MixedQualityRow(finding: finding).flatListRow()
                    }
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                CheckAgainButton(checking: report?.checking == true) { Task { await load(again: true) } }
            }
        }
        .task { await load() }
        .onTopic(["library"]) { await load() }
        .pollWhileChecking(report?.checking == true) { await load() }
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
}

/// One album: its cover, the qualities its tracks are at, and a better copy on the way once asked.
private struct MixedQualityRow: View {
    let finding: HealthFinding
    @Environment(AppModel.self) private var app
    @State private var failed: String?

    private var hunt: Hunt? { app.hunts.hunt(artist: finding.artist, album: finding.title) }

    var body: some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            AlbumLink(row: finding) { about }
            Spacer(minLength: Spacing.xs)
            if app.canHunt, hunt == nil {
                RowMoreMenu(subject: finding.title) {
                    Button("Find a better copy", systemImage: "arrow.down.to.line") { findBetter() }
                }
            }
        }
        .padding(.vertical, Spacing.xs)
        .contextMenu {
            Button("Copy folder", systemImage: "doc.on.doc") { UIPasteboard.general.string = finding.folders.first }
        }
    }

    /// Cover, titles and the qualities in the one folder: the part of a row that opens the album.
    private var about: some View {
        HStack(alignment: .top, spacing: Spacing.s) {
            CoverArt.folder(artist: finding.artist, album: finding.title, size: 56)
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                Text(finding.title).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text(finding.artist).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                // One entry per quality, all in the album's one folder.
                ForEach(Array(finding.copies.enumerated()), id: \.offset) { _, copy in
                    HStack(spacing: Spacing.xs) {
                        QualityMark(label: copy.qualityLabel ?? "Unknown", tier: copy.tier)
                        Text(Format.plural(copy.tracks, "track"))
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                    }
                }
                if let hunt {
                    Text(hunt.label).font(.plex(.detail)).foregroundStyle(hunt.labelColor).lineLimit(1)
                } else if let failed {
                    Text(failed).font(.plex(.detail)).foregroundStyle(.danger).lineLimit(2)
                }
            }
        }
    }

    private func findBetter() {
        var request = HuntRequest(artist: finding.artist, album: finding.title, minQuality: .lossless)
        // The library has the album; this is for a copy that's all one quality.
        request.again = true
        Task {
            do {
                _ = try await app.hunts.start(request)
                failed = nil
                Haptics.success()
            } catch {
                failed = APIError.message(error)
                Haptics.error()
            }
        }
    }
}
