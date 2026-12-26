import Observation
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Music on this phone (Files, a zip, "Open in delune" from another app) going to the server.
/// It becomes a download there and takes the same checks; it goes into the library by itself
/// when the uploader's role allows, otherwise it waits in Ready to check.
@MainActor
@Observable
final class AddMusicModel {
    @OnePerLaunch static var shared = AddMusicModel()

    struct Sending: Equatable {
        var name: String
        var progress: Double = 0
        var failure: String? = nil
        /// The files couldn't be copied in (not lossless, unreadable): nothing went up, so Try
        /// again can't help. Choose again opens Files instead.
        var notStaged = false
        /// Picked while this one goes: sent after it, in order.
        var queued = 0
    }

    private(set) var sending: Sending?
    /// The Files picker is up (Downloads' + and Choose again).
    var picking = false
    /// Picks waiting for the one going now (Files never drops a share).
    @ObservationIgnored private var queue: [[URL]] = []

    @ObservationIgnored private var staging: Task<Void, Never>?
    /// The saved upload this row shows, once its files are staged.
    @ObservationIgnored private var current: String?
    /// Uploads stopped here; news of them still on its way is ignored.
    @ObservationIgnored private var stopped: Set<String> = []
    @ObservationIgnored private var needsSignIn = false
    /// Keeps the app running while picked files are copied in and the upload is handed to the
    /// phone, so leaving the app right after picking doesn't stall it.
    @ObservationIgnored private var handingOver: UIBackgroundTaskIdentifier = .invalid
    /// The phone's handler for a background wake, called once its events are delivered.
    @ObservationIgnored var backgroundEventsDone: (() -> Void)?

    private var uploads: UploadQueue { BackgroundUploads.shared.queue }

    /// What can be picked: lossless audio, folders of it, zips and cover pictures.
    static let pickable: [UTType] = {
        var types: [UTType] = [.audio, .folder, .zip, .image]
        for ext in ["flac", "wav", "aiff", "aif", "wv", "ape", "m4a"] {
            if let type = UTType(filenameExtension: ext), !types.contains(type) { types.append(type) }
        }
        return types
    }()

    /// Lossy files never go up: delune keeps lossless music only. (`m4a` may be ALAC; the server
    /// checks it.)
    nonisolated static let kept: Set<String> = ["flac", "alac", "wav", "aif", "aiff", "wv", "ape", "m4a", "zip", "jpg", "jpeg", "png", "webp"]

    nonisolated static func keeps(_ name: String) -> Bool {
        let base = (name as NSString).lastPathComponent
        return !base.hasPrefix(".") && kept.contains((name as NSString).pathExtension.lowercased())
    }

    /// At launch, and when the phone wakes the app for the upload: carry on with a saved one.
    func launched() {
        guard !DemoMode.isOn else { return }
        uploads.onChange = { job, progress, finished in
            Task { @MainActor in AddMusicModel.shared.changed(job, progress: progress, finished: finished) }
        }
        BackgroundUploads.shared.onEventsDone = {
            Task { @MainActor in
                AddMusicModel.shared.backgroundEventsDone?()
                AddMusicModel.shared.backgroundEventsDone = nil
            }
        }
        BackgroundUploads.shared.setForeground(UIApplication.shared.applicationState != .background)
        uploads.resume()
    }

    /// Away, a finished upload says so with a notification. Back, the row catches up and any lane
    /// that stalled is queued again.
    func setForeground(_ foreground: Bool) {
        guard !DemoMode.isOn else { return }
        BackgroundUploads.shared.setForeground(foreground)
        if foreground { uploads.resume() }
    }

    /// Send what was picked or shared. Folders are walked for the music in them. One already
    /// going: this one waits its turn, and the row says how many are next.
    func add(_ urls: [URL]) {
        guard !urls.isEmpty else { return }
        if sending != nil, sending?.failure == nil {
            queue.append(urls)
            sending?.queued = queue.count
            Haptics.impact()
            return
        }
        stop()
        let name = Self.name(for: urls)
        sending = Sending(name: name)
        Haptics.impact()
        holdOn()
        staging = Task { [weak self] in
            let store = UploadStore.standard
            let copied = await Task.detached(priority: .userInitiated) { Self.stage(urls, store: store) }.value
            guard let self, !Task.isCancelled else {
                if case .success(let (id, _)) = copied { try? FileManager.default.removeItem(at: store.folder(id)) }
                return
            }
            self.staging = nil
            switch copied {
            case .failure(let failure):
                self.sending?.failure = failure.message
                self.sending?.notStaged = true
                self.letGo()
            case .success(let (id, files)):
                self.current = id
                self.uploads.begin(UploadJob(id: id, title: name, files: files))
            }
        }
    }

