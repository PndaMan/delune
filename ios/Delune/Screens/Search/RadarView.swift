import SwiftUI

/// New and upcoming releases from the artists you follow (spec C5).
struct RadarView: View {
    @Environment(AppModel.self) private var app
    @State private var releases: [RadarRelease]?
    @State private var problem: String?

    private let columns = [GridItem(.flexible(), spacing: Spacing.m, alignment: .top),
                           GridItem(.flexible(), spacing: Spacing.m, alignment: .top)]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageTitle("New releases")
                    .padding(.horizontal, Spacing.page)
                if let problem {
                    ErrorState(problem) { Task { await load() } }
                } else if let releases {
                    if releases.isEmpty {
                        EmptyState("Nothing new yet", illumination: 0.3, actionTitle: "Follow an artist") {
                            Router.shared.go(.wishlist)
                        }
                    } else {
                        ForEach(groups(releases), id: \.title) { group in
                            Text(group.title)
                                .plexStyle(.section)
                                .foregroundStyle(.ink)
                                .accessibilityAddTraits(.isHeader)
                                .padding(.horizontal, Spacing.page)
                                .padding(.top, Spacing.xl)
                                .padding(.bottom, Spacing.m)
                            LazyVGrid(columns: columns, spacing: Spacing.xl) {
                                ForEach(group.releases) { release in
                                    RadarCard(release: release)
                                }
                            }
                            .padding(.horizontal, Spacing.page)
                        }
                    }
                } else {
                    LoadingState()
                }
            }
            .padding(.bottom, 64)
        }
        .nightSky()
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await load() }
        .task { await load() }
        .onTopic(["follows"]) { await load() }
    }

    private func load() async {
        do {
            let found = try await app.api { try await $0.radar() }
            withAnimation(.smooth) {
                releases = found
                problem = nil
            }
        } catch {
            // A pull-to-refresh that fails keeps what's already on screen.
            if APIError.from(error).isCancelled || releases != nil { return }
            problem = APIError.message(error)
        }
    }

    struct ReleaseGroup: Sendable {
        var title: String
        var releases: [RadarRelease]
    }

    /// Coming soon, this week, this month, earlier; newest first within each, soonest first for upcoming.
    nonisolated static func grouped(_ releases: [RadarRelease], now: Date = Date()) -> [ReleaseGroup] {
        var soon: [RadarRelease] = [], week: [RadarRelease] = [], month: [RadarRelease] = [], earlier: [RadarRelease] = []
        for release in releases {
            let days = SearchFormat.daysUntil(release.releaseDate, now: now)
            if release.upcoming || days > 0 {
                soon.append(release)
            } else if days > -7 {
                week.append(release)
            } else if days > -31 {
                month.append(release)
            } else {
                earlier.append(release)
            }
        }
        soon.sort { $0.releaseDate < $1.releaseDate }
        let newest: (RadarRelease, RadarRelease) -> Bool = { $0.releaseDate > $1.releaseDate }
        return [ReleaseGroup(title: "Coming soon", releases: soon), ReleaseGroup(title: "This week", releases: week.sorted(by: newest)),
                ReleaseGroup(title: "This month", releases: month.sorted(by: newest)),
                ReleaseGroup(title: "Earlier", releases: earlier.sorted(by: newest))]
            .filter { !$0.releases.isEmpty }
    }

    private func groups(_ releases: [RadarRelease]) -> [ReleaseGroup] { Self.grouped(releases) }
}
