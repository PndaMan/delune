import SwiftUI

// Profile › Library › Never played: albums nobody has played, biggest first (web:
// unplayed-panel.tsx). Remove doesn't ask: the row leaves at once and the album goes to the
// library's trash; Undo puts it back. People who may delete see everyone's, others their own.

struct UnplayedSettings: View {
    @State private var model = UnplayedModel()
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
        .task { await model.load() }
        .safeAreaInset(edge: .bottom) { undoBar }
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
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button("Remove", systemImage: "trash", role: .destructive) { Task { await model.remove(album) } }
        }
        .contextMenu {
            Button("Remove", systemImage: "trash", role: .destructive) { Task { await model.remove(album) } }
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
