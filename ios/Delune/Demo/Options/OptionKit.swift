import SwiftUI

// Sketches to pick from, never shipped: three ways to do "Fill the gaps" and "Is my library OK?", drawn
// with the app's own components and demo albums. `-demo-screen opt-a1-start` opens one.

/// Which sketch, in which state: `opt-<flow><option>-<state>`.
struct OptionScreen: Hashable, Sendable {
    enum Phase: String, Sendable { case start, working, done }

    var flow: String
    var number: Int
    var phase: Phase

    init?(_ screen: DemoScreen) {
        let parts = screen.rawValue.split(separator: "-").map(String.init)
        guard parts.count == 3, parts[0] == "opt", let number = Int(parts[1].dropFirst()),
              let phase = Phase(rawValue: parts[2]) else { return nil }
        self.flow = String(parts[1].prefix(1))
        self.number = number
        self.phase = phase
    }
}

struct OptionView: View {
    let option: OptionScreen

    var body: some View {
        switch (option.flow, option.number) {
        case ("a", 1): OptionA1(phase: option.phase)
        case ("a", 2): OptionA2(phase: option.phase)
        case ("a", 3): OptionA3(phase: option.phase)
        case ("b", 1): OptionB1(phase: option.phase)
        case ("b", 2): OptionB2(phase: option.phase)
        default: OptionB3(phase: option.phase)
        }
    }
}

/// A small ring that fills, for a row or a bar.
struct OptionRing: View {
    var progress: Double
    var size: CGFloat = 20
    var tint: Color = .brand

    var body: some View {
        ZStack {
            Circle().stroke(Color.ink.opacity(0.15), lineWidth: 2.5)
            Circle()
                .trim(from: 0, to: max(0.03, progress))
                .stroke(tint, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .padding(1) // spacing: the stroke's half width
        .frame(width: size, height: size)
    }
}

// MARK: - Flow A's album

/// In Rainbows with three songs missing: 3, 6 and 10.
struct OptionTrack: Identifiable, Sendable {
    enum Status: Equatable, Sendable { case have, missing, waiting, getting(Double), added }

    let number: Int
    let title: String
    let seconds: Int
    var status: Status
    var id: Int { number }

    static let album = DemoCatalogue.inRainbows
    static let gaps = [3, 6, 10]

    static func list(_ phase: OptionScreen.Phase) -> [OptionTrack] {
        zip(album.tracks, album.seconds).enumerated().map { index, song in
            let number = index + 1
            let status: Status = switch (phase, gaps.firstIndex(of: number)) {
            case (_, nil): .have
            case (.start, _): .missing
            case (.done, _): .added
            case (.working, 0?): .added
            case (.working, 1?): .getting(0.62)
            case (.working, _): .waiting
            }
            return OptionTrack(number: number, title: song.0, seconds: song.1, status: status)
        }
    }

    static var length: String { SearchFormat.length(Double(album.seconds.reduce(0, +))) }
    static func count(_ phase: OptionScreen.Phase) -> Int {
        switch phase {
        // They join together, once the last one is here and checked.
        case .start, .working: 7
        case .done: 10
        }
    }
}

/// One song: number, title, its state as a glyph, length. A song that isn't here yet is dimmed.
struct OptionTrackRow: View {
    let track: OptionTrack
    /// Say nothing about a missing song but the dimming (A3, where the bar says it).
    var quiet = false

    private var here: Bool { track.status == .have || track.status == .added }

    var body: some View {
        HStack(spacing: Spacing.s) {
            Text("\(track.number)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(width: 24, alignment: .trailing)
            Text(track.title)
                .font(.plex(.body))
                .foregroundStyle(here ? Color.ink : Color.inkTertiary)
                .lineLimit(1)
                .alignmentGuide(.listRowSeparatorLeading) { $0[.leading] }
            Spacer(minLength: Spacing.xs)
            mark
            Text(Format.trackTime(Double(track.seconds)))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(here ? Color.inkSecondary : Color.inkTertiary)
                .frame(width: 36, alignment: .trailing)
        }
        .padding(.vertical, Spacing.s)
    }

    @ViewBuilder private var mark: some View {
        switch track.status {
        case .have:
            EmptyView()
        case .missing:
            if !quiet {
                Image(systemName: "arrow.down.to.line")
                    .font(.glyph(.detail, weight: .semibold))
                    .foregroundStyle(.warning)
            }
        case .waiting:
            Image(systemName: "clock").font(.glyph(.detail)).foregroundStyle(.inkTertiary)
        case .getting(let progress):
            OptionRing(progress: progress, size: 18)
        case .added:
            Image(systemName: "checkmark.circle.fill").font(.glyph(.detail)).foregroundStyle(.statusGood)
        }
    }
}

extension View {
    /// The album page's own bar: back, and ⋯.
    func optionAlbumBar() -> some View {
        detailPage(OptionTrack.album.title)
            .toolbar(.hidden, for: .tabBar)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    MoreMenu {
                        Button("Find on Soulseek", systemImage: "magnifyingglass") {}
                    }
                }
            }
    }
}
