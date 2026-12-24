import SwiftUI

/// A pick from a link (`/explore/picks/{id}`): found in Explore, or asked of the server, then shown
/// as the album page. Inside Explore a pick's card carries the pick itself (`ExploreRoute.pick`).
struct PickLinkView: View {
    let pickID: String

    @Environment(AppModel.self) private var app
    @State private var fetched: Pick?
    @State private var failure: APIError?

    private var pick: Pick? { ExploreModel.shared.pick(pickID) ?? fetched }

    var body: some View {
        if let pick {
            AlbumView(album: pick.albumHit, pick: pick)
        } else {
            ScrollView {
                if let failure {
                    ErrorState(failure, retry: retry)
                        .padding(.top, Spacing.section)
                } else {
                    LoadingState().frame(maxWidth: .infinity).padding(.top, Spacing.section)
                }
            }
            .nightSky()
            .detailPage("")
            .task { await load() }
        }
    }

    /// Try again, only when asking again could help. (A computed closure: a ternary inside the
    /// view builder trips the type checker.)
    private var retry: (() -> Void)? {
        guard let failure, failure.isTransient else { return nil }
        return { Task { await load() } }
    }

    private func load() async {
        failure = nil
        do {
            fetched = try await app.api { [pickID] in try await $0.pick(pickID) }.pick
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled { failure = failed }
        }
    }
}

/// "Similar to:" and the albums of yours a pick came from, each with its cover.
struct SimilarTo: View {
    let titles: [String]
    let seeds: [Seed]

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("Similar to:")
                .foregroundStyle(.inkSecondary)
            ForEach(Array(titles.prefix(2)), id: \.self) { title in
                HStack(spacing: Spacing.xs) {
                    if let seed = seeds.first(where: { $0.album.caseInsensitiveCompare(title) == .orderedSame }) {
                        CoverArt.album(seed.cover, artist: seed.artist, album: seed.album, size: 24, cornerRadius: 5)
                    }
                    Text(title)
                        .fontWeight(.semibold)
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                }
            }
        }
        .font(.plex(.footnote))
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

extension View {
    /// Not for me on a pick's album page: the Undo bar at the bottom, then back to Explore after a
    /// moment unless Undo comes first.
    func notForMe(_ pick: Pick?) -> some View { modifier(NotForMeHost(pick: pick)) }
}

private struct NotForMeHost: ViewModifier {
    let pick: Pick?

    @Environment(\.dismiss) private var dismiss
    @State private var leaving: Task<Void, Never>?

    private var model: ExploreModel { ExploreModel.shared }
    private var notForMe: Bool { pick.map { model.dismissed.contains($0.id) } ?? false }

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if notForMe, let pick {
                    undoBar(pick)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.smooth, value: notForMe)
            .onChange(of: notForMe) { _, now in
                if now { leaveSoon() } else { leaving?.cancel() }
            }
            .task {
                guard DemoMode.screen == .pickDismissed, !notForMe, let pick else { return }
                try? await Task.sleep(for: .milliseconds(900))
                await model.dismiss(pick)
            }
            .onDisappear { leaving?.cancel() }
    }

    private func undoBar(_ pick: Pick) -> some View {
        HStack(spacing: Spacing.s) {
            CoverArt.album(pick.cover, artist: pick.artist, album: pick.album, size: 40, cornerRadius: Radius.md)
            Text("Fewer like this")
                .font(.plex(.bodyMedium))
                .foregroundStyle(.ink)
            Spacer(minLength: Spacing.xs)
            Button("Undo") {
                leaving?.cancel()
                Task { await model.undismiss(pick) }
            }
            .font(.plex(.detail, weight: .semibold))
            .buttonStyle(.glass)
        }
        .padding(.leading, Spacing.s)
        .padding(.trailing, Spacing.xs)
        .padding(.vertical, Spacing.s)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
        .padding(.horizontal, Spacing.m)
        .padding(.bottom, Spacing.xs)
    }

    /// Back to Explore after a moment, unless Undo comes first.
    private func leaveSoon() {
        leaving?.cancel()
        guard DemoMode.screen != .pickDismissed else { return }
        leaving = Task {
            try? await Task.sleep(for: .seconds(3.5))
            guard !Task.isCancelled, notForMe else { return }
            dismiss()
        }
    }
}
