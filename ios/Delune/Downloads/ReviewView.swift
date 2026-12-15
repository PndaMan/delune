import SwiftUI

/// Downloads waiting for a yes before they reach the library.
struct ReviewListView: View {
    @Environment(AppModel.self) private var app
    @Namespace private var zoom

    var body: some View {
        NavigationStack {
            Group {
                if app.downloads.readyForReview.isEmpty {
                    ContentUnavailableView("Nothing to review", systemImage: "checkmark.seal")
                } else {
                    List(app.downloads.readyForReview) { job in
                        NavigationLink(value: job) {
                            HStack(spacing: 14) {
                                FolderArtwork(artist: job.parent, album: job.title, cornerRadius: 10)
                                    .frame(width: 64, height: 64)
                                    .zoomSource(id: job.id, in: zoom)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(job.title).font(.body.weight(.semibold)).lineLimit(1)
                                    if let parent = job.parent {
                                        Text(parent).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                                    }
                                    Text(JobDescription.describe(job))
                                        .font(.footnote)
                                        .foregroundStyle(job.review == .ready ? Color.green : Color.secondary)
                                }
                            }
                            .padding(.vertical, 4)
                        }
                    }
                    .listStyle(.plain)
                    .refreshable {
                        Haptics.light()
                        await app.downloads.refresh()
                    }
                }
            }
            .navigationTitle("Review")
            .navigationDestination(for: DownloadJob.self) { job in
                ReviewDetailView(jobID: job.id, fallback: job)
                    .zoomDestination(id: job.id, in: zoom)
            }
        }
    }
}

struct ReviewDetailView: View {
    let jobID: String
    let fallback: DownloadJob

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var report: ReviewReport?
    @State private var loadError: String?
    @State private var importing = false
    @State private var problem: String?
    @State private var confirmingDiscard = false

    private var job: DownloadJob { app.downloads.job(id: jobID) ?? fallback }

    private var own: Bool { job.requestedBy == nil || job.requestedBy == app.me?.username }
    private var canImport: Bool {
        guard let me = app.me else { return false }
        return me.permissions.manage || (own && me.canImport)
    }

    var body: some View {
        List {
            header
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 8, leading: 20, bottom: 12, trailing: 20))

            if let report {
                if let reason = report.blockedReason {
                    Label(reason, systemImage: "exclamationmark.octagon")
                        .foregroundStyle(.red)
                        .listRowSeparator(.hidden)
                }
                ForEach(report.warnings, id: \.self) { warning in
                    Label(warning, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange)
                        .listRowSeparator(.hidden)
                }
                if !report.conflicts.isEmpty {
                    Label(
                        "\(Format.plural(report.conflicts.count, "file")) already in your library will be replaced",
                        systemImage: "arrow.triangle.swap"
                    )
                    .foregroundStyle(.orange)
                    .listRowSeparator(.hidden)
                }
                Section {
                    ForEach(report.tracks, id: \.file) { track in
                        ReviewTrackRow(track: track, multiDisc: Set(report.tracks.map(\.disc)).count > 1)
                    }
                }
            } else if let loadError {
                Text(loadError).foregroundStyle(.secondary).listRowSeparator(.hidden)
            } else {
                HStack(spacing: 12) {
                    ProgressView()
                    Text("Checking the files").foregroundStyle(.secondary)
                }
                .listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .bottom) { actions }
        .task(id: job.review) { await load() }
        .confirmationDialog("Discard this download and delete its files?", isPresented: $confirmingDiscard, titleVisibility: .visible) {
            Button("Discard", role: .destructive) {
                Task {
                    await app.downloads.remove(job)
                    dismiss()
                }
            }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 10) {
            FolderArtwork(artist: job.parent, album: job.title, large: true, cornerRadius: 20)
                .aspectRatio(1, contentMode: .fit)
                .frame(maxWidth: .infinity)
                .shadow(color: .black.opacity(0.35), radius: 24, y: 14)
                .padding(.bottom, 6)
            Text(report?.album ?? job.title)
                .font(.title.bold())
            Text(report?.albumArtist ?? job.parent ?? job.username)
                .font(.title3)
                .foregroundStyle(.secondary)
            if let year = report?.year {
                Text(String(year)).font(.subheadline).foregroundStyle(.secondary)
            }
            if let requester = job.requestedBy, !own {
                Text("Asked for by \(requester)").font(.subheadline).foregroundStyle(.secondary)
            }
        }
    }

    private var actions: some View {
        VStack(spacing: 6) {
            if let problem {
                Text(problem).font(.footnote).foregroundStyle(.red)
            }
            HStack(spacing: 10) {
                Button(role: .destructive) {
                    confirmingDiscard = true
                } label: {
                    Image(systemName: "trash")
                        .frame(width: 50, height: 50)
                }
                .buttonStyle(.bordered)
                .accessibilityLabel("Discard")

                Button(action: importRelease) {
                    Group {
                        if importing {
                            ProgressView()
                        } else {
                            Text(!canImport ? "Waiting for an admin" : own ? "Import" : "Approve and import")
                        }
                    }
                    .font(.headline)
                    .frame(maxWidth: .infinity)
                    .frame(height: 50)
                }
                .buttonStyle(.borderedProminent)
                .disabled(!canImport || report == nil || report?.blockedReason != nil || importing)
            }
        }
        .buttonBorderShape(.roundedRectangle(radius: 14))
        .padding(.horizontal, 20)
        .padding(.vertical, 10)
        .background(.bar)
    }

    private func load() async {
        let id = jobID
        while !Task.isCancelled {
            do {
                if let found = try await app.api({ try await $0.review(id) }) {
                    report = found
                    loadError = nil
                    return
                }
            } catch {
                loadError = APIError.from(error).localizedDescription
                return
            }
            // 202: still checking.
            try? await Task.sleep(for: .seconds(2))
        }
    }

    private func importRelease() {
        importing = true
        problem = nil
        let id = jobID
        Task {
            defer { importing = false }
            do {
                _ = try await app.api { try await $0.importRelease(id) }
                Haptics.success()
                await app.downloads.refresh()
                dismiss()
            } catch {
                Haptics.error()
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

private struct ReviewTrackRow: View {
    let track: ReviewTrack
    let multiDisc: Bool

    var body: some View {
        HStack(alignment: .top, spacing: 14) {
            Text(multiDisc ? "\(track.disc)-\(track.track)" : "\(track.track)")
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(.tertiary)
                .frame(minWidth: 26, alignment: .trailing)
            VStack(alignment: .leading, spacing: 3) {
                Text(track.title).lineLimit(2)
                HStack(spacing: 8) {
                    if let label = track.qualityLabel {
                        Text(label).foregroundStyle(QualityTier(track.quality).color)
                    }
                    if let replaces = track.replaces {
                        Text("Replaces \(replaces)").foregroundStyle(.secondary)
                    }
                    if track.skipped {
                        Text("Already have it").foregroundStyle(.secondary)
                    }
                }
                .font(.caption)
                if let problem = track.problem {
                    Label(problem, systemImage: track.suspectTranscode ? "waveform.badge.exclamationmark" : "exclamationmark.triangle")
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            Spacer()
            Text(Format.trackTime(track.durationSecs))
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(.secondary)
        }
        .padding(.vertical, 2)
        .opacity(track.skipped ? 0.5 : 1)
    }
}
