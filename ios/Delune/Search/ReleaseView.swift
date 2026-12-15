import SwiftUI

/// One person's copy of a release: big art, the files, and Download.
struct ReleaseView: View {
    let candidate: Candidate
    let context: String?

    @Environment(AppModel.self) private var app
    @State private var starting = false
    @State private var problem: String?
    @State private var requested = false
    /// Which release this folder is, for "Get best copy" (the folder's own names are often messy).
    @State private var artwork: Artwork?

    private var job: DownloadJob? { app.downloads.job(for: candidate) }
    private var tracks: [CandidateFile] { candidate.audio }
    private var images: [CandidateFile] {
        candidate.files.filter { !$0.audio && ["jpg", "jpeg", "png", "webp"].contains(($0.name as NSString).pathExtension.lowercased()) }
    }

    var body: some View {
        List {
            header
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 8, leading: 20, bottom: 8, trailing: 20))

            action
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 16, trailing: 20))

            Section {
                ForEach(Array(tracks.enumerated()), id: \.element.path) { index, file in
                    TrackRow(number: index + 1, title: Format.trackTitle(file.name), duration: file.durationSecs,
                             detail: candidate.mixedQuality ? file.qualityLabel : nil)
                        .contextMenu {
                            if app.me?.permissions.download ?? true, job == nil {
                                Button {
                                    download(files: [file] + images)
                                } label: {
                                    Label("Download just this", systemImage: "arrow.down")
                                }
                            }
                        }
                }
            }
        }
        .listStyle(.plain)
        .navigationBarTitleDisplayMode(.inline)
        .task(id: candidate.id) {
            let (artist, album, context, app) = (candidate.parent, candidate.title, context, app)
            // Same lookup (and cache entry) as the header's artwork.
            artwork = await ArtworkCache.shared.lookup(artist: artist, album: album, context: context) {
                do {
                    let found = try await app.api { try await $0.artwork(artist: artist, album: album, context: context) }
                    return .some(found)
                } catch {
                    return nil
                }
            }
        }
    }

    /// The same album, but whichever complete copy is best, from anyone sharing it (web: BestCopyOf).
    @ViewBuilder
    private var bestCopy: some View {
        if let artist = artwork?.artist ?? candidate.parent {
            BestCopyButton(artist: artist, album: artwork?.album ?? candidate.title, cover: artwork?.cover,
                           prominent: false)
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 14) {
            FolderArtwork(artist: candidate.parent, album: candidate.title, context: context, large: true, cornerRadius: 20)
                .aspectRatio(1, contentMode: .fit)
                .frame(maxWidth: .infinity)
                .shadow(color: .black.opacity(0.35), radius: 24, y: 14)
                .padding(.bottom, 6)
            Text(candidate.title)
                .font(.title.bold())
                .lineLimit(3)
            if let parent = candidate.parent {
                Text(parent)
                    .font(.title3)
                    .foregroundStyle(.secondary)
            }
            HStack(spacing: 10) {
                Text(candidate.qualityText)
                    .foregroundStyle(candidate.tier.color)
                    .fontWeight(.semibold)
                Text("\(Format.plural(candidate.audioFiles, "track")), \(Format.bytes(candidate.totalBytes))")
                    .foregroundStyle(.secondary)
            }
            .font(.subheadline)
            Label(candidate.username, systemImage: candidate.freeSlot ? "bolt.fill" : "hourglass")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var action: some View {
        if let job {
            JobProgressCard(job: job)
        } else if app.me?.permissions.download ?? true {
            VStack(alignment: .leading, spacing: 8) {
                Button {
                    download(files: nil)
                } label: {
                    Group {
                        if starting { ProgressView() } else { Label("Download", systemImage: "arrow.down") }
                    }
                    .font(.headline)
                    .frame(maxWidth: .infinity)
                    .frame(height: 50)
                }
                .buttonStyle(.borderedProminent)
                .buttonBorderShape(.roundedRectangle(radius: 14))
                .disabled(starting)
                if let problem {
                    Text(problem).font(.footnote).foregroundStyle(.red)
                }
                bestCopy
            }
        } else if app.me?.permissions.request ?? false {
            Button {
                ask()
            } label: {
                Group {
                    if requested { Label("Asked", systemImage: "checkmark") } else { Text("Ask for this album") }
                }
                .font(.headline)
                .frame(maxWidth: .infinity)
                .frame(height: 50)
            }
            .buttonStyle(.bordered)
            .buttonBorderShape(.roundedRectangle(radius: 14))
            .disabled(requested || starting)
        } else {
            Text("Downloading isn't on for your account.")
                .foregroundStyle(.secondary)
        }
    }

    private func download(files: [CandidateFile]?) {
        starting = true
        problem = nil
        Task {
            defer { starting = false }
            do {
                try await app.downloads.start(candidate, files: files)
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }

    private func ask() {
        starting = true
        let candidate = candidate
        let request = NewRequest(
            title: candidate.title, artist: candidate.parent,
            query: [candidate.parent, candidate.title].compactMap { $0 }.joined(separator: " "),
            link: nil, download: DownloadJobRequest(candidate: candidate),
            qualityLabel: candidate.qualityLabel, note: nil)
        Task {
            defer { starting = false }
            do {
                try await app.api { try await $0.createRequest(request) }
                requested = true
                Haptics.success()
            } catch {
                Haptics.error()
            }
        }
    }
}

/// A download in flight, where the Download button was.
struct JobProgressCard: View {
    let job: DownloadJob
    @Environment(AppModel.self) private var app

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(JobDescription.describe(job))
                    .font(.subheadline.weight(.medium))
                    .lineLimit(2)
                Spacer()
                if job.status == .ready {
                    Button("Review") { Router.shared.go(.tab(.review)) }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                } else if job.status == .imported {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                }
            }
            if job.isRunning {
                ProgressView(value: job.progress)
                    .tint(Color.accentColor)
            }
        }
        .padding(14)
        .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

struct TrackRow: View {
    let number: Int
    let title: String
    let duration: Double?
    var detail: String?

    var body: some View {
        HStack(spacing: 14) {
            Text("\(number)")
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(.tertiary)
                .frame(minWidth: 22, alignment: .trailing)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).lineLimit(2)
                if let detail {
                    Text(detail).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            Text(Format.trackTime(duration))
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(.secondary)
        }
        .padding(.vertical, 2)
    }
}
