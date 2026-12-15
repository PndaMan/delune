import SwiftUI

/// Search before anything is typed: tonight's moon, then what's happening (placeholder for the
/// full home feed, spec A1 and A2).
struct SearchHome: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var recent: [RecentAlbum] = []
    @State private var radar: [RadarRelease] = []

    private let phase = MoonPhase.tonight

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                if !app.downloads.readyForReview.isEmpty { reviewRow }
                onTheWay
                shelf("New from artists you follow", items: radar.map { ($0.cover, $0.title, $0.artist) })
                shelf("Recently added", items: recent.map { ($0.cover, $0.title, $0.artist ?? "") })
            }
            .padding(.bottom, Spacing.section)
        }
        .task {
            recent = (try? await app.api { try await $0.recentlyAdded() }) ?? []
            radar = (try? await app.api { try await $0.radar() }) ?? []
        }
    }

    private var hero: some View {
        VStack(spacing: Spacing.m) {
            MoonView(illumination: phase.illumination, waxing: phase.waxing, size: 132, glow: true)
                .padding(.top, Spacing.xl)
            Text("\(phase.name), \(Int((phase.illumination * 100).rounded()))% lit")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
            Text("Find something\nto listen to")
                .plexStyle(.title)
                .multilineTextAlignment(.center)
                .foregroundStyle(.ink)
        }
        .frame(maxWidth: .infinity)
        .padding(.bottom, Spacing.l)
    }

    private var reviewRow: some View {
        let ready = app.downloads.readyForReview
        return Button { router.go(.tab(.review)) } label: {
            FlatRow(
                ready.count == 1 ? "1 album to review" : "\(ready.count) albums to review",
                detail: ready.compactMap(\.parent).joined(separator: ", ")
            ) {
                ZStack {
                    ForEach(Array(ready.prefix(3).enumerated().reversed()), id: \.offset) { index, job in
                        CoverArt.folder(artist: job.parent, album: job.title, size: 44)
                            .offset(x: CGFloat(index) * 8)
                    }
                }
                .frame(width: 60, alignment: .leading)
            }
        }
        .buttonStyle(.plain)
        .padding(.horizontal, Spacing.page)
    }

    @ViewBuilder
    private var onTheWay: some View {
        let running = app.downloads.active.filter(\.isRunning)
        if !running.isEmpty {
            SectionHeader("On the way", actionTitle: "All downloads") { router.go(.tab(.downloads)) }
                .padding(.horizontal, Spacing.page)
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: Spacing.m) {
                    ForEach(running) { job in
                        VStack(alignment: .leading, spacing: 6) {
                            CoverArt.folder(artist: job.parent, album: job.title, size: CoverSize.shelf, progress: job.progress)
                            Text(Format.albumName(job.title)).font(.plex(.rowTitle)).lineLimit(1)
                            Text(JobDescription.describe(job)).font(.plex(.footnote)).foregroundStyle(.inkSecondary).lineLimit(1)
                        }
                        .frame(width: CoverSize.shelf)
                    }
                }
                .padding(.horizontal, Spacing.page)
            }
            .scrollIndicators(.hidden)
        }
    }

    @ViewBuilder
    private func shelf(_ title: String, items: [(String?, String, String)]) -> some View {
        if !items.isEmpty {
            SectionHeader(title).padding(.horizontal, Spacing.page)
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: Spacing.m) {
                    ForEach(items.indices, id: \.self) { i in
                        VStack(alignment: .leading, spacing: 6) {
                            CoverArt(items[i].0, size: CoverSize.shelf)
                            Text(items[i].1).font(.plex(.rowTitle)).lineLimit(1)
                            Text(items[i].2).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                        }
                        .frame(width: CoverSize.shelf)
                    }
                }
                .padding(.horizontal, Spacing.page)
            }
            .scrollIndicators(.hidden)
        }
    }
}

#Preview {
    NavigationStack {
        SearchHome().nightSky().deluneTopBar("Search")
    }
    .environment(AppModel.shared)
    .environment(Router.shared)
}