    func retry() {
        guard sending?.notStaged != true else { return chooseAgain() }
        guard current != nil, sending?.failure != nil else { return }
        sending?.failure = nil
        Task {
            if needsSignIn { await AppModel.shared.handleUnauthorized() }
            uploads.retry()
        }
    }

    func cancel() {
        stop()
        sending = nil
        next()
    }

    /// The copy-in failed: off the list, and Files again to pick something else.
    func chooseAgain() {
        cancel()
        picking = true
    }

    /// The next pick waiting, if any.
    private func next() {
        guard sending == nil, !queue.isEmpty else { return }
        let urls = queue.removeFirst()
        add(urls)
        sending?.queued = queue.count
    }

    private func stop() {
        staging?.cancel()
        staging = nil
        letGo()
        if let current {
            stopped.insert(current)
            abandon(uploads.cancel())
        }
        current = nil
    }

    /// For demo screenshots.
    func show(_ state: Sending?) { sending = state }

    private func changed(_ job: UploadJob, progress: Double, finished: Bool) {
        // A saved upload picked up at launch is adopted; otherwise only the one this row started.
        guard !stopped.contains(job.id), current.map({ $0 == job.id }) ?? (staging == nil) else { return }
        current = finished ? nil : job.id
        needsSignIn = job.needsSignIn
        // Once the server has a session the phone holds every file's request: the app can go.
        if finished || job.session != nil || job.failure != nil { letGo() }
        if finished {
            Haptics.success()
            sending = nil
            Task { await AppModel.shared.downloads.refresh() }
            next()
            return
        }
        sending = Sending(name: job.title, progress: progress, failure: job.failure, queued: queue.count)
    }

    private func holdOn() {
        guard handingOver == .invalid else { return }
        handingOver = UIApplication.shared.beginBackgroundTask(withName: "Add music") {
            // Out of time: the copy carries on when the app is back. Ended here and now, or the
            // phone closes the app.
            MainActor.assumeIsolated { AddMusicModel.shared.letGo() }
        }
    }

    private func letGo() {
        guard handingOver != .invalid else { return }
        UIApplication.shared.endBackgroundTask(handingOver)
        handingOver = .invalid
    }

    /// Leave nothing half-sent on the server. Best effort: it forgets idle uploads anyway.
    private func abandon(_ session: String?) {
        guard let session else { return }
        Task {
            _ = try? await AppModel.shared.api { api in
                try await api.call("DELETE", "/uploads/sessions/\(session.pathEscaped)")
            }
        }
    }

    private static func name(for urls: [URL]) -> String {
        if urls.count == 1 { return urls[0].deletingPathExtension().lastPathComponent }
        let folders = Set(urls.map { $0.deletingLastPathComponent().lastPathComponent })
        return folders.count == 1 ? folders.first! : "\(urls.count) files"
    }

    /// Copy what was picked into this app's own folder, so the upload can take as long as it needs
    /// (and carry on after the app closes) without holding on to another app's files. Files in
    /// iCloud are downloaded first.
    nonisolated private static func stage(_ urls: [URL], store: UploadStore) -> Result<(String, [UploadJob.File]), StageFailure> {
        let fm = FileManager.default
        guard let made = try? store.makeFolder() else { return .failure(StageFailure(message: "Couldn't read those files.")) }
        let (id, folder) = made
        do {
            var copies: [URL] = []
            for url in urls {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                for (file, name) in files(in: url) where keeps(name) {
                    let target = unique(folder.appending(path: (name as NSString).lastPathComponent), taken: copies)
                    var failure: NSError?
                    var copyError: (any Error)?
                    NSFileCoordinator().coordinate(readingItemAt: file, options: .withoutChanges, error: &failure) { readable in
                        do { try fm.copyItem(at: readable, to: target) } catch { copyError = error }
                    }
                    if let error = failure ?? copyError { throw error }
                    copies.append(target)
                }
                // Files shared with "Open in delune" land in our inbox; they've been copied now.
                if url.path.contains("/Documents/Inbox/") { try? fm.removeItem(at: url) }
            }
            guard !copies.isEmpty else {
                try? fm.removeItem(at: folder)
                return .failure(StageFailure(message: "Only lossless music can be added."))
            }
            let files = try copies.map { url in
                UploadJob.File(name: url.lastPathComponent,
                               size: Int64(try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0))
            }
            return .success((id, files))
        } catch {
            try? fm.removeItem(at: folder)
            return .failure(StageFailure(message: "Couldn't read those files."))
        }
    }

