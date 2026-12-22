import Observation
import SwiftUI

// Profile › Library › Never played: albums nobody has played, biggest first (web:
// unplayed-panel.tsx). Remove asks once, then the row leaves at once and the album goes to the
// library's trash; Undo puts it back. People who may delete see everyone's, others their own.

// MARK: - Model

@MainActor
@Observable
final class UnplayedModel {
    /// nil until the first answer.
    private(set) var albums: [UnplayedAlbum]?
    var error: String?
    /// The last album removed here, while Undo is offered.
    private(set) var undoable: Removed?
    var server = ServerRoute.app

    struct Removed: Equatable, Sendable {
        let album: UnplayedAlbum
        let batch: String
    }

    var freed: Int64 { albums?.reduce(0) { $0 + $1.bytes } ?? 0 }

    func load() async {
        do {
            let found = try await server.api { try await $0.unplayedAlbums() }
            albums = found.albums.filter { Removals.shared.keeps($0.id) }
            error = nil
        } catch {
            if albums == nil { self.error = APIError.message(error) }
        }
    }

    /// Takes the row out at once and moves the album to the trash; puts it back with the reason
    /// if the server says no.
    func remove(_ album: UnplayedAlbum) async {
        let before = albums
        var batch: String?
        await Removals.shared.run(
            "Couldn't remove", id: album.id,
            take: { albums?.removeAll { $0.id == album.id } },
            putBack: { albums = before }
        ) {
            batch = try await server.api { try await $0.removeUnplayed(album.id) }.batch
        }
        if let batch { undoable = Removed(album: album, batch: batch) }
    }

    /// Puts the last removed album back: the row returns at once, and leaves again with the reason
    /// if that fails.
    @discardableResult
    func undo() -> Task<Result<TrashRestored, APIError>, Never>? {
        guard let removed = undoable else { return nil }
        undoable = nil
        let server = server
        return Starts.shared.run(
            removed.batch,
            show: { insert(removed.album) },
            { try await server.api { try await $0.undoUnplayed(removed.batch) } },
            failed: { [weak self] _ in self?.albums?.removeAll { $0.id == removed.album.id } }
        )
    }

    /// Why the last Undo didn't go.
    func undoFailure(_ batch: String) -> String? { Starts.shared.reason(batch) }

    func dismissUndo() { undoable = nil }

    private func insert(_ album: UnplayedAlbum) {
        guard var list = albums, !list.contains(where: { $0.id == album.id }) else { return }
        list.append(album)
        list.sort { $0.bytes != $1.bytes ? $0.bytes > $1.bytes : $0.folder < $1.folder }
        albums = list
    }
}

// MARK: - Screen

struct UnplayedSettings: View {
    @State private var model = UnplayedModel()
    @State private var confirm: UnplayedAlbum?
    @State private var lastBatch: String?

    var body: some View {
        SettingsPage("Never played") {
            SettingsLoad(value: model.albums, error: model.error, retry: { Task { await model.load() } }) { albums in
                if albums.isEmpty {
                    EmptyState("Everything gets played", illumination: 0.1).titleRow()
                } else {
                    Text(Format.bytes(model.freed))
                        .font(.plex(.display))
                        .monospacedDigit()
                        .foregroundStyle(.ink)
                        .padding(.vertical, Spacing.xs)
                        .titleRow()
                    ForEach(albums) { album in
                        row(album).flatListRow()
                    }
                }
            }
        }
        .refreshable { await model.load() }
        .task { await model.load() }
        .safeAreaInset(edge: .bottom) { undoBar }
        .confirmationDialog(
            confirm.map { "Move \($0.album) to the trash?" } ?? "",
            isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }),
            titleVisibility: .visible, presenting: confirm
        ) { album in
            Button("Remove", role: .destructive) { Task { await model.remove(album) } }
        }
        .removalFailureAlert()
    }

    private func row(_ album: UnplayedAlbum) -> some View {
        AlbumLink(row: album) {
            HStack(spacing: Spacing.s) {
                CoverArt.album(album.cover, artist: album.artist, album: album.album, size: 52)
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(album.album).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                    Text(album.added.map { "\(album.artist), added \($0)" } ?? album.artist)
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: Spacing.xs)
                Text(Format.bytes(album.bytes)).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
            }
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button("Remove", role: .destructive) { confirm = album }
        }
        .contextMenu {
            Button("Remove", systemImage: "trash", role: .destructive) { confirm = album }
        }
    }

    @ViewBuilder
    private var undoBar: some View {
        if let removed = model.undoable {
            bar("Moved \(removed.album.album) to the trash") {
                Button("Undo") {
                    lastBatch = removed.batch
                    model.undo()
                }
                .font(.plex(.bodyMedium))
                .buttonStyle(.glass)
            }
            .task(id: removed.batch) {
                try? await Task.sleep(for: .seconds(6))
                if model.undoable == removed { model.dismissUndo() }
            }
        } else if let batch = lastBatch, let reason = model.undoFailure(batch) {
            bar(reason, failed: true) {
                Button("OK") { lastBatch = nil }.font(.plex(.bodyMedium)).buttonStyle(.glass)
            }
        }
    }

    private func bar(_ message: String, failed: Bool = false, @ViewBuilder action: () -> some View) -> some View {
        HStack(spacing: Spacing.s) {
            Text(message)
                .font(.plex(.detail))
                .foregroundStyle(failed ? Color.danger : Color.ink)
                .lineLimit(2)
            Spacer(minLength: Spacing.xs)
            action()
        }
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, Spacing.s)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, Spacing.m)
        .padding(.bottom, Spacing.xs)
        .transition(.move(edge: .bottom).combined(with: .opacity))
    }
}

extension UnplayedAlbum {
    /// "Mar 2026".
    var added: String? {
        addedAt.map { Date(timeIntervalSince1970: TimeInterval($0)).formatted(.dateTime.month(.abbreviated).year()) }
    }
}
