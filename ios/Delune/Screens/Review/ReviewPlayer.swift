import AVFoundation
import Observation
import SwiftUI

/// One player for every download being checked: a play button on each track streams the file
/// from the server (with the session's token), so it starts at once. Only one plays at a time.
@MainActor
@Observable
final class ReviewPlayer {
    static let shared = ReviewPlayer()

    struct Playing: Equatable, Sendable {
        var jobID: String
        var file: String
    }

    private(set) var current: Playing?
    private(set) var playing = false
    private(set) var loading = false
    /// 0...1 through the current track.
    private(set) var progress: Double = 0
    private(set) var error: String?
    /// The spectrogram sheet, when it's open.
    var spectrogram: SpectrogramTarget?

    @ObservationIgnored private var player: AVPlayer?
    @ObservationIgnored private var ticker: Task<Void, Never>?

    func isCurrent(_ jobID: String, _ file: String) -> Bool { current == Playing(jobID: jobID, file: file) }

    func toggle(jobID: String, file: String) {
        let wanted = Playing(jobID: jobID, file: file)
        if current == wanted {
            if playing { pause() } else { resume() }
            return
        }
        stop()
        current = wanted
        error = nil
        progress = 0
        Haptics.light()
        if DemoMode.isOn {
            // Nothing to stream in the demo: show it playing.
            playing = true
            progress = 0.35
            return
        }
        guard let api = AppModel.shared.client else { return }
        var options: [String: Any] = [:]
        if let token = api.token {
            options["AVURLAssetHTTPHeaderFieldsKey"] = ["Authorization": "Bearer \(token)", "User-Agent": APIClient.userAgent]
        }
        let asset = AVURLAsset(url: api.reviewFileURL(job: jobID, file: file), options: options)
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
        try? AVAudioSession.sharedInstance().setActive(true)
        let player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
        self.player = player
        loading = true
        player.play()
        playing = true
        tick()
    }

    func pause() {
        player?.pause()
        playing = false
    }

    func resume() {
        if DemoMode.isOn { playing = true; return }
        player?.play()
        playing = true
        tick()
    }

    func stop() {
        ticker?.cancel()
        ticker = nil
        player?.pause()
        player = nil
        current = nil
        playing = false
        loading = false
        progress = 0
    }

    /// Follows the player while something plays: loading, how far along, the end, a failure.
    private func tick() {
        ticker?.cancel()
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                guard let self, let player = self.player, let item = player.currentItem else { return }
                if item.status == .failed {
                    self.error = "Can't play this file here."
                    Haptics.error()
                    self.stop()
                    return
                }
                self.loading = player.timeControlStatus == .waitingToPlayAtSpecifiedRate
                let duration = item.duration.seconds
                if duration.isFinite, duration > 0 {
                    self.progress = min(1, max(0, player.currentTime().seconds / duration))
                    if self.progress >= 0.999 {
                        self.stop()
                        return
                    }
                }
                if !self.playing { return }
            }
        }
    }
}

/// A track whose spectrogram is showing.
struct SpectrogramTarget: Identifiable, Equatable, Sendable {
    var jobID: String
    var file: String
    var title: String
    var cutoffHz: Int?
    var id: String { "\(jobID)/\(file)" }
}

/// Play or pause one downloaded track, with how far it's got as a ring.
struct ReviewPlayButton: View {
    let jobID: String
    let track: ReviewTrack
    @State private var player = ReviewPlayer.shared

    private var mine: Bool { player.isCurrent(jobID, track.file) }

    var body: some View {
        Button { player.toggle(jobID: jobID, file: track.file) } label: {
            ZStack {
                Circle().fill(mine ? Color.brand : Color.wash)
                if mine {
                    Circle()
                        .trim(from: 0, to: player.progress)
                        .stroke(Color.onBrand.opacity(0.55), style: StrokeStyle(lineWidth: 2, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                        .padding(2)
                }
                if mine && player.loading {
                    ProgressView().controlSize(.mini).tint(.onBrand)
                } else {
                    Image(systemName: mine && player.playing ? "pause.fill" : "play.fill")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(mine ? Color.onBrand : .ink)
                        .offset(x: mine && player.playing ? 0 : 1)
                }
            }
            .frame(width: 32, height: 32)
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(mine && player.playing ? "Pause \(track.title)" : "Play \(track.title)")
    }
}

/// A track's spectrogram: where the sound stops shows a lossy source.
struct SpectrogramSheet: View {
    let target: SpectrogramTarget
    @Environment(AppModel.self) private var app
    @State private var image: UIImage?
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            Text(target.title)
                .plexStyle(.headline)
                .foregroundStyle(.ink)
                .lineLimit(2)
                .padding(.top, Spacing.l)
            Group {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .interpolation(.high)
                        .aspectRatio(900.0 / 320.0, contentMode: .fit)
                        .clipShape(.rect(cornerRadius: Radius.lg))
                } else if let error {
                    Text(error).font(.plex(.detail)).foregroundStyle(.danger)
                } else {
                    RoundedRectangle(cornerRadius: Radius.lg)
                        .fill(Color.wash)
                        .aspectRatio(900.0 / 320.0, contentMode: .fit)
                        .overlay { ProgressView() }
                }
            }
            if let cutoff = target.cutoffHz {
                Text("Up to \(Int((Double(cutoff) / 1000).rounded())) kHz")
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Spacing.page)
        .frame(maxWidth: .infinity, alignment: .leading)
        .task(id: target.id) { await load() }
    }

    private func load() async {
        if DemoMode.isOn {
            image = DemoSpectrogram.image(seed: target.file, cutoffHz: target.cutoffHz)
            return
        }
        let job = target.jobID, file = target.file
        do {
            let data = try await app.api { try await $0.spectrogram(job: job, file: file) }
            image = UIImage(data: data)
            if image == nil { error = "Couldn't draw this one." }
        } catch {
            self.error = APIError.message(error)
        }
    }
}

// MARK: - Import all clean

/// Imports every album waiting whose check found nothing to look at, one after another.
@MainActor
@Observable
final class CleanImports {
    static let shared = CleanImports()
    private(set) var running = false

    /// What "Import all clean" would take: ready, yours to import, and checked clean.
    func candidates(_ app: AppModel) -> [DownloadJob] {
        let reports = ReviewReports.shared
        return app.downloads.readyForReview.filter { job in
            canImport(job, app: app) && reports.check(for: job)?.isClean == true
        }
    }

    func run(_ app: AppModel) {
        let jobs = candidates(app)
        guard !jobs.isEmpty, !running else { return }
        running = true
        Task {
            var problem: String?
            for job in jobs {
                if let error = await ReviewReports.shared.importRelease(job, refreshing: false) { problem = error }
            }
            await app.downloads.refresh()
            running = false
            withAnimation(.smooth) { ReviewActions.shared.problem = problem }
        }
    }
}

/// "Import all clean", under Ready to check's title when more than one album waits.
struct ImportAllCleanButton: View {
    @Environment(AppModel.self) private var app
    @State private var imports = CleanImports.shared

    var body: some View {
        let count = imports.candidates(app).count
        if count > 0, app.downloads.readyForReview.count > 1 {
            Button { imports.run(app) } label: {
                HStack(spacing: Spacing.xs) {
                    if imports.running {
                        ProgressView().tint(.onBrand)
                    } else {
                        Image(systemName: "tray.and.arrow.down")
                    }
                    Text("Import all clean")
                }
                .font(.plex(.bodyMedium))
                .padding(.horizontal, Spacing.xs)
            }
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .disabled(imports.running)
            .padding(.vertical, Spacing.xs)
        }
    }
}
