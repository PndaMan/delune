import SwiftUI

/// The Diary, from Profile: every album you've played through, been given or logged, newest first
/// and by month. Each row is the day, the cover, the album and your stars (faded when they're only
/// a suggestion from your song ratings).
struct DiaryView: View {
    @Environment(AppModel.self) private var app
    @State private var navigation = SettingsNavigation.shared

    private var model: DiaryModel { DiaryModel.shared }

    var body: some View {
        List {
            PageTitle("Diary").titleRow()
            if model.loaded, !model.canRate {
                SignInAgainLine(text: "Can't reach your ratings")
                    .padding(.bottom, Spacing.xs)
                    .titleRow()
            }
            content
            Color.clear.frame(height: Spacing.xxl).titleRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Diary")
        .refreshable { await model.refresh() }
        .task { await model.refresh() }
    }

    @ViewBuilder
    private var content: some View {
        if !model.loaded {
            Group {
                if let error = app.loadFailure(model.error) {
                    ErrorState(error) {
                        app.connection.reconnect()
                        Task { await model.refresh() }
                    }
                } else {
                    LoadingState()
                }
            }
            .titleRow()
        } else if model.unavailable {
            EmptyState("Needs a newer delune server", illumination: 0.1, actionTitle: "Server version") {
                Router.shared.go(.settingsSection(.server))
            }
            .titleRow()
        } else if model.entries.isEmpty {
            EmptyState("Nothing logged yet", illumination: 0.2).titleRow()
        } else {
            ForEach(model.months) { month in
                SectionHeader(month.title).titleRow()
                ForEach(month.entries) { entry in
                    Button { navigation.path.append(SettingsRoute.diaryAlbum(entry.albumId)) } label: {
                        DiaryRow(entry: entry)
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    .swipeActions(edge: .trailing) {
                        Button("Remove", systemImage: "minus.circle", role: .destructive) {
                            model.delete(entry)
                        }
                    }
                }
            }
        }
    }
}

/// One logged album: the day big with its weekday, the cover, the album and artist, your stars.
struct DiaryRow: View {
    let entry: DiaryEntry

    var body: some View {
        let day = DiaryMonth.day(entry.loggedDate)
        HStack(spacing: Spacing.s) {
            VStack(spacing: Spacing.hair) {
                Text(day.day)
                    .font(.plex(.section, weight: .bold))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                Text(day.weekday)
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkTertiary)
            }
            .frame(width: 34)
            CoverArt.album(entry.cover, artist: entry.artist, album: entry.album, size: 62, cornerRadius: Radius.md)
                .shadow(color: .black.opacity(0.35), radius: 8, y: 6)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(entry.album)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                if let artist = entry.artist {
                    Text(artist)
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                Stars(entry.stars, size: 13)
                    .padding(.top, Spacing.hair)
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, Spacing.s)
        .frame(minHeight: 84)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
    }

    private var spoken: String {
        var words = [entry.artist.map { "\(entry.album) by \($0)" } ?? entry.album, entry.stars.spoken]
        words.append(entry.loggedDate.formatted(.dateTime.day().month(.wide)))
        return words.joined(separator: ", ")
    }
}

#Preview {
    NavigationStack {
        DiaryView()
    }
    .environment(AppModel.shared)
    .environment(Router.shared)
}
