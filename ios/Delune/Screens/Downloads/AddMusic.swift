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
    static let shared = AddMusicModel()

    struct Sending: Equatable {
        var name: String
        var progress: Double = 0
        var failure: String? = nil
    }

    private(set) var sending: Sending?

    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var staged: (folder: URL, files: [UploadSource])?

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

    /// Send what was picked or shared. Folders are walked for the music in them.
    func add(_ urls: [URL]) {
        guard sending == nil || sending?.failure != nil, !urls.isEmpty else { return }
        discardStaged()
        sending = Sending(name: Self.name(for: urls))
        Haptics.light()
        task = Task { [weak self] in
            let copied = await Task.detached(priority: .userInitiated) { Self.stage(urls) }.value
            guard let self else { return }
            switch copied {
            case .failure(let failure):
                self.sending?.failure = failure.message
            case .success(let staged):
                self.staged = staged
                await self.upload()
            }
        }
    }

    func retry() {
        guard staged != nil, sending?.failure != nil else { return }
        sending?.failure = nil
        sending?.progress = 0
        task = Task { await upload() }
    }

    func cancel() {
        task?.cancel()
        task = nil
        sending = nil
        discardStaged()
    }

    /// For demo screenshots.
    func show(_ state: Sending?) { sending = state }

    private func upload() async {
        guard let files = staged?.files else { return }
        let background = UIApplication.shared.beginBackgroundTask(withName: "Add music")
        defer { UIApplication.shared.endBackgroundTask(background) }
        do {
            _ = try await AppModel.shared.api { api in
                try await Uploader(api: api).send(files) { share in
                    Task { @MainActor in AddMusicModel.shared.moved(to: share) }
                }
            }
            Haptics.success()
            sending = nil
            discardStaged()
            await AppModel.shared.downloads.refresh()
        } catch let failure as Uploader.Failure {
            sending?.failure = failure.localizedDescription
        } catch {
            if Task.isCancelled || APIError.from(error) == .cancelled { return }
            sending?.failure = APIError.message(error)
        }
    }

    private func moved(to share: Double) {
        guard sending?.failure == nil else { return }
        sending?.progress = max(sending?.progress ?? 0, share)
    }

    private func discardStaged() {
        if let folder = staged?.folder { try? FileManager.default.removeItem(at: folder) }
        staged = nil
    }

    private static func name(for urls: [URL]) -> String {
        if urls.count == 1 { return urls[0].deletingPathExtension().lastPathComponent }
        let folders = Set(urls.map { $0.deletingLastPathComponent().lastPathComponent })
        return folders.count == 1 ? folders.first! : "\(urls.count) files"
    }

    /// Copy what was picked into this app's own temporary folder, so the upload can take as long
    /// as it needs (and be retried) without holding on to another app's files. Files in iCloud are
    /// downloaded first.
    nonisolated private static func stage(_ urls: [URL]) -> Result<(folder: URL, files: [UploadSource]), StageFailure> {
        let fm = FileManager.default
        let folder = fm.temporaryDirectory.appending(path: "add-music-\(UUID().uuidString)", directoryHint: .isDirectory)
        do {
            try fm.createDirectory(at: folder, withIntermediateDirectories: true)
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
            let sources = try copies.map { try UploadSource.file($0) }
            return .success((folder, sources))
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

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            CoverArt.album(nil, artist: nil, album: sending.name, size: 64,
                           progress: sending.failure == nil ? sending.progress : nil)
                .opacity(sending.failure == nil ? 1 : 0.55)
            VStack(alignment: .leading, spacing: 3) {
                Text(sending.name)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                if let failure = sending.failure {
                    StatusLine(text: failure, systemImage: "exclamationmark.circle", color: .danger)
                } else {
                    StatusLine(text: sending.progress > 0 ? "Sending" : "Getting ready", systemImage: nil, color: .inkSecondary,
                               spinning: sending.progress == 0)
                }
            }
            Spacer(minLength: Spacing.xs)
            if sending.failure != nil {
                Button("Try again") { model.retry() }
                    .font(.plex(size: 14, weight: .semibold, relativeTo: .subheadline))
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                    .controlSize(.small)
            } else {
                Text("\(Int((sending.progress * 100).rounded()))%")
                    .font(.plex(size: 15, weight: .medium, relativeTo: .subheadline))
                    .monospacedDigit()
                    .foregroundStyle(.ink)
            }
        }
        .padding(.vertical, 10)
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
