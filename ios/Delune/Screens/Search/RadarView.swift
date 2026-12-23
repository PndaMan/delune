import SwiftUI

/// New and upcoming releases from the artists you follow (spec C5): out now as a grid, coming soon
/// as a shelf under the newest group.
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
                        // The fix for an empty radar: the artists you follow (Apple's empty states link to the fix).
                        EmptyState("Nothing new yet", illumination: 0.3, actionTitle: "Follow an artist") {
                            Router.shared.go(.settingsSection(.follows))
                        }
                    } else {
                        // What's out leads as the grid; what's coming is a smaller shelf after the
                        // newest group, so the first thing on the page is music you can get now.
                        let all = groups(releases)
                        let soon = all.first { $0.title == Self.soonTitle }
                        let out = all.filter { $0.title != Self.soonTitle }
                        ForEach(Array(out.enumerated()), id: \.element.title) { index, group in
                            header(group.title)
                            LazyVGrid(columns: columns, spacing: Spacing.xl) {
                                ForEach(group.releases) { release in
                                    RadarCard(release: release)
                                }
                            }
                            .padding(.horizontal, Spacing.page)
                            if index == 0, let soon { upcoming(soon) }
                        }
                        if out.isEmpty, let soon { upcoming(soon) }
                    }
                } else {
                    LoadingState()
                }
            }
            .padding(.bottom, Spacing.end)
        }
        .nightSky()
        .detailPage("New releases")
        .refreshable { await load() }
        .task { await load() }
        .onTopic(["follows"]) { await load() }
    }

    nonisolated private static let soonTitle = "Coming soon"

    private func header(_ title: String) -> some View {
        Text(title)
            .plexStyle(.section)
            .foregroundStyle(.ink)
            .accessibilityAddTraits(.isHeader)
            .padding(.horizontal, Spacing.page)
            .padding(.top, Spacing.xl)
            .padding(.bottom, Spacing.m)
    }

    private func upcoming(_ group: ReleaseGroup) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            header(group.title)
            Shelf {
                ForEach(group.releases) { release in
                    RadarCard(release: release, width: 150)
                }
            }
        }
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
        return [ReleaseGroup(title: soonTitle, releases: soon), ReleaseGroup(title: "This week", releases: week.sorted(by: newest)),
                ReleaseGroup(title: "This month", releases: month.sorted(by: newest)),
                ReleaseGroup(title: "Earlier", releases: earlier.sorted(by: newest))]
            .filter { !$0.releases.isEmpty }
    }

    private func groups(_ releases: [RadarRelease]) -> [ReleaseGroup] { Self.grouped(releases) }
}
