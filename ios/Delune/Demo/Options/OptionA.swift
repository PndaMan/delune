import SwiftUI

// MARK: - A1, today's album page, tightened

/// Apple Music's album page: the cover smaller and centred, so the songs start on the first screen. Play
/// and Get sit side by side; Get turns into the count, then goes, and each song says how it's doing.
struct OptionA1: View {
    let phase: OptionScreen.Phase
    private let album = OptionTrack.album

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                CoverArt(album.cover, cornerRadius: Radius.xxl)
                    .frame(width: 248)
                    .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
                Text(album.title)
                    .font(.plex(.title, weight: .bold))
                    .tracking(-0.8)
                    .foregroundStyle(.ink)
                    .padding(.top, Spacing.l)
                Text(album.artist)
                    .font(.plex(.headline, weight: .regular))
                    .foregroundStyle(.inkSecondary)
                    .padding(.top, Spacing.hair)
                facts
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .padding(.top, Spacing.xs)
                buttons.padding(.top, Spacing.l)
                tracks.padding(.top, Spacing.m)
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, Spacing.page)
            .padding(.bottom, Spacing.end)
        }
        .scrollIndicators(.hidden)
        .background { AlbumGlow(cover: album.cover) }
        .nightSky()
        .optionAlbumBar()
    }

    private var facts: Text {
        let songs = Text("\(OptionTrack.count(phase)) of 10 songs").foregroundStyle(Color.warning)
        let quality = Text("FLAC 16/44.1").foregroundStyle(Color.qualityLossless)
        if phase == .done { return Text("\(String(album.year)), \(OptionTrack.length), \(quality)") }
        return Text("\(String(album.year)), \(quality), \(songs)")
    }

    private var buttons: some View {
        GlassEffectContainer(spacing: Spacing.xs) {
            HStack(spacing: Spacing.xs) {
                if phase == .done {
                    Button {} label: { label("Play", "play.fill").foregroundStyle(Color.onBrand) }
                        .buttonStyle(.glassProminent)
                } else {
                    Button {} label: { label("Play", "play.fill").foregroundStyle(Color.ink) }
                        .buttonStyle(.glass)
                    if phase == .start {
                        Button {} label: { label("Get 3 missing", "arrow.down.to.line").foregroundStyle(Color.onBrand) }
                            .buttonStyle(.glassProminent)
                    } else {
                        Button {} label: { getting }.buttonStyle(.glass)
                    }
                }
            }
            .controlSize(.large)
        }
    }

    private var getting: some View {
        HStack(spacing: Spacing.xs) {
            OptionRing(progress: 0.54, size: 18)
            Text("1 of 3")
        }
        .font(.plex(.rowTitle, weight: .semibold))
        .foregroundStyle(Color.ink)
        .frame(maxWidth: .infinity)
    }

    private func label(_ title: String, _ systemImage: String) -> some View {
        HStack(spacing: Spacing.xs) {
            Image(systemName: systemImage)
            Text(title).lineLimit(1)
        }
        .font(.plex(.rowTitle, weight: .semibold))
        .frame(maxWidth: .infinity)
    }

    private var tracks: some View {
        VStack(spacing: 0) {
            ForEach(OptionTrack.list(phase)) { track in OptionTrackRow(track: track) }
        }
    }
}

// MARK: - A2, the missing songs as a list of their own

/// Helmarr's page: a small cover beside the name, label and value rows, then the missing songs first, each
/// with its own Get. As they land they move down into the album.
struct OptionA2: View {
    let phase: OptionScreen.Phase
    private let album = OptionTrack.album

    private var tracks: [OptionTrack] { OptionTrack.list(phase) }
    private var gaps: [OptionTrack] { tracks.filter { OptionTrack.gaps.contains($0.number) } }
    private var have: [OptionTrack] { phase == .done ? tracks : tracks.filter { $0.status == .have } }

