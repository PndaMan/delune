import SwiftUI

/// Every shared component on one screen, for reviewing the look (`-demo-screen components`).
struct ComponentGallery: View {
    @State private var progress = 0.62

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    PageTitle("Components") {
                        Button("Add", systemImage: "plus") {}
                            .labelStyle(.iconOnly)
                            .buttonStyle(.glassProminent)
                            .buttonBorderShape(.circle)
                            .controlSize(.large)
                    }
                    HStack(spacing: Spacing.m) {
                        MoonView.tonight(size: 64, glow: true)
                        MoonView(illumination: 0.25, size: 44)
                        MoonView(illumination: 0.6, waxing: false, size: 44)
                        MoonView(illumination: 1, size: 44)
                    }
                    SectionHeader("Covers") {}
                    HStack(spacing: Spacing.s) {
                        CoverArt(DemoCatalogue.okComputer.cover, size: 96)
                        CoverArt(DemoCatalogue.rounds.cover, size: CoverSize.row, progress: progress)
                        CoverArt(DemoCatalogue.untrue.cover, size: CoverSize.small)
                        CoverArt(nil, size: CoverSize.small)
                    }
                    SectionHeader("Cover states")
                    CoverStatesGrid()
                    SectionHeader("Quality")
                    HStack(spacing: Spacing.l) {
                        QualityMark(label: "FLAC 24/96", tier: .hiRes)
                        QualityMark(label: "FLAC", tier: .lossless)
                        QualityMark(label: "MP3 320", tier: .lossy)
                        QualityMark(label: "FLAC", tier: .lossless, style: .dot)
                    }
                    SectionHeader("Rows")
                    FlatRow("Punisher", detail: "Phoebe Bridgers", note: "Ready for review", noteStyle: .statusGood) {
                        CoverArt(DemoCatalogue.punisher.cover, size: CoverSize.row)
                    } trailing: {
                        QualityMark(label: "FLAC", tier: .lossless)
                    }
                    Divider().overlay(Color.hairline)
                    FlatRow("Maya", detail: "the 24/96 rip is from the 2017 remaster", emphasised: true) {
                        AvatarView(username: "maya", size: 44, status: .statusGood)
                    } trailing: {
                        UnreadDot()
                    }
                    SectionHeader("States")
                    EmptyState("Nothing downloading")
                    ErrorState("Can't reach your server right now.") {}
                    HStack(spacing: Spacing.s) {
                        Button("Glass") {}.buttonStyle(.glass)
                        Button("Prominent") {}.buttonStyle(.glassProminent)
                    }
                    .font(.plex(.bodyMedium))
                }
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, 120)
            }
            .nightSky()
            .stickyAction("Import 11 tracks", systemImage: "tray.and.arrow.down") {}
            .deluneTopBar("Components")
        }
    }
}

#Preview {
    ComponentGallery()
        .environment(AppModel.shared)
        .environment(Router.shared)
}

/// Every cover state, small and large (`-demo-screen cover-states`).
struct CoverStatesGrid: View {
    private let states: [CoverState?] = [nil, .downloading(0.62), .getting, .inLibrary, .partial]
    private let albums = [DemoCatalogue.okComputer, DemoCatalogue.rounds, DemoCatalogue.untrue, DemoCatalogue.kidA,
                          DemoCatalogue.desire]

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            HStack(spacing: Spacing.s) {
                ForEach(states.indices, id: \.self) { i in
                    CoverArt(albums[i].cover, size: CoverSize.row, state: states[i])
                }
            }
            LazyVGrid(columns: [GridItem(.flexible(), spacing: Spacing.m), GridItem(.flexible(), spacing: Spacing.m)],
                      spacing: Spacing.m) {
                ForEach(states.indices, id: \.self) { i in
                    CoverArt(albums[i].cover, cornerRadius: Radius.xl, state: states[i])
                }
            }
        }
    }
}

struct CoverStatesScreen: View {
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageTitle("Covers")
                CoverStatesGrid()
            }
            .padding(.horizontal, Spacing.page)
        }
        .nightSky()
    }
}
