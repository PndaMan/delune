import SwiftUI

/// A pick's album page in Apple Music's order: the cover centred and big, title, the artist in the
/// accent, one line of facts, Get best copy, the albums it's similar to, then the songs. Not for me
/// dims the page and offers Undo, then goes back to Explore by itself.
struct PickView: View {
    let pickID: String

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var detail: PickDetail?
    @State private var failure: APIError?
    @State private var leaving: Task<Void, Never>?

    private var model: ExploreModel { ExploreModel.shared }
    private var pick: Pick? { model.pick(pickID) ?? detail?.pick }
    private var notForMe: Bool { model.dismissed.contains(pickID) }

    var body: some View {
        ScrollView {
            if let pick {
                VStack(spacing: 0) {
                    header(pick)
                        .opacity(notForMe ? 0.25 : 1)
                        .scaleEffect(notForMe ? 0.96 : 1)
                    songs(pick)
                        .opacity(notForMe ? 0.25 : 1)
                }
                .padding(.bottom, 96)
                .animation(.smooth(duration: 0.35), value: notForMe)
            } else if let failure {
                ErrorState(failure) { Task { await load() } }
                    .padding(.top, Spacing.section)
            } else {
                LoadingState().frame(maxWidth: .infinity).padding(.top, Spacing.section)
            }
        }
        .background { AlbumGlow(cover: pick?.cover, artist: pick?.artist, album: pick?.album) }
        .nightSky()
        .detailPage(pick?.album ?? "")
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if notForMe, let pick {
                undoBar(pick)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.smooth, value: notForMe)
        .toolbar {
            // A new release isn't a suggestion: nothing to say no to.
            if let pick, !notForMe, !pick.id.hasPrefix("release:") {
                ToolbarItem(placement: .topBarTrailing) {
                    MoreMenu {
                        Button {
                            Task { await model.dismiss(pick) }
                            leaveSoon()
                        } label: {
                            Label("Not for me", systemImage: "hand.thumbsdown")
                        }
                    }
                }
            }
        }
        .task { await load() }
        .task {
            guard DemoMode.screen == .pickDismissed, !notForMe, let pick else { return }
            try? await Task.sleep(for: .milliseconds(900))
            await model.dismiss(pick)
        }
        .onDisappear { leaving?.cancel() }
    }

    private func load() async {
        failure = nil
        do {
            detail = try await app.api { [pickID] in try await $0.pick(pickID) }
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            // The header still shows from Explore; only a page with nothing in it says why.
            if model.pick(pickID) == nil { failure = failed }
        }
    }

    // MARK: Header

    private func header(_ pick: Pick) -> some View {
        VStack(spacing: 0) {
            CoverArt.album(pick.cover, artist: pick.artist, album: pick.album, size: 250, cornerRadius: Radius.xl,
                           state: app.coverState(artist: pick.artist, album: pick.album))
                .shadow(color: .black.opacity(0.5), radius: 26, y: 18)
                .padding(.top, Spacing.xs)
            Text(pick.album)
                .font(.plex(size: 26, weight: .bold, relativeTo: .title))
                .tracking(-0.4)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
                .lineLimit(3)
                .padding(.top, Spacing.l)
            NavigationLink(value: SearchRoute.artist(pick.artist)) {
                Text(pick.artist)
                    .font(.plex(size: 19, weight: .regular, relativeTo: .title3))
                    .foregroundStyle(.brand)
                    .lineLimit(1)
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
            // One line of facts, as on an Apple Music album: year, songs, length.
            if let facts = facts(pick) {
                Text(facts)
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .multilineTextAlignment(.center)
                    .padding(.top, 4)
            }
            HStack(spacing: Spacing.s) {
                PickButton(pick: pick).fixedSize()
            }
            .padding(.top, Spacing.l)
            let seeds = model.seeds(for: pick)
            if !pick.because.isEmpty {
                SimilarTo(titles: pick.because, seeds: seeds)
                    .padding(.top, Spacing.l)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
    }

    /// "1988, 6 songs, 41 min", from the songs once they've loaded, else from the pick.
    private func facts(_ pick: Pick) -> String? {
        let songs = detail?.songs ?? []
        let count = songs.isEmpty ? pick.tracks : songs.count
        let seconds = songs.isEmpty ? pick.durationSecs : songs.compactMap(\.durationSecs).reduce(0, +)
        let parts = [pick.year.map { String($0) }, count.map { Format.plural($0, "song") },
                     seconds.flatMap { $0 > 0 ? Format.runtime(Double($0)) : nil }].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    // MARK: Songs

    @ViewBuilder
    private func songs(_ pick: Pick) -> some View {
        let songs = detail?.songs ?? []
        VStack(spacing: 0) {
            Rectangle().fill(.hairline).frame(height: 1).padding(.leading, Spacing.page).padding(.top, Spacing.xl)
            ForEach(Array(songs.enumerated()), id: \.offset) { index, song in
                HStack(spacing: Spacing.s) {
                    Text("\(index + 1)")
                        .font(.plex(size: 15, weight: .regular, relativeTo: .body))
                        .monospacedDigit()
                        .foregroundStyle(.inkTertiary)
                        .frame(width: 22, alignment: .leading)
                    Text(song.title)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    Spacer(minLength: Spacing.xs)
                    Text(Format.trackTime(song.durationSecs.map { Double($0) }))
                        .font(.plex(.detail))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                }
                .padding(.vertical, 13)
                .padding(.horizontal, Spacing.page)
                .overlay(alignment: .bottom) {
                    Rectangle().fill(.hairline).frame(height: 1).padding(.leading, Spacing.page + 22 + Spacing.s)
                }
            }
        }
    }

    // MARK: Not for me

    private func undoBar(_ pick: Pick) -> some View {
        HStack(spacing: Spacing.s) {
            CoverArt.album(pick.cover, artist: pick.artist, album: pick.album, size: 40, cornerRadius: Radius.md)
            Text("Fewer like this")
                .font(.plex(size: 15, weight: .medium, relativeTo: .subheadline))
                .foregroundStyle(.ink)
            Spacer(minLength: Spacing.xs)
            Button("Undo") {
                leaving?.cancel()
                Task { await model.undismiss(pick) }
            }
            .font(.plex(size: 14, weight: .semibold, relativeTo: .subheadline))
            .buttonStyle(.glass)
        }
        .padding(.leading, Spacing.s)
        .padding(.trailing, Spacing.xs)
        .padding(.vertical, 10)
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

/// "Like" and the albums of yours a pick came from, each with its cover.
private struct SimilarTo: View {
    let titles: [String]
    let seeds: [Seed]

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("Like")
                .foregroundStyle(.inkSecondary)
            ForEach(Array(titles.prefix(2)), id: \.self) { title in
                HStack(spacing: 6) {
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
        .font(.plex(.detail))
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }
}