    var body: some View {
        List {
            header.titleRow()
            songsRow.flatListRow()
            OptionValueRow(title: "Quality", value: "FLAC 16/44.1", tint: .qualityLossless).flatListRow()
            OptionValueRow(title: "Length", value: OptionTrack.length).flatListRow()
            if phase != .done {
                Section {
                    ForEach(gaps) { track in OptionGapRow(track: track).flatListRow() }
                } header: {
                    OptionHeader("Missing") {
                        if phase == .start {
                            Button {} label: { Text("Get all").foregroundStyle(Color.onBrand) }.rowButton(prominent: true)
                        } else {
                            Button("Stop") {}.rowButton()
                        }
                    }
                }
            }
            Section {
                ForEach(have) { track in OptionTrackRow(track: track).flatListRow() }
            } header: {
                OptionHeader(phase == .done ? "Songs" : "In your library") { EmptyView() }
            }
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .scrollIndicators(.hidden)
        .background { AlbumGlow(cover: album.cover) }
        .nightSky()
        .optionAlbumBar()
    }

    private var header: some View {
        HStack(spacing: Spacing.m) {
            CoverArt(album.cover, size: 104)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(album.title)
                    .plexStyle(.section)
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                Text("\(album.artist), \(String(album.year))")
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            Button("Play", systemImage: "play.fill") {}
                .labelStyle(.iconOnly)
                .font(.glyph(.headline))
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .controlSize(.large)
        }
        .padding(.bottom, Spacing.s)
    }

    @ViewBuilder private var songsRow: some View {
        switch phase {
        case .start: OptionValueRow(title: "Songs", value: "7 of 10", dot: .warning)
        case .working: OptionValueRow(title: "Songs", value: "7 of 10", progress: 0.54)
        case .done: OptionValueRow(title: "Songs", value: "10", dot: .statusGood)
        }
    }
}

/// Helmarr's row: a label, and its value on the right with a coloured dot or a ring.
struct OptionValueRow: View {
    var title: String
    var value: String
    var tint: Color = .inkSecondary
    var dot: Color?
    var progress: Double?

    var body: some View {
        HStack(spacing: Spacing.xs) {
            Text(title).foregroundStyle(.ink)
            Spacer(minLength: Spacing.m)
            if let progress { OptionRing(progress: progress, size: 16) }
            if let dot { Circle().fill(dot).frame(width: 8, height: 8) }
            Text(value).monospacedDigit().foregroundStyle(tint)
        }
        .font(.plex(.body))
        .padding(.vertical, Spacing.s)
    }
}

/// A group's title with its one button.
struct OptionHeader<Trailing: View>: View {
    var title: String
    var count: String?
    @ViewBuilder var trailing: Trailing

    init(_ title: String, count: String? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.title = title
        self.count = count
        self.trailing = trailing()
    }

    var body: some View {
        HStack(spacing: Spacing.xs) {
            Text(title).plexStyle(.headline).foregroundStyle(.ink)
            if let count {
                Text(count).font(.plex(.headline, weight: .regular)).monospacedDigit().foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: Spacing.xs)
            trailing
        }
        .textCase(nil)
        .padding(.top, Spacing.m)
        .padding(.bottom, Spacing.xxs)
        .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
    }
}

/// A missing song with its own button, then its own progress.
private struct OptionGapRow: View {
    let track: OptionTrack

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("\(track.number)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(width: 24, alignment: .trailing)
            Text(track.title).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                .alignmentGuide(.listRowSeparatorLeading) { $0[.leading] }
            Spacer(minLength: Spacing.xs)
            trailing.frame(height: 34)
        }
        .padding(.vertical, Spacing.xxs)
    }

    @ViewBuilder private var trailing: some View {
        switch track.status {
        case .getting(let progress):
            HStack(spacing: Spacing.xs) {
                Text("\(Int(progress * 100))%").font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                OptionRing(progress: progress, size: 22)
            }
        case .waiting:
            Image(systemName: "clock").font(.glyph(.body)).foregroundStyle(.inkTertiary)
        case .added:
            Image(systemName: "checkmark.circle.fill").font(.glyph(.headline)).foregroundStyle(.statusGood)
        default:
            Button("Get", systemImage: "arrow.down.to.line") {}.labelStyle(.iconOnly).rowButton()
        }
    }
}

