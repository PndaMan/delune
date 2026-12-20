import SwiftUI

/// Songs whose rating in the file and in Navidrome disagree. Each row has both, as buttons named
/// by where the rating lives: the one tapped wins everywhere and the row goes.
struct DiaryConflictsView: View {
    @Environment(AppModel.self) private var app
    @State private var conflicts: [RatingConflict]?
    @State private var failure: String?

    var body: some View {
        List {
            PageTitle("Conflicts").titleRow()
            if let conflicts {
                if conflicts.isEmpty {
                    EmptyState("All settled", illumination: 1).titleRow()
                } else {
                    ForEach(conflicts) { conflict in
                        ConflictRow(conflict: conflict) { side in resolve(conflict, keep: side) }
                            .flatListRow()
                            .transition(.opacity.combined(with: .move(edge: .leading)))
                    }
                }
            } else if let failure {
                ErrorState(failure) { Task { await load() } }.titleRow()
            } else {
                LoadingState().titleRow()
            }
            Color.clear.frame(height: Spacing.xxl).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Conflicts")
        .task { await load() }
    }

    private func load() async {
        failure = nil
        do {
            let fresh = try await app.api { try await $0.ratingConflicts() }
            withAnimation(.smooth) { conflicts = fresh }
            DiaryModel.shared.conflicts(fresh.count)
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            if conflicts == nil { failure = failed.localizedDescription }
        }
    }

    private func resolve(_ conflict: RatingConflict, keep side: RatingSide) {
        guard let index = conflicts?.firstIndex(of: conflict) else { return }
        withAnimation(.smooth) { _ = conflicts?.remove(at: index) }
        Haptics.light()
        Task {
            do {
                try await app.api { try await $0.resolveConflict(conflict.id, keep: side) }
                DiaryModel.shared.conflictResolved()
            } catch {
                let failed = APIError.from(error)
                if failed.isCancelled { return }
                if case .server(409, _, _) = failed {
                    // It changed meanwhile: show what's true now.
                    await load()
                    return
                }
                Haptics.error()
                withAnimation(.smooth) {
                    conflicts?.insert(conflict, at: min(index, conflicts?.count ?? 0))
                }
            }
        }
    }
}

/// A song with its two ratings as two buttons side by side.
private struct ConflictRow: View {
    let conflict: RatingConflict
    var keep: (RatingSide) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            HStack(spacing: Spacing.s) {
                CoverArt.album(conflict.cover, artist: conflict.artist, album: conflict.album ?? conflict.title,
                               size: CoverSize.small)
                VStack(alignment: .leading, spacing: 2) {
                    Text(conflict.title)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    if let artist = conflict.artist {
                        Text(artist)
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
            }
            HStack(spacing: Spacing.xs) {
                choice("Navidrome", spoken: "Keep Navidrome's", stars: conflict.navidrome) { keep(.navidrome) }
                choice("File", spoken: "Keep the file's", stars: conflict.file) { keep(.file) }
            }
        }
        .padding(.vertical, Spacing.s)
    }

    private func choice(_ title: String, spoken: String, stars: Int, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 5) {
                Text(title)
                    .font(.plex(size: 14, weight: .semibold, relativeTo: .subheadline))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                Stars(value: stars, size: 12)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 4)
        }
        .buttonStyle(.glass)
        .accessibilityLabel("\(spoken), \(stars == 1 ? "1 star" : "\(stars) stars")")
    }
}
