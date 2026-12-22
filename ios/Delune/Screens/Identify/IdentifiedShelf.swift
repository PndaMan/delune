import SwiftUI

/// Search's home: the songs identified lately, newest first. Each opens its result again.
struct IdentifiedShelf: View {
    @Environment(Router.self) private var router
    private var history: IdentifyHistory { IdentifyHistory.shared }

    var body: some View {
        if !history.songs.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                SectionHeader("Identified")
                ForEach(history.songs.prefix(5)) { song in
                    Button { router.showIdentified(song) } label: {
                        FlatRow(song.title, detail: song.artist) {
                            CoverArt.album(song.cover, artist: song.artist, album: song.album ?? song.title, size: CoverSize.small)
                        } trailing: {
                            Text(song.dayLabel())
                                .font(.plex(.footnote))
                                .foregroundStyle(.inkTertiary)
                        }
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        Button(role: .destructive) {
                            withAnimation(.smooth) { history.remove(song) }
                        } label: {
                            Label("Remove", systemImage: "minus.circle")
                        }
                    }
                }
            }
            .padding(.horizontal, Spacing.page)
            .id("identified")
        }
    }
}

/// The Identify button on Search's home: the brand disc's little sibling.
struct IdentifyButton: View {
    @Environment(Router.self) private var router

    var body: some View {
        Button { router.go(.identify) } label: {
            Label("Identify", systemImage: "waveform")
                .font(.plex(.bodyMedium))
        }
        .buttonStyle(.glassProminent)
    }
}

extension IdentifiedSong {
    /// "Today", "Yesterday", "Sun" this week, else "3 Mar".
    func dayLabel(now: Date = Date(), calendar: Calendar = .current) -> String {
        if calendar.isDate(identifiedAt, inSameDayAs: now) { return "Today" }
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: identifiedAt), to: calendar.startOfDay(for: now)).day ?? 0
        if days == 1 { return "Yesterday" }
        if days > 1, days < 7 { return identifiedAt.formatted(.dateTime.weekday(.abbreviated)) }
        return identifiedAt.formatted(.dateTime.day().month(.abbreviated))
    }
}