// MARK: - A3, one glass bar

/// The album page stays all artwork and music, as if nothing were wrong. The gap is one glass bar at the
/// thumb: Get, then what's arriving, then a tick, and it goes.
struct OptionA3: View {
    let phase: OptionScreen.Phase
    private let album = OptionTrack.album

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                VStack(spacing: 0) {
                    ForEach(OptionTrack.list(phase)) { track in OptionTrackRow(track: track, quiet: true) }
                }
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.s)
            }
            .padding(.bottom, Spacing.end)
        }
        .scrollIndicators(.hidden)
        // The artwork runs to the top edge, unshaded.
        .scrollEdgeEffectHidden(true, for: .top)
        .ignoresSafeArea(edges: .top)
        .nightSky()
        .safeAreaInset(edge: .bottom, spacing: 0) {
            bar
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, Spacing.xs)
                .bottomScrim()
        }
        .optionAlbumBar()
    }

    private var hero: some View {
        ZStack(alignment: .bottom) {
            Color.clear
                .overlay { RemoteImage(address: album.cover, maxPixels: 1400, cornerRadius: 0) }
                .clipped()
                .mask {
                    LinearGradient(
                        stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.5),
                                .init(color: .black.opacity(0.35), location: 0.8), .init(color: .clear, location: 1)],
                        startPoint: .top, endPoint: .bottom)
                }
                .accessibilityHidden(true)
            HStack(alignment: .bottom, spacing: Spacing.s) {
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(album.title)
                        .plexStyle(.display)
                        .foregroundStyle(.ink)
                        .lineLimit(2)
                    Text("\(album.artist), \(String(album.year))")
                        .font(.plex(.headline, weight: .regular))
                        .foregroundStyle(.inkSecondary)
                }
                .shadow(color: .black.opacity(0.35), radius: 12, y: 2)
                Spacer(minLength: Spacing.s)
                Button {} label: {
                    Image(systemName: "play.fill")
                        .font(.glyph(.section))
                        .foregroundStyle(Color.onBrand)
                        .frame(width: 36, height: 36)
                }
                .buttonStyle(.glassProminent)
                .buttonBorderShape(.circle)
                .accessibilityLabel("Play")
            }
            .padding(.horizontal, Spacing.page)
        }
        .frame(height: 430)
    }

    private var bar: some View {
        HStack(spacing: Spacing.s) {
            switch phase {
            case .start:
                Text("3 songs missing").font(.plex(.rowTitle)).foregroundStyle(.ink)
                Spacer(minLength: Spacing.xs)
                Button {} label: {
                    Text("Get").font(.plex(.rowTitle, weight: .semibold)).foregroundStyle(Color.onBrand)
                        .padding(.horizontal, Spacing.s)
                }
                .buttonStyle(.borderedProminent)
                .buttonBorderShape(.capsule)
            case .working:
                OptionRing(progress: 0.54, size: 28)
                Text("Faust Arp").font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Spacer(minLength: Spacing.xs)
                Text("1 of 3").font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                Button("Stop", systemImage: "xmark") {}
                    .labelStyle(.iconOnly)
                    .font(.glyph(.body, weight: .semibold))
                    .foregroundStyle(.ink)
                    .buttonStyle(.plain)
                    .hitTarget()
            case .done:
                Image(systemName: "checkmark.circle.fill").font(.glyph(.section)).foregroundStyle(.statusGood)
                Text("All 10 songs").font(.plex(.rowTitle)).foregroundStyle(.ink)
                Spacer(minLength: Spacing.xs)
            }
        }
        .padding(.leading, Spacing.l)
        .padding(.trailing, Spacing.s)
        .frame(height: 60)
        .glassEffect(.regular, in: .capsule)
    }
}