    struct StageFailure: Error { var message: String }

    /// The file itself, or every file in a folder (and its folders), with their names.
    nonisolated private static func files(in url: URL) -> [(URL, String)] {
        let isFolder = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
        guard isFolder else { return [(url, url.lastPathComponent)] }
        let walk = FileManager.default.enumerator(
            at: url, includingPropertiesForKeys: [.isRegularFileKey], options: [.skipsHiddenFiles, .skipsPackageDescendants])
        var found: [(URL, String)] = []
        while let next = walk?.nextObject() as? URL {
            if (try? next.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
                found.append((next, next.lastPathComponent))
            }
        }
        return found.sorted { $0.0.path.localizedStandardCompare($1.0.path) == .orderedAscending }
    }

    /// Two discs' "01 Intro.flac" both go up: the second becomes "01 Intro 2.flac".
    nonisolated private static func unique(_ url: URL, taken: [URL]) -> URL {
        let names = Set(taken.map { $0.lastPathComponent.lowercased() })
        guard names.contains(url.lastPathComponent.lowercased()) else { return url }
        let stem = url.deletingPathExtension().lastPathComponent, ext = url.pathExtension
        var n = 2
        while true {
            let candidate = url.deletingLastPathComponent().appending(path: ext.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(ext)")
            if !names.contains(candidate.lastPathComponent.lowercased()) { return candidate }
            n += 1
        }
    }
}

/// The upload on its way, as a row above the downloads: a ring over the cover while it goes up,
/// and what went wrong with a way to try again.
struct AddMusicRow: View {
    let sending: AddMusicModel.Sending
    private var model: AddMusicModel { .shared }

    /// "Sending", "Sending, 2 next".
    private var status: String {
        let state = sending.progress > 0 ? "Sending" : "Getting ready"
        return sending.queued > 0 ? "\(state), \(sending.queued) next" : state
    }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            CoverArt.album(nil, artist: nil, album: sending.name, size: CoverSize.row,
                           progress: sending.failure == nil ? sending.progress : nil)
                .opacity(sending.failure == nil ? 1 : 0.55)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(sending.name)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                if let failure = sending.failure {
                    StatusLine(text: failure, systemImage: "exclamationmark.circle", color: .danger, lineLimit: 2, role: .detail)
                } else {
                    StatusLine(text: status, systemImage: nil, color: .inkSecondary,
                               spinning: sending.progress == 0, role: .detail)
                }
            }
            Spacer(minLength: Spacing.xs)
            if sending.failure != nil {
                // Nothing went up when the files couldn't be copied in: pick again, or let it go.
                Button(sending.notStaged ? "Choose again" : "Try again") { model.retry() }
                    .font(.plex(.detail, weight: .semibold))
                    .buttonStyle(.glass)
                    .tint(.brand)
                    .controlSize(.small)
                Button { model.cancel() } label: {
                    Image(systemName: "xmark")
                        .font(.glyph(.footnote, weight: .semibold))
                        .foregroundStyle(.inkSecondary)
                        .frame(width: 28, height: 28)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss")
            } else {
                Text("\(Int((sending.progress * 100).rounded()))%")
                    .font(.plex(.detail, weight: .medium))
                    .monospacedDigit()
                    .foregroundStyle(.ink)
            }
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button(role: .destructive) { model.cancel() } label: {
                Label("Stop", systemImage: "xmark")
            }
        }
        .contextMenu {
            Button(role: .destructive) { model.cancel() } label: { Label("Stop", systemImage: "xmark") }
        }
    }
}
