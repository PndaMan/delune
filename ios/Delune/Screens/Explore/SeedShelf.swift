import SwiftUI

/// Profile's "Most played": the albums you play most, which Explore's picks are built from.
/// Long-press one to leave it out, or put it back.
struct SeedShelf: View {
    private var model: ExploreModel { ExploreModel.shared }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            SectionHeader("Most played")
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: Spacing.m) {
                    ForEach(model.seeds) { seed in
                        tile(seed)
                    }
                }
                .padding(.horizontal, Spacing.page)
            }
            .scrollIndicators(.hidden)
            .padding(.horizontal, -Spacing.page)
        }
        // With the next row's own 12 pt padding, the 40 pt section gap before Profile's rows.
        .padding(.bottom, Spacing.l)
    }

    private func tile(_ seed: Seed) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverArt.album(seed.cover, artist: seed.artist, album: seed.album, size: 104, cornerRadius: Radius.lg)
                .shadow(color: .black.opacity(0.3), radius: 10, y: 6)
            Text(seed.album)
                .font(.plex(.detail, weight: .medium))
                .foregroundStyle(.ink)
                .lineLimit(1)
                .padding(.top, Spacing.xs)
            Text(seed.leftOut ? "Left out" : seed.plays > 0 ? Format.plural(seed.plays, "play") : seed.artist)
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
                .lineLimit(1)
                .padding(.top, Spacing.hair)
        }
        .frame(width: 104, alignment: .leading)
        .opacity(seed.leftOut ? 0.4 : 1)
        .contentShape(Rectangle())
        .contextMenu {
            Button {
                Task { await model.setSeed(seed, leftOut: !seed.leftOut) }
            } label: {
                if seed.leftOut {
                    Label("Put back", systemImage: "arrow.uturn.backward")
                } else {
                    Label("Leave out", systemImage: "minus.circle")
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}
