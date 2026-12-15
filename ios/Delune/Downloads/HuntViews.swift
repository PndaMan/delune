import SwiftUI

/// One album delune is getting the best copy of, in the Downloads list (web: hunts-section.tsx).
struct HuntRow: View {
    let hunt: Hunt
    @Environment(AppModel.self) private var app

    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        HStack(alignment: .top, spacing: 14) {
            HuntArtwork(hunt: hunt, large: false)
                .frame(width: 56, height: 56)
            VStack(alignment: .leading, spacing: 5) {
                Text(hunt.album)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                Text(hunt.artist)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                if hunt.status == .downloading, let job, job.isRunning {
                    ProgressView(value: job.progress)
                        .tint(Color.accentColor)
                        .padding(.vertical, 2)
                }
                HStack(spacing: 6) {
                    if hunt.isBusy { ProgressView().controlSize(.mini) }
                    Text(hunt.label)
                        .foregroundStyle(hunt.labelColor)
                        .lineLimit(2)
                }
                .font(.footnote)
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }
}

/// The hunt's cover when it has one, else the cover the server finds for the album.
struct HuntArtwork: View {
    let hunt: Hunt
    var large: Bool

    var body: some View {
        if let cover = hunt.cover {
            RemoteImage(address: cover, maxPixels: large ? 1200 : 300, cornerRadius: large ? 16 : 10)
        } else {
            FolderArtwork(artist: hunt.artist, album: hunt.album, large: large, cornerRadius: large ? 16 : 10)
        }
    }
}

/// Everything about one hunt: where it is, the copies it tried, and the closest copies to pick
/// from when there's no perfect one.
struct HuntDetailView: View {
    let huntID: String
    let fallback: Hunt

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var picking: String?
    @State private var working = false
    @State private var problem: String?
    @State private var confirmingStop = false
    @State private var gettingAnyway = false

    private var hunt: Hunt { app.hunts.hunt(id: huntID) ?? fallback }
    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        NavigationStack {
            List {
                header
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 8, leading: 20, bottom: 12, trailing: 20))

                if let problem {
                    Text(problem)
                        .font(.footnote)
                        .foregroundStyle(.red)
                        .listRowSeparator(.hidden)
                }

                if hunt.status == .review {
                    if let job {
                        NavigationLink {
                            ReviewDetailView(jobID: job.id, fallback: job)
                        } label: {
                            Label("Review it", systemImage: "checkmark.seal")
                                .font(.headline)
                        }
                    } else {
                        Button {
                            dismiss()
                            Router.shared.go(.tab(.review))
                        } label: {
                            Label("Review it", systemImage: "checkmark.seal")
                                .font(.headline)
                        }
                    }
                }

                if hunt.status == .needsPick, !hunt.options.isEmpty {
                    Section {
                        ForEach(hunt.options) { option in
                            optionRow(option)
                        }
                    } header: {
                        SectionTitle("Pick a copy")
                    }
                }

                if hunt.offersLossy {
                    Section {
                        if gettingAnyway {
                            ForEach(hunt.options) { option in
                                optionRow(option)
                            }
                        } else {
                            Button("Get anyway") {
                                withAnimation { gettingAnyway = true }
                            }
                            .font(.headline)
                        }
                    } header: {
                        if gettingAnyway { SectionTitle("Get anyway") }
                    }
                }

                if !hunt.attempts.isEmpty {
                    Section {
                        ForEach(Array(hunt.attempts.enumerated().reversed()), id: \.offset) { _, attempt in
                            AttemptRow(attempt: attempt)
                        }
                    } header: {
                        SectionTitle("Copies tried")
                    }
                }
            }
            .listStyle(.plain)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
                if hunt.isActive {
                    ToolbarItemGroup(placement: .bottomBar) {
                        Button("Stop", role: .destructive) { confirmingStop = true }
                            .tint(.red)
                            .disabled(working)
                        Spacer()
                        if hunt.canRetry {
                            Button("Search again", action: retry)
                                .disabled(working)
                        }
                    }
                }
            }
            .confirmationDialog(
                "Stop getting \(hunt.album)?",
                isPresented: $confirmingStop,
                titleVisibility: .visible
            ) {
                Button("Stop", role: .destructive, action: stop)
            } message: {
                if hunt.status == .downloading {
                    Text("The copy downloading now is thrown away.")
                }
            }
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 16) {
            HuntArtwork(hunt: hunt, large: true)
                .frame(width: 112, height: 112)
                .shadow(color: .black.opacity(0.25), radius: 12, y: 6)
            VStack(alignment: .leading, spacing: 6) {
                Text(hunt.album)
                    .font(.title2.bold())
                    .lineLimit(3)
                Text(hunt.artist)
                    .font(.headline)
                    .foregroundStyle(.secondary)
                HStack(spacing: 6) {
                    HuntStatusIcon(hunt: hunt)
                    Text(hunt.label)
                        .foregroundStyle(hunt.labelColor)
                }
                .font(.subheadline.weight(.medium))
                .padding(.top, 2)
                if hunt.status == .downloading, let job, job.isRunning {
                    ProgressView(value: job.progress)
                        .tint(Color.accentColor)
                    Text(JobDescription.describe(job))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                if let message = hunt.message {
                    Text(message)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func optionRow(_ option: HuntOption) -> some View {
        let candidate = option.candidate
        return HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(candidate.qualityText)
                        .foregroundStyle(candidate.tier.color)
                        .fontWeight(.semibold)
                    Text("\(option.matched) of \(Format.plural(option.expected, "track"))")
                        .foregroundStyle(option.matched >= option.expected ? Color.primary : Color.orange)
                }
                .font(.subheadline)
                Text(candidate.username)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                if !option.problems.isEmpty {
                    Text(option.problems.joined(separator: "\n"))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 8)
            Button {
                pick(option)
            } label: {
                if picking == option.id {
                    ProgressView()
                } else {
                    Text("Pick")
                }
            }
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.capsule)
            .disabled(picking != nil || working)
        }
        .padding(.vertical, 4)
    }

    private func pick(_ option: HuntOption) {
        picking = option.id
        problem = nil
        let hunt = hunt
        Task {
            defer { picking = nil }
            do {
                try await app.hunts.pick(option, for: hunt)
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }

    private func retry() {
        working = true
        problem = nil
        let hunt = hunt
        Task {
            defer { working = false }
            do {
                try await app.hunts.retry(hunt)
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }

    private func stop() {
        working = true
        problem = nil
        let hunt = hunt
        Task {
            defer { working = false }
            do {
                try await app.hunts.stop(hunt)
                dismiss()
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

/// One copy a hunt tried: whose, what quality, and how it went.
private struct AttemptRow: View {
    let attempt: HuntAttempt

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 8) {
                Text(attempt.username.isEmpty ? "Nobody" : attempt.username)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                if let quality = attempt.qualityLabel {
                    Text(quality)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                if attempt.picked == true {
                    Text("Picked")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                }
            }
            Text(attempt.outcome.label)
                .font(.footnote.weight(.medium))
                .foregroundStyle(color)
            if let reason = attempt.reason {
                Text(reason)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 2)
    }

    private var color: Color {
        switch attempt.outcome {
        case .ready: .green
        case .failed, .stalled, .faulty: .orange
        default: .secondary
        }
    }
}
